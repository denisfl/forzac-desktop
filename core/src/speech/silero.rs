//! The Russian voice's front end: a sentence as the inputs of Silero's `v5_6_ru` speech network. A port of the Android
//! app's `Silero.kt`, `SileroText.kt` and `SileroStress.kt`, which repeat the main path of the model package's
//! `apply_tts` (no SSML, no emphasis). The networks for stress and homographs are behind [`Networks`].

#[cfg(feature = "silero")]
pub mod nets;
mod stress;

use std::path::Path;

use super::russian_numbers;
use stress::Stress;

/// The networks the front end asks. Not thread-safe: one caller at a time. An error is a network that failed.
pub trait Networks {
    /// `homosolver`: token `ids`, padded to one length with zeros, and the places of `[HOMO]` and `[/HOMO]` in each →
    /// a logit for each.
    fn homographs(&mut self, ids: &[Vec<i64>], starts: &[i64], ends: &[i64]) -> Result<Vec<f32>, String>;

    /// `accentor`: for each word, the logits of the stressed vowel and of the "е" said as "ё".
    fn stresses(&mut self, words: &[String]) -> Result<Vec<Logits>, String>;
}

/// A word's logits: of the stressed vowel, and of the "е" said as "ё".
pub type Logits = (Vec<f32>, Vec<f32>);

/// What the speech network reads: a symbol's id and its sentence's type for each symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    pub ids: Vec<i64>,
    pub type_ids: Vec<i64>,
}

pub struct FrontEnd {
    stress: Stress,
}

impl FrontEnd {
    /// Reads the voice's dictionaries (`vocab.txt`, `homodict.tsv`, `phrases.tsv`, `exceptions.tsv`) from `dir`.
    pub fn load(dir: &Path) -> std::io::Result<FrontEnd> {
        let read = |name| std::fs::read_to_string(dir.join(name));
        let stress = Stress::parse(&read("vocab.txt")?, &read("homodict.tsv")?, &read("phrases.tsv")?, &read("exceptions.tsv")?)?;
        Ok(FrontEnd { stress })
    }

    /// `None` when there is nothing to say in `text`.
    pub fn input(&self, text: &str, networks: &mut dyn Networks) -> Result<Option<Input>, String> {
        // The model's alphabet has neither digits nor no-break spaces: it would drop them and glue the words.
        let spoken = russian_numbers::expand(text)
            .replace(|c| matches!(c, '\u{A0}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'), " ");
        let Some(prepared) = prepare(&spoken) else { return Ok(None) };
        let homographs = self.stress.homographs(&prepared, networks)?;
        let stressed = self.stress.accentuate(&homographs, networks)?;
        Ok(Some(Input { ids: ids(&stressed), type_ids: type_ids(&stressed, &spoken) }))
    }
}

/// The model's symbols; an id is the place: 0 padding, 1 the end, 2 the start of a phrase.
const SYMBOLS: &str = "_~|!+,-.:;?абвгдежзийклмнопрстуфхцчшщъыьэюяё–… ";

/// Lower case, only the model's symbols (`prepare_text_input`); `None` when there is nothing to read.
fn prepare(text: &str) -> Option<String> {
    let mut lines = String::with_capacity(text.len());
    for c in text.trim().chars() {
        match c {
            '\n' if lines.ends_with([',', ';', ':', '.', '!', '?']) => lines.push(' '),
            '\n' => lines.push_str(". "),
            c => lines.push(c),
        }
    }
    let kept = lines.to_lowercase().replace('—', "–").replace('\u{2011}', "-");
    let kept: String = kept.chars().filter(|&c| SYMBOLS.chars().skip(3).any(|s| s == c)).collect();
    let sentence = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    sentence.contains(|c| matches!(c, 'а'..='я' | '-')).then_some(sentence)
}

/// The symbols' ids between the start and the end of the phrase (`preprocess_tacotron`).
fn ids(stressed: &str) -> Vec<i64> {
    let id = |c| SYMBOLS.chars().position(|s| s == c).map(|i| i as i64);
    std::iter::once(2).chain(stressed.chars().filter_map(id)).chain([1]).collect()
}

/// A sentence's type, numbered as in the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Type {
    Statement,
    WhQuestion,
    GeneralQuestion,
    AlternativeQuestion,
    TagQuestion,
    Exclamation,
}

/// The type of each symbol's sentence (`build_type_ids_tokens`), by the `original` text, or by the `stressed` one when
/// the two differ in the number of sentences.
fn type_ids(stressed: &str, original: &str) -> Vec<i64> {
    let parts = split_sentences(stressed);
    let mut types = classify_text(original);
    if types.len() != parts.len() {
        types = parts.iter().map(|s| classify_sentence(&s.replace('+', ""))).collect();
    }
    let of_symbols = parts.iter().zip(types).flat_map(|(s, t)| s.chars().map(move |_| t as i64));
    let mut out: Vec<i64> = std::iter::once(0).chain(of_symbols).chain([0]).collect();
    let last = out.len() - 1;
    if last > 1 {
        (out[0], out[last]) = (out[1], out[last - 1]);
    }
    out
}

/// Sentences, each with the spaces after it.
fn split_sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut last) = (0, ' ');
    let mut ended = false;
    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            ended |= matches!(last, '.' | '!' | '?');
        } else if std::mem::take(&mut ended) {
            out.push(&text[start..i]);
            start = i;
        }
        last = c;
    }
    out.push(&text[start..]);
    out
}

fn classify_text(text: &str) -> Vec<Type> {
    split_sentences(text.trim()).into_iter().map(classify_sentence).collect()
}

fn classify_sentence(sentence: &str) -> Type {
    let s = strip_quotes(sentence);
    let mut tail = s;
    if ["?!", "?..", "?..."].iter().any(|end| s.ends_with(end)) {
        tail = s.trim_end_matches(['.', '!']);
    }
    if !tail.ends_with('?') {
        return if s.ends_with('!') { Type::Exclamation } else { Type::Statement };
    }
    let question = strip_quotes(tail).replace('+', "").to_lowercase().replace('ё', "е");
    let question = question.split_whitespace().collect::<Vec<_>>().join(" ");
    if is_tag(&question) {
        Type::TagQuestion
    } else if has_question_word(&question) {
        Type::WhQuestion
    } else if question.split(|c: char| !c.is_alphanumeric() && c != '_').any(|w| w == "или") {
        Type::AlternativeQuestion
    } else {
        Type::GeneralQuestion
    }
}

fn strip_quotes(text: &str) -> &str {
    let space = char::is_whitespace;
    text.trim_start_matches(|c| space(c) || matches!(c, '"' | '«' | '“' | '„'))
        .trim_end_matches(|c| space(c) || matches!(c, '"' | '»' | '”' | '’'))
}

/// "…, правда?", "…, не так ли?"
fn is_tag(question: &str) -> bool {
    const TAGS: [&str; 9] = ["правда", "верно", "да", "не так ли", "не правда ли", "разве не так", "ведь так", "ведь", "а"];
    let Some(body) = question.strip_suffix('?').map(str::trim_end) else { return false };
    TAGS.iter().any(|tag| body.strip_suffix(tag).is_some_and(|before| before.ends_with([' ', ','])))
}

/// A question word is among the first four words after fillers.
fn has_question_word(question: &str) -> bool {
    let words = question.split(|c| !matches!(c, 'а'..='я' | 'a'..='z')).filter(|w| !w.is_empty()).take(8);
    words.filter(|w| !FILLERS.contains(w)).take(4).any(|w| QUESTION_WORDS.contains(&w))
}

const FILLERS: &[&str] =
    &["а", "ну", "и", "так", "вот", "слышь", "слушай", "скажите", "скажи", "пожалуйста", "вобще", "вообще", "типа", "короче"];

/// With "е" for "ё", as they are looked up; "че" and "почем" are missing in the model's own list too.
#[rustfmt::skip]
const QUESTION_WORDS: &[&str] = &[
    "кто", "кого", "кому", "кем", "ком",
    "что", "чего", "чему", "чем", "чо",
    "где", "куда", "откуда", "когда",
    "почему", "зачем", "как", "отчего", "насколько",
    "сколько", "скольких", "скольким", "сколькими",
    "какой", "какая", "какое", "какие", "какого", "каких", "какому", "каким", "какими", "каком", "какую",
    "чей", "чья", "чье", "чьи", "чьего", "чьей", "чьих", "чьему", "чьим", "чьими", "чьем", "чью",
    "который", "которая", "которое", "которые", "которого", "которой", "которых", "которому", "которым", "которыми",
    "котором", "которую",
    "каков", "какова", "каково", "каковы",
];

#[cfg(test)]
mod tests;
