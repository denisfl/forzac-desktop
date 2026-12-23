//! Stress marks ("+" before the vowel) and "ё": homographs first (the model's `HomoSolver`), then the other words
//! (`AccentorNgram`). Sentences here are prepared: lower case, only the model's symbols.

use std::collections::HashMap;
use std::io::{Error, ErrorKind};

use super::Networks;

/// Characters around a homograph, on each side.
const WINDOW: usize = 150;
const VOWELS: &str = "аоуыэиеяёю";

pub(super) struct Stress {
    /// A homograph's two variants, in order.
    homographs: HashMap<String, [String; 2]>,
    /// A word's variants, each with the phrases (in lower case) that decide for it.
    phrases: HashMap<String, Vec<(String, Vec<String>)>>,
    /// The places of the stress and of the "ё" in a word.
    exceptions: HashMap<String, (usize, Option<usize>)>,
    vocabulary: HashMap<String, i64>,
    unknown: i64,
}

impl Stress {
    /// The model's dictionaries, tab-separated, as `tools/silero/export.py` in the Android repository writes them.
    pub fn parse(vocabulary: &str, homographs: &str, phrases: &str, exceptions: &str) -> Result<Stress, Error> {
        let damaged = |line: &str| Error::new(ErrorKind::InvalidData, format!("a damaged dictionary: {line}"));
        let vocabulary: HashMap<String, i64> = vocabulary.lines().zip(0..).map(|(token, id)| (token.to_string(), id)).collect();
        for token in ["[CLS]", "[SEP]", "[HOMO]", "[/HOMO]"] {
            vocabulary.get(token).ok_or_else(|| damaged(token))?;
        }
        let unknown = *vocabulary.get("[UNK]").ok_or_else(|| damaged("[UNK]"))?;
        let mut stress = Stress { homographs: HashMap::new(), phrases: HashMap::new(), exceptions: HashMap::new(), vocabulary, unknown };
        for line in homographs.lines() {
            let [word, a, b] = line.split('\t').collect::<Vec<_>>()[..] else { return Err(damaged(line)) };
            stress.homographs.insert(word.into(), [a.min(b).into(), a.max(b).into()]);
        }
        for line in phrases.lines() {
            let mut fields = line.split('\t');
            let (Some(word), Some(variant)) = (fields.next(), fields.next()) else { return Err(damaged(line)) };
            stress.phrases.entry(word.into()).or_default().push((variant.into(), fields.map(str::to_lowercase).collect()));
        }
        for line in exceptions.lines() {
            let [word, at, yo] = line.split('\t').collect::<Vec<_>>()[..] else { return Err(damaged(line)) };
            let at = at.parse().ok().filter(|&at| at < word.chars().count()).ok_or_else(|| damaged(line))?;
            let yo = if yo == "-1" { None } else { Some(yo.parse().map_err(|_| damaged(line))?) };
            stress.exceptions.insert(word.into(), (at, yo));
        }
        Ok(stress)
    }

    /// Stresses the homographs: by a phrase of the dictionary, else by the network from the text around the word.
    pub fn homographs(&self, sentence: &str, networks: &mut dyn Networks) -> Result<String, String> {
        // A homograph's place, and its variant unless the network is to choose it.
        let mut found: Vec<(usize, usize, Option<&str>)> = Vec::new();
        let (mut batch, mut starts, mut ends) = (Vec::new(), Vec::new(), Vec::new());
        for (start, end) in words(sentence) {
            let word = &sentence[start..end];
            let (variants, phrases) = (self.homographs.get(word), self.phrases.get(word));
            if variants.is_none() && phrases.is_none() {
                continue;
            }
            let before = clean(&sentence[..start], true);
            let before = before.char_indices().rev().take(WINDOW).last().map_or("", |(i, _)| &before[i..]);
            let after: String = clean(&sentence[end..], false).chars().take(WINDOW).collect();
            let context = format!("{before} [HOMO] {word} [/HOMO] {after}").trim().to_string();
            if let Some(variant) = phrases.and_then(|p| by_phrase(p, &context)) {
                found.push((start, end, Some(variant)));
            } else if variants.is_some() {
                let ids = self.tokens(&context);
                let place = |token| ids.iter().position(|&id| id == self.vocabulary[token]).unwrap_or(0) as i64;
                starts.push(place("[HOMO]"));
                ends.push(place("[/HOMO]"));
                batch.push(ids);
                found.push((start, end, None));
            }
        }
        let width = batch.iter().map(Vec::len).max().unwrap_or(0);
        batch.iter_mut().for_each(|ids| ids.resize(width, 0));
        let logits = if batch.is_empty() { Vec::new() } else { networks.homographs(&batch, &starts, &ends)? };
        let mut logits = logits.into_iter();
        let mut out = String::with_capacity(sentence.len() + found.len());
        let mut done = 0;
        for (start, end, variant) in found {
            let variant = variant.unwrap_or_else(|| {
                // As the model rounds: exactly 0.5 is the first one.
                let second = logits.next().is_some_and(|x| 1.0 / (1.0 + (-x).exp()) > 0.5);
                &self.homographs[&sentence[start..end]][second as usize]
            });
            out += &sentence[done..start];
            out += variant;
            done = end;
        }
        Ok(out + &sentence[done..])
    }

    /// Stresses the words that have no stress yet and restores "ё", by the exceptions, else by the network.
    pub fn accentuate(&self, sentence: &str, networks: &mut dyn Networks) -> Result<String, String> {
        // The network gets every piece's letters, those of spaces and punctuation too, as in the model's package.
        let (mut tokens, mut letters) = (Vec::new(), Vec::new());
        for piece in pieces(sentence) {
            let parts: Vec<&str> = piece.split('-').collect();
            let last = parts.len() - 1;
            for (i, part) in parts.into_iter().enumerate() {
                letters.push(part.chars().filter(|c| matches!(c, 'а'..='я' | 'ё')).collect::<String>());
                // "что-то", "кому-то": "то" has no stress.
                let stressed = !(i == last && last > 0 && part == "то");
                tokens.push((if i < last { format!("{part}-") } else { part.to_string() }, stressed));
            }
        }
        let logits = networks.stresses(&letters)?;
        let mut out = String::with_capacity(sentence.len() * 5 / 4);
        for (((token, stressed), letters), (stress, yo)) in tokens.into_iter().zip(&letters).zip(logits) {
            out += &match (token.contains('+'), token.contains('ё')) {
                _ if letters.is_empty() || !stressed => token,
                (true, true) => token,
                (false, true) => token.replace('ё', "+ё"),
                (marked, false) => match self.exceptions.get(letters) {
                    Some(&(at, yo)) => by_exception(&token, at, yo, marked),
                    None => by_network(&token, &stress, &yo, marked),
                },
            };
        }
        Ok(out)
    }

    /// The homograph network's token ids (`SimpleBertTokenizer`): WordPiece, the case kept. `text` holds only what
    /// [`clean`] keeps and the markers, so its punctuation is ASCII.
    pub fn tokens(&self, text: &str) -> Vec<i64> {
        let mut out = vec![self.vocabulary["[CLS]"]];
        for word in text.split_whitespace() {
            if let ("[HOMO]" | "[/HOMO]", Some(&id)) = (word, self.vocabulary.get(word)) {
                out.push(id);
                continue;
            }
            for part in word.split_inclusive(|c: char| c.is_ascii_punctuation()) {
                let at = part.trim_end_matches(|c: char| c.is_ascii_punctuation()).len();
                for token in [&part[..at], &part[at..]] {
                    self.word_pieces(token, &mut out);
                }
            }
        }
        out.push(self.vocabulary["[SEP]"]);
        out
    }

    /// The longest pieces of the vocabulary from the left; one unknown token when some part has none.
    fn word_pieces(&self, token: &str, out: &mut Vec<i64>) {
        let (first, mut start) = (out.len(), 0);
        while start < token.len() {
            let prefix = if start > 0 { "##" } else { "" };
            let mut ends = token[start..].char_indices().rev().map(|(i, c)| start + i + c.len_utf8());
            let piece = ends.find_map(|end| Some((end, *self.vocabulary.get(&format!("{prefix}{}", &token[start..end]))?)));
            let Some((end, id)) = piece.filter(|_| token.chars().count() <= 100) else {
                out.truncate(first);
                out.push(self.unknown);
                return;
            };
            out.push(id);
            start = end;
        }
    }
}

/// The byte ranges of the runs of letters and stress marks.
fn words(text: &str) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, c) in text.char_indices().filter(|(_, c)| matches!(c, 'а'..='я' | 'ё' | '+')) {
        let end = i + c.len_utf8();
        match out.last_mut() {
            Some(last) if last.1 == i => last.1 = end,
            _ => out.push((i, end)),
        }
    }
    out
}

/// Words and what separates them in turn, a word first and last, empty if need be.
fn pieces(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut separator) = (0, false);
    for (i, c) in text.char_indices() {
        if separator != (c.is_whitespace() || ".,!?;:<>=()/\\".contains(c)) {
            out.push(&text[start..i]);
            (start, separator) = (i, !separator);
        }
    }
    out.push(&text[start..]);
    if separator {
        out.push("");
    }
    out
}

/// The variant whose phrase comes first in `context`, as whole words.
fn by_phrase<'a>(variants: &'a [(String, Vec<String>)], context: &str) -> Option<&'a str> {
    let context = context.to_lowercase();
    let in_word = |c: char| matches!(c, 'а'..='я' | 'ё' | '-');
    context.char_indices().filter(|&(i, _)| !context[..i].ends_with(in_word)).find_map(|(i, _)| {
        let here = |phrase: &String| context[i..].strip_prefix(phrase.as_str()).is_some_and(|rest| !rest.starts_with(in_word));
        variants.iter().find(|(_, phrases)| phrases.iter().any(here)).map(|(variant, _)| variant.as_str())
    })
}

/// The text before (`start`) or after a homograph, spaced and punctuated as the network was taught (`_clean_text`).
pub(super) fn clean(text: &str, start: bool) -> String {
    let kept = |c: &char| {
        c.is_ascii_alphanumeric() || c.is_whitespace() || matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё' | '.' | '!' | '?' | ',' | '-')
    };
    let mark = |c: char| matches!(c, '.' | '!' | '?' | ',');
    let kept: String = text.chars().filter(kept).collect();
    // Two hyphens or more are a dash between spaces.
    let mut spaced = String::with_capacity(kept.len());
    let mut rest = kept.as_str();
    while let Some(at) = rest.find("--") {
        spaced += &rest[..at];
        spaced += " - ";
        rest = rest[at..].trim_start_matches('-');
    }
    spaced += rest;
    // One of each repeated mark, no space before it and one after it; no other space twice.
    let mut out = String::with_capacity(spaced.len());
    let (mut last, mut space) = (' ', false);
    for c in spaced.chars() {
        if c.is_whitespace() {
            space = true;
        } else if !(mark(c) && c == last) {
            if mark(last) || (space && !mark(c)) {
                out.push(' ');
            }
            out.push(c);
            (last, space) = (c, false);
        }
    }
    let out = out.trim();
    if start {
        let mut chars = out.trim_start_matches([' ', '.', ',', '!', '?', '-']).chars();
        chars.next().map_or(String::new(), |c| c.to_uppercase().chain(chars).collect())
    } else if out.is_empty() || out.ends_with(['.', '!', '?']) {
        out.to_string()
    } else {
        format!("{out}.")
    }
}

/// `marked` when the token has its stress: then only "ё" is restored, under it.
fn by_exception(token: &str, at: usize, yo: Option<usize>, marked: bool) -> String {
    // The dictionary counts from the word's first letter, and a mark may stand before it: "…гомер".
    let start = token.chars().take_while(|&c| c != '+' && !c.is_alphabetic()).count();
    let (at, yo) = (at + start, yo.map(|yo| yo + start));
    let marks: Vec<usize> = token.chars().enumerate().filter(|(_, c)| *c == '+').map(|(i, _)| i).collect();
    let mut out: Vec<char> = token.chars().filter(|&c| c != '+').collect();
    // The model looks for the mark one place further than it stands before the "е".
    if let Some(c) = yo.filter(|yo| !marked || marks.contains(&(yo + 1))).and_then(|yo| out.get_mut(yo)) {
        *c = 'ё';
    }
    for at in if marked { marks } else { vec![at] } {
        out.insert(at, '+');
    }
    out.into_iter().collect()
}

fn by_network(token: &str, stress: &[f32], yo: &[f32], marked: bool) -> String {
    let mut out: Vec<char> = token.chars().collect();
    let places = |set: &str| out.iter().enumerate().filter(|(_, c)| set.contains(**c)).map(|(i, _)| i).collect::<Vec<_>>();
    let (vowels, ye) = (places(VOWELS), places("е"));
    let (stress, stress_sure) = likeliest(stress);
    let (yo, yo_sure) = likeliest(yo);
    let stressed = vowels.get(stress).copied();
    // With a stress there already the model counts the vowels of each part between the marks; it matters only for "ё".
    let under_stress = |at: usize| {
        if !marked {
            return stressed == Some(at);
        }
        token.split('+').any(|part| vowels.get(part.chars().filter(|c| VOWELS.contains(*c)).count()) == Some(&at))
    };
    // 0 is "no ё here".
    if let Some(&at) = yo.checked_sub(1).and_then(|i| ye.get(i))
        && yo_sure
        && under_stress(at)
    {
        out[at] = 'ё';
    }
    let at = if let [only] = vowels[..] { Some(only) } else { stressed.filter(|_| stress_sure) };
    if let Some(at) = at.filter(|_| !marked) {
        out.insert(at, '+');
    }
    out.into_iter().collect()
}

/// The place of the greatest logit (the first of equal ones), and whether its probability is over a half.
fn likeliest(logits: &[f32]) -> (usize, bool) {
    let (at, max) = logits.iter().enumerate().fold((0, f32::MIN), |best, (i, &x)| if x > best.1 { (i, x) } else { best });
    let sum: f32 = logits.iter().map(|x| (x - max).exp()).sum();
    (at, 1.0 / sum > 0.5)
}
