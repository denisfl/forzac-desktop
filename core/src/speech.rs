//! Reading aloud (`read-aloud`): the sentences of a book from a [`Locator`] on, each with the range of the text it
//! reads (for the highlight) and the pause after it. A port of the Android app's `SpeechText.kt`; the iOS app reads
//! these through the C ABI.

pub mod aloud;
pub mod english_numbers;
pub mod russian_numbers;
pub mod silero;
pub mod voices;

use crate::math::PLACEHOLDER;
use crate::model::{Block, Book, Kind, Locator, Style, StyledText};

/// A sentence to say: `text`, read from `[start, end)` of the book, then `pause_ms` of silence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sentence {
    pub text: String,
    pub start: Locator,
    pub end: Locator,
    pub pause_ms: u32,
}

const PAUSE_HEADING: u32 = 700;
const PAUSE_PARAGRAPH: u32 = 300;
const PAUSE_VERSE: u32 = 400;
/// Characters; a longer sentence is split at punctuation.
const MAX_LENGTH: usize = 400;

/// The sentences of the book's chapters in order, from the one holding `from` (or the first after it). A sentence is
/// split at punctuation when long. Note markers, pictures, tables, code and empty lines are skipped, formulas read as
/// their linear text.
pub fn sentences(book: &Book, from: Locator) -> impl Iterator<Item = Sentence> + '_ {
    book.chapters.iter().enumerate().skip(from.chapter).flat_map(move |(c, chapter)| {
        let first = if c == from.chapter { from.block } else { 0 };
        chapter
            .blocks
            .iter()
            .enumerate()
            .skip(first)
            .flat_map(move |(b, block)| block_sentences(book, c, b, block).into_iter().filter(move |s| s.end > from))
    })
}

/// The book's language for a voice, as the Android app's `Book.language()`: the tag it names, else from its text — `ru`
/// when more than half of its first 2000 letters (in headings and paragraphs) are Cyrillic, otherwise `en`.
pub fn language(book: &Book) -> String {
    if let Some(tag) = book.language.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        return tag.to_string();
    }
    let (mut letters, mut cyrillic) = (0, 0);
    let texts = book.chapters.iter().flat_map(|c| &c.blocks).filter_map(|b| match b {
        Block::Heading { text, .. } | Block::Paragraph { text, .. } => Some(&text.text),
        _ => None,
    });
    'texts: for text in texts {
        for ch in text.chars().filter(|ch| ch.is_alphabetic()) {
            letters += 1;
            if ('\u{400}'..='\u{4FF}').contains(&ch) {
                cyrillic += 1;
            }
            if letters >= 2000 {
                break 'texts;
            }
        }
    }
    if letters > 0 && cyrillic * 2 > letters { "ru" } else { "en" }.to_string()
}

/// Read by the Russian voice: a book of text (not a PDF or picture pages) in Russian ([`language`]).
pub fn russian(book: &Book) -> bool {
    !book.chapters.is_empty() && language(book).split(['-', '_']).next().is_some_and(|l| l.eq_ignore_ascii_case("ru"))
}

fn block_sentences(book: &Book, c: usize, b: usize, block: &Block) -> Vec<Sentence> {
    let at = |offset| Locator { chapter: c, block: b, offset };
    let (styled, pause) = match block {
        Block::Heading { text, .. } => (text, PAUSE_HEADING),
        // Program code is not read aloud.
        Block::Paragraph { kind: Kind::Code, .. } => return Vec::new(),
        Block::Paragraph { text, kind } => (text, if *kind == Kind::Verse { PAUSE_VERSE } else { PAUSE_PARAGRAPH }),
        Block::Formula { key } => {
            return book
                .math
                .get(key)
                .map(|f| Sentence { text: f.text.clone(), start: at(0), end: at(0), pause_ms: PAUSE_PARAGRAPH })
                .into_iter()
                .collect();
        }
        _ => return Vec::new(),
    };
    let spoken = Spoken::of(book, styled, matches!(block, Block::Paragraph { kind: Kind::ListItem(_), .. }));
    let pieces: Vec<(usize, usize)> = split_sentences(&spoken.text)
        .into_iter()
        .flat_map(|r| split(&spoken.text, r))
        .filter(|&(a, z)| spoken.text[a..=z].iter().any(|ch| ch.is_alphanumeric()))
        .collect();
    let last = pieces.len().saturating_sub(1);
    pieces
        .iter()
        .enumerate()
        .map(|(i, &(a, z))| Sentence {
            text: spoken.text[a..=z].iter().collect(),
            start: at(spoken.source[a]),
            end: at(spoken.source[z] + styled.text[spoken.source[z]..].chars().next().map_or(1, char::len_utf8)),
            pause_ms: if i == last { pause } else { 0 },
        })
        .collect()
}

/// A block's text as said, and for each of its characters the byte in the block's text it comes from.
struct Spoken {
    text: Vec<char>,
    source: Vec<usize>,
}

impl Spoken {
    fn of(book: &Book, styled: &StyledText, skip_marker: bool) -> Spoken {
        let notes: Vec<(usize, usize)> = styled.styles.iter().filter(|s| s.style == Style::NoteRef).map(|s| (s.start, s.end)).collect();
        // A list item's marker "• ", "☐ " is not read; a number "1. " is.
        let mut chars = styled.text.chars();
        let marker = match (chars.next(), chars.next()) {
            (Some(m), Some(' ')) if skip_marker && !m.is_alphanumeric() => m.len_utf8(),
            _ => 0,
        };
        let (mut text, mut source) = (Vec::with_capacity(styled.text.len()), Vec::with_capacity(styled.text.len()));
        for (i, ch) in styled.text.char_indices() {
            if i < marker || ch == '\u{AD}' || notes.iter().any(|&(a, z)| i >= a && i < z) {
                continue;
            }
            let mut push = |ch| {
                text.push(ch);
                source.push(i);
            };
            match ch {
                PLACEHOLDER => book.formula_at(styled, i).into_iter().flat_map(|f| f.text.chars()).for_each(&mut push),
                '\u{A0}' | '\u{202F}' | '\n' => push(' '),
                ch => push(ch),
            }
        }
        Spoken { text, source }
    }
}

const TERMINAL: [char; 4] = ['.', '!', '?', '…'];
const CLOSING: [char; 6] = ['»', '”', '"', ')', ']', '\''];
const OPENING: [char; 8] = ['«', '“', '"', '(', '—', '–', '-', '„'];

/// Abbreviations whose full stop does not end a sentence.
const ABBREVIATIONS: &[&str] = &[
    "т",
    "е",
    "д",
    "п",
    "др",
    "пр",
    "г",
    "гг",
    "в",
    "вв",
    "им",
    "ул",
    "см",
    "стр",
    "с",
    "ср",
    "напр",
    "тыс",
    "млн",
    "млрд",
    "руб",
    "коп",
    "проф",
    "акад",
    "ст",
    "ок",
    "т.е",
    "т.д",
    "т.п",
    "англ",
    "лат",
    "франц",
    "нем",
    "род",
    "ум",
    "прим",
    "ред",
    "науч",
    "пер",
    "изд",
    "гл",
    "рис",
    "табл",
    "кн",
    "мр",
    "mr",
    "mrs",
    "ms",
    "dr",
    "st",
    "vs",
    "etc",
    "e.g",
    "i.e",
    "no",
];

/// The sentences of `text` as inclusive ranges, without spaces at either end.
fn split_sentences(text: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let (mut start, mut i) = (0, 0);
    while i < text.len() {
        if TERMINAL.contains(&text[i]) {
            let mut end = i;
            while end + 1 < text.len() && (TERMINAL.contains(&text[end + 1]) || CLOSING.contains(&text[end + 1])) {
                end += 1;
            }
            if is_boundary(text, i, end) {
                out.extend(trim(text, start, end as isize));
                start = end + 1;
            }
            i = end + 1;
        } else {
            i += 1;
        }
    }
    out.extend(trim(text, start, text.len() as isize - 1));
    out
}

/// Whether the sentence ends at `dot` (its tail up to `end`): a space and a new sentence follow.
fn is_boundary(text: &[char], dot: usize, end: usize) -> bool {
    let mut j = end + 1;
    if j >= text.len() {
        return true;
    }
    if !text[j].is_whitespace() {
        return false;
    }
    while j < text.len() && text[j].is_whitespace() {
        j += 1;
    }
    if j >= text.len() {
        return true;
    }
    if text[dot] == '.' && end == dot {
        // "А. С. Пушкин", "т. е.", "в 1891 г. он" do not end a sentence.
        let mut w = dot;
        while w > 0 && (text[w - 1].is_alphabetic() || text[w - 1] == '.') {
            w -= 1;
        }
        let word: String = text[w..dot].iter().collect::<String>().to_lowercase();
        let one = text[w..dot].len() == 1;
        if one && text[w].is_uppercase() {
            return false;
        }
        if ABBREVIATIONS.contains(&word.as_str()) && (one || !text[j].is_uppercase()) {
            return false;
        }
        // A number opening the paragraph: "2. Молоко", "1. Введение".
        let before: String = text[..dot].iter().collect();
        let before = before.trim();
        if !before.is_empty() && before.chars().all(char::is_numeric) {
            return false;
        }
    }
    // A remark after a line of dialogue: "— Что делаешь? — спросил он" goes on with the same sentence.
    let mut k = j;
    while k < text.len() && (OPENING.contains(&text[k]) || text[k].is_whitespace()) {
        k += 1;
    }
    k >= text.len() || text[k].is_uppercase() || text[k].is_numeric() || !text[k].is_alphabetic()
}

fn trim(text: &[char], from: usize, to: isize) -> Option<(usize, usize)> {
    let (mut a, mut z) = (from as isize, to);
    while a <= z && text[a as usize].is_whitespace() {
        a += 1;
    }
    while z >= a && text[z as usize].is_whitespace() {
        z -= 1;
    }
    (a <= z).then_some((a as usize, z as usize))
}

/// A sentence longer than [`MAX_LENGTH`] split at the last ";", ":", ",", " — " within the length.
fn split(text: &[char], (first, last): (usize, usize)) -> Vec<(usize, usize)> {
    if last - first < MAX_LENGTH {
        return vec![(first, last)];
    }
    let limit = first + MAX_LENGTH - 1;
    let cut = (first + MAX_LENGTH / 4..=limit)
        .rev()
        .find(|&i| i < last && (matches!(text[i], ';' | ':' | ',') || (text[i] == '—' && text[i - 1] == ' ')))
        .or_else(|| (first + 1..=limit).rev().find(|&i| text[i] == ' '))
        .unwrap_or(limit);
    let Some(head) = trim(text, first, if text[cut] == '—' { cut as isize - 1 } else { cut as isize }) else {
        return vec![(first, last)];
    };
    let Some(tail) = trim(text, cut + 1, last as isize) else { return vec![head] };
    let mut out = vec![head];
    out.extend(split(text, tail));
    out
}

#[cfg(test)]
mod tests;
