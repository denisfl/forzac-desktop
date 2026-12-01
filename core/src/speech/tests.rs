//! The Android app's `SpeechTextTest`, with byte offsets instead of UTF-16 ones.

use super::*;
use crate::model::{Chapter, StyleRange};

fn book(blocks: Vec<Block>) -> Book {
    Book { language: Some("ru".into()), chapters: vec![Chapter { title: None, blocks }], ..Book::default() }
}

fn p(text: &str) -> Block {
    para(text, Kind::Body, Vec::new())
}

fn para(text: &str, kind: Kind, styles: Vec<StyleRange>) -> Block {
    Block::Paragraph { text: StyledText { text: text.into(), styles }, kind }
}

fn at(block: usize, offset: usize) -> Locator {
    Locator { chapter: 0, block, offset }
}

fn all(book: &Book) -> Vec<Sentence> {
    sentences(book, Locator::default()).collect()
}

fn texts(sentences: &[Sentence]) -> Vec<&str> {
    sentences.iter().map(|s| s.text.as_str()).collect()
}

#[test]
fn sentences_with_locators() {
    assert_eq!(texts(&all(&book(vec![p("Да. Конечно.")]))), ["Да.", "Конечно."]);
    let text = "Первое предложение. Второе! А третье?";
    let u = all(&book(vec![p(text)]));
    assert_eq!(texts(&u), ["Первое предложение.", "Второе!", "А третье?"]);
    assert_eq!(u[0].start, at(0, 0));
    assert_eq!(&text[u[0].start.offset..u[0].end.offset], "Первое предложение.");
    assert_eq!(&text[u[1].start.offset..u[1].end.offset], "Второе!");
    assert_eq!(u.iter().map(|s| s.pause_ms).collect::<Vec<_>>(), [0, 0, 300]);
}

#[test]
fn a_note_marker_is_skipped_but_locators_point_into_the_text() {
    // "Он мой compadre[14]." — the marker [14] is a note reference.
    let text = "Он мой compadre[14]. Дальше.";
    let marker = text.find('[').unwrap();
    let note = StyleRange { start: marker, end: marker + 4, style: Style::NoteRef, target: Some("n14".into()) };
    let u = all(&book(vec![para(text, Kind::Body, vec![note])]));
    assert_eq!(texts(&u), ["Он мой compadre.", "Дальше."]);
    assert_eq!(u[0].end, at(0, marker + 5), "after the full stop behind the marker");
    assert_eq!(&text[u[1].start.offset..u[1].end.offset], "Дальше.");
}

#[test]
fn abbreviations_initials_and_dialogue_remarks() {
    let u = all(&book(vec![
        p("Его звали А. С. Пушкин, т. е. поэт. В 1891 г. он родился."),
        p("— Что ты тут делаешь? — спросил он. — Иди домой!"),
    ]));
    assert_eq!(
        texts(&u),
        ["Его звали А. С. Пушкин, т. е. поэт.", "В 1891 г. он родился.", "— Что ты тут делаешь? — спросил он.", "— Иди домой!"]
    );
}

#[test]
fn ellipses_and_quotes() {
    let u = all(&book(vec![p("Он сказал: «Не знаю…» Потом ушёл... И всё?!")]));
    assert_eq!(texts(&u), ["Он сказал: «Не знаю…»", "Потом ушёл...", "И всё?!"]);
}

#[test]
fn verse_headings_and_skipped_blocks() {
    let u = all(&book(vec![
        Block::Heading { text: StyledText { text: "Глава первая".into(), styles: Vec::new() }, level: 1 },
        Block::Image { id: "cover".into() },
        Block::EmptyLine,
        para("И пьянчужки в парке,", Kind::Verse, Vec::new()),
        para("Лорды и кухарки,", Kind::Verse, Vec::new()),
        p("* * *"),
        para("fn main() {}", Kind::Code, Vec::new()),
    ]));
    assert_eq!(texts(&u), ["Глава первая", "И пьянчужки в парке,", "Лорды и кухарки,"]);
    assert_eq!(u.iter().map(|s| s.pause_ms).collect::<Vec<_>>(), [700, 400, 400]);
    assert_eq!(u.iter().map(|s| s.start.block).collect::<Vec<_>>(), [0, 3, 4]);
}

#[test]
fn a_list_marker_is_not_read() {
    let u = all(&book(vec![para("• Купить хлеб.", Kind::ListItem(0), Vec::new()), para("2. Молоко.", Kind::ListItem(0), Vec::new())]));
    assert_eq!(texts(&u), ["Купить хлеб.", "2. Молоко."]);
    assert_eq!(u[0].start.offset, "• ".len());
}

#[test]
fn soft_hyphens_and_no_break_spaces() {
    let text = "Репли\u{AD}кация\u{A0}данных.";
    let u = all(&book(vec![p(text)]));
    assert_eq!(texts(&u), ["Репликация данных."]);
    assert_eq!(u[0].end, at(0, text.len()), "the end is after the text's own full stop");
}

#[test]
fn a_long_sentence_is_split_at_punctuation() {
    let clause = vec!["слово"; 30].join(" ");
    let text = format!("{}.", vec![clause; 4].join(", "));
    let u = all(&book(vec![p(&text)]));
    assert!(u.len() > 1);
    assert!(u.iter().all(|s| s.text.chars().count() <= MAX_LENGTH));
    assert!(u[..u.len() - 1].iter().all(|s| s.text.ends_with(',')), "split at the commas");
    assert_eq!(u.last().unwrap().end.offset, text.len());
}

#[test]
fn starts_from_the_sentence_holding_the_locator() {
    let text = "Раз. Два три четыре. Пять.";
    let b = book(vec![p(text), p("Шесть.")]);
    let from = |offset| texts(&sentences(&b, at(0, offset)).collect::<Vec<_>>()).into_iter().map(String::from).collect::<Vec<_>>();
    assert_eq!(from(text.find("Два").unwrap() + 4), ["Два три четыре.", "Пять.", "Шесть."]);
    assert_eq!(from(text.find("Пять").unwrap()), ["Пять.", "Шесть."]);
    assert_eq!(texts(&sentences(&b, at(1, 0)).collect::<Vec<_>>()), ["Шесть."]);
}

#[test]
fn no_overlaps_between_sentences() {
    let u = all(&book(vec![p("Один. Два. Три."), p("Четыре, пять.")]));
    assert!(u.windows(2).all(|w| w[0].end <= w[1].start));
}

#[test]
fn a_parsed_fb2_reads_its_title_and_skips_its_note_markers() {
    let fb2 = r##"<?xml version="1.0" encoding="utf-8"?>
<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" xmlns:l="http://www.w3.org/1999/xlink">
 <description><title-info><book-title>Т</book-title><lang>ru</lang></title-info></description>
 <body><section><title><p>Глава 1</p></title><p>Сноска<a l:href="#n1" type="note">1</a> здесь. Дальше.</p>
  <empty-line/><poem><stanza><v>Строка стиха,</v></stanza></poem></section></body>
 <body name="notes"><section id="n1"><p>Текст сноски.</p></section></body>
</FictionBook>"##;
    let book = crate::fb2::parse(fb2.as_bytes()).unwrap();
    let u: Vec<Sentence> = sentences(&book, Locator::default()).collect();
    assert_eq!(texts(&u), ["Глава 1", "Сноска здесь.", "Дальше.", "Строка стиха,"]);
    assert_eq!(u.iter().map(|s| s.pause_ms).collect::<Vec<_>>(), [700, 0, 300, 400]);
}

#[test]
fn a_markdown_list_and_code_block() {
    let book = crate::markdown::read("Список:\n\n- Купить хлеб.\n- Молоко.\n\n```\nfn main() {}\n```\n\nКонец.\n");
    let u: Vec<Sentence> = sentences(&book, Locator::default()).collect();
    assert_eq!(texts(&u), ["Список:", "Купить хлеб.", "Молоко.", "Конец."]);
}

#[test]
fn the_language_named_else_guessed_from_the_text() {
    let named = |tag: &str| Book { language: Some(tag.into()), ..book(vec![p("The text is English.")]) };
    assert!(russian(&named("ru")) && russian(&named("ru-RU")) && russian(&named("RU_ru")), "the book's own tag wins");
    assert!(!russian(&named("en")) && !russian(&named("uk")));
    let guessed = |text: &str| Book { language: None, ..book(vec![p(text)]) };
    assert_eq!(language(&guessed("Капитанская дочка, глава первая. Chapter one.")), "ru", "mostly Cyrillic");
    assert_eq!(language(&guessed("The Captain's Daughter, глава.")), "en", "mostly Latin");
    assert_eq!(language(&Book { language: Some("  ".into()), ..guessed("Да") }), "ru", "an empty tag is none");
    let late = format!("{} {}", "a".repeat(2000), "б".repeat(5000));
    assert_eq!(language(&guessed(&late)), "en", "only the first 2000 letters count");
    assert!(!russian(&Book { language: Some("ru".into()), ..Book::default() }), "no text to read: a PDF");
}
