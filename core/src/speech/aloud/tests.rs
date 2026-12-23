//! The Android app's `ReadAloudControllerTest`, with a device that takes the sound by hand.

use std::sync::mpsc::{Receiver, Sender, channel};

use super::*;
use crate::model::{Block, Chapter, Kind, StyledText};

/// Samples a second: a sample is a millisecond.
const HZ: u32 = 1000;
const LONG: Duration = Duration::from_secs(10);

/// Says any sentence as ten samples of a tenth of the speed, and tells what it said.
struct Fake {
    said: Sender<(String, f32)>,
    /// Each sentence waits for one of these, when there is a gate.
    gate: Option<Receiver<()>>,
}

impl Voice for Fake {
    fn sample_rate(&self) -> u32 {
        HZ
    }

    fn speak(&mut self, text: &str, rate: f32) -> Result<Vec<f32>, String> {
        if let Some(gate) = &self.gate {
            let _ = gate.recv_timeout(LONG);
        }
        let _ = self.said.send((text.into(), rate));
        if text.contains("Сломано") {
            return Err("no sound".into());
        }
        Ok(vec![rate / 10.0; 10])
    }
}

struct Room {
    speaker: Speaker,
    changed: Receiver<()>,
    said: Receiver<(String, f32)>,
}

fn room(gate: Option<Receiver<()>>) -> Room {
    let ((said, heard), (change, changed)) = (channel(), channel());
    let speaker = Speaker::new(move || Ok(Box::new(Fake { said, gate })), move || _ = change.send(()));
    Room { speaker, changed, said: heard }
}

impl Room {
    fn read(&self, book: &Arc<Book>) -> Reader {
        Reader::new(&self.speaker, book.clone(), Locator::default(), None, None, 1.0).unwrap()
    }

    /// Runs the window's thread until `done`.
    fn until(&self, reader: &mut Reader, done: impl Fn(&Reader) -> bool) {
        let end = Instant::now() + LONG;
        while !done(reader) {
            let _ = self.changed.recv_timeout(Duration::from_millis(5));
            reader.update();
            assert!(Instant::now() < end, "nothing happened");
        }
    }

    /// Hears the sentence to its end with the pause after it; its text.
    fn hear(&self, reader: &mut Reader) -> String {
        self.until(reader, |r| !r.waiting());
        let (text, pause) = (reader.sentence().text.clone(), reader.sentence().pause_ms as usize);
        let sound = pull(&self.speaker, 10 + pause);
        assert!(sound[..10].iter().all(|&x| x > 0.0) && sound[10..].iter().all(|&x| x == 0.0), "{text}: the voice, then the pause");
        reader.update();
        text
    }

    fn said(&self) -> Vec<String> {
        self.said.try_iter().map(|(text, _)| text).collect()
    }
}

fn pull(speaker: &Speaker, n: usize) -> Vec<f32> {
    let mut out = vec![9.0; n];
    speaker.output().pull(&mut out);
    out
}

fn book(chapters: &[&str]) -> Arc<Book> {
    let chapter = |text: &&str| {
        let block = |t: &str| Block::Paragraph { text: StyledText { text: t.into(), styles: Vec::new() }, kind: Kind::Body };
        Chapter { title: None, blocks: text.lines().map(block).collect() }
    };
    Arc::new(Book { language: Some("ru".into()), chapters: chapters.iter().map(chapter).collect(), ..Book::default() })
}

fn at(chapter: usize, offset: usize) -> Locator {
    Locator { chapter, block: 0, offset }
}

#[test]
fn sentences_in_order_across_chapters_to_the_books_end() {
    let room = room(None);
    let mut r = room.read(&book(&["Раз. Два.", "", "Три.\nЧетыре."]));
    assert!(!r.playing());
    r.play();
    assert!(r.playing());
    assert_eq!([room.hear(&mut r), room.hear(&mut r), room.hear(&mut r)], ["Раз.", "Два.", "Три."]);
    assert_eq!(r.sentence().start, Locator { chapter: 2, block: 1, offset: 0 });
    assert!(r.playing());
    assert_eq!(room.hear(&mut r), "Четыре.");
    assert!(!r.playing() && !r.waiting(), "the book's end");
    assert_eq!(pull(&room.speaker, 5), [0.0; 5]);
    assert_eq!(room.speaker.phase(), Phase::Ready(HZ));
    // Playing again says the last sentence again.
    r.play();
    assert_eq!(room.hear(&mut r), "Четыре.");
}

#[test]
fn sentences_follow_without_a_gap_in_one_piece_of_sound() {
    let room = room(None);
    let mut r = room.read(&book(&["Раз. Два. Три."]));
    r.play();
    // The three sentences are made ahead.
    let said: Vec<_> = (0..3).map(|_| room.said.recv_timeout(LONG).unwrap().0).collect();
    assert_eq!(said, ["Раз.", "Два.", "Три."]);
    room.until(&mut r, |r| r.mine(|s| s.sounds.len()) == 3);
    let sound = pull(&room.speaker, 25);
    assert!(sound.iter().all(|&x| x == 0.1), "{sound:?}");
    assert!(r.update());
    assert_eq!(r.sentence().text, "Три.");
}

#[test]
fn only_two_sentences_ahead_and_none_while_paused() {
    let room = room(None);
    let mut r = room.read(&book(&["Раз. Два. Три. Четыре. Пять."]));
    std::thread::sleep(Duration::from_millis(30));
    assert!(room.said().is_empty(), "nothing before playing");
    r.play();
    room.until(&mut r, |r| r.mine(|s| s.sounds.len()) == 3);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(room.said(), ["Раз.", "Два.", "Три."]);
    r.pause();
    assert!(!r.playing());
    r.update();
    std::thread::sleep(Duration::from_millis(30));
    assert!(room.said().is_empty());
}

#[test]
fn a_pause_is_silent_at_once_and_the_sentence_starts_again() {
    let room = room(None);
    let mut r = room.read(&book(&["Раз. Два."]));
    r.play();
    room.hear(&mut r);
    room.until(&mut r, |r| !r.waiting());
    assert_eq!(pull(&room.speaker, 4), [0.1; 4], "the middle of the second sentence");
    r.pause();
    assert_eq!(pull(&room.speaker, 4), [0.0; 4]);
    r.play();
    assert_eq!(room.hear(&mut r), "Два.", "all ten samples of it");
    assert_eq!(room.said(), ["Раз.", "Два."], "its sound was kept");
}

#[test]
fn skipping_within_and_across_chapters() {
    let room = room(None);
    let mut r = room.read(&book(&["Раз. Два.", "Три."]));
    assert!(!r.skip(false), "the book's start");
    assert!(r.skip(true) && r.skip(true));
    assert_eq!(r.sentence().text, "Три.");
    assert!(!r.playing(), "still paused");
    assert!(!r.skip(true), "the book's end");
    assert!(r.skip(false));
    assert_eq!(r.sentence().text, "Два.");
    r.play();
    room.until(&mut r, |r| !r.waiting());
    pull(&room.speaker, 3);
    assert!(r.skip(true) && r.playing());
    assert_eq!(room.hear(&mut r), "Три.", "from its start");
}

#[test]
fn a_skip_cancels_what_is_not_begun() {
    let (open, gate) = channel();
    let room = room(Some(gate));
    let mut r = room.read(&book(&["Раз. Два. Три. Четыре. Пять. Шесть."]));
    r.play();
    std::thread::sleep(Duration::from_millis(30));
    // "Раз." is being made; the voice cannot stop inside it.
    for _ in 0..3 {
        r.skip(true);
    }
    assert!(r.waiting());
    for _ in 0..4 {
        open.send(()).unwrap();
    }
    assert_eq!(room.hear(&mut r), "Четыре.");
    room.until(&mut r, |r| r.mine(|s| s.sounds.len()) == 2);
    assert_eq!(room.said(), ["Раз.", "Четыре.", "Пять.", "Шесть."]);
}

#[test]
fn from_the_sentence_that_begins_on_the_page() {
    let room = room(None);
    let book = book(&["Раз два три. Четыре. Пять."]);
    let second = "Раз два три. ".len();
    let start = |from, to, resume| Reader::new(&room.speaker, book.clone(), from, to, resume, 1.0).map(|r| r.sentence().text.clone());
    assert_eq!(start(at(0, 5), None, None).as_deref(), Some("Четыре."), "the first goes on from the page before");
    assert_eq!(start(at(0, 5), Some(at(0, second)), None).as_deref(), Some("Раз два три."), "no other begins on this page");
    let third = second + "Четыре. ".len();
    assert_eq!(start(at(0, 0), None, Some(at(0, third))).as_deref(), Some("Пять."), "where the voice stopped");
    assert_eq!(start(at(0, 0), Some(at(0, second)), Some(at(0, third))).as_deref(), Some("Раз два три."), "that was on another page");
    assert_eq!(start(at(0, 1000), None, None), None, "nothing left");
}

#[test]
fn a_speed_from_the_next_sentence_on() {
    let room = room(None);
    let mut r = room.read(&book(&["Раз. Два. Три."]));
    r.play();
    room.until(&mut r, |r| r.mine(|s| s.sounds.len()) == 3);
    assert_eq!(pull(&room.speaker, 5), [0.1; 5]);
    r.set_rate(2.0);
    assert_eq!(pull(&room.speaker, 5), [0.1; 5], "the sentence heard goes on as it was");
    r.update();
    room.until(&mut r, |r| !r.waiting());
    assert_eq!(pull(&room.speaker, 10), [0.2; 10]);
    assert_eq!(r.rate(), 2.0);
}

#[test]
fn the_timer_to_the_end_of_the_chapter() {
    let room = room(None);
    let mut r = room.read(&book(&["Раз. Два.", "Три."]));
    r.play();
    r.set_timer(Timer::Chapter);
    assert_eq!(r.minutes_left(), None);
    assert_eq!([room.hear(&mut r), room.hear(&mut r)], ["Раз.", "Два."]);
    assert!(!r.playing());
    assert_eq!((r.sentence().text.as_str(), r.timer()), ("Три.", Timer::Off));
    r.play();
    assert_eq!(room.hear(&mut r), "Три.");
}

#[test]
fn a_timer_of_minutes_lets_the_sentence_end() {
    let room = room(None);
    let mut r = room.read(&book(&["Раз. Два."]));
    r.play();
    r.set_timer(Timer::Minutes(15));
    assert_eq!((r.timer(), r.minutes_left()), (Timer::Minutes(15), Some(15)));
    room.until(&mut r, |r| !r.waiting());
    pull(&room.speaker, 5);
    r.arm(Timer::Minutes(15), Some(Duration::ZERO));
    assert_eq!(pull(&room.speaker, 10), [[0.1; 5], [0.0; 5]].concat(), "the rest of the sentence, then nothing");
    r.update();
    assert!(!r.playing());
    assert_eq!((r.sentence().text.as_str(), r.timer(), r.minutes_left()), ("Два.", Timer::Off, None));
}

#[test]
fn a_failed_sentence_stops_with_its_reason_when_it_is_reached() {
    let room = room(None);
    let mut r = room.read(&book(&["Раз. Сломано."]));
    r.play();
    room.until(&mut r, |r| r.mine(|s| s.sounds.len()) == 2);
    assert_eq!((room.hear(&mut r).as_str(), r.error()), ("Раз.", None));
    pull(&room.speaker, 1);
    assert_eq!((r.playing(), r.error().as_deref()), (false, Some("no sound")));
    r.play();
    assert_eq!((r.playing(), r.error()), (true, None), "tried again");
}

#[test]
fn a_voice_that_does_not_load() {
    let (change, changed) = channel();
    let speaker = Speaker::new(|| Err("no file".into()), move || _ = change.send(()));
    changed.recv_timeout(LONG).unwrap();
    assert_eq!(speaker.phase(), Phase::Failed("no file".into()));
    let mut r = Reader::new(&speaker, book(&["Раз."]), Locator::default(), None, None, 1.0).unwrap();
    r.play();
    assert_eq!((r.playing(), r.error().as_deref()), (false, Some("no file")));
}

#[test]
fn another_book_takes_over() {
    let room = room(None);
    let (mut a, mut b) = (room.read(&book(&["Раз. Два."])), room.read(&book(&["Три."])));
    a.play();
    a.set_timer(Timer::Chapter);
    assert_eq!(room.hear(&mut a), "Раз.");
    assert!(!b.playing() && !b.skip(false) && a.playing());
    b.play();
    assert!(b.playing() && !a.playing());
    assert_eq!(b.timer(), Timer::Off, "the other book's timer");
    assert_eq!(room.hear(&mut b), "Три.");
    a.play();
    assert_eq!(room.hear(&mut a), "Два.", "where it was");
    a.play();
    drop(a);
    assert_eq!(pull(&room.speaker, 5), [0.0; 5], "closed");
}

#[test]
fn the_voice_goes_with_the_speaker() {
    let room = room(None);
    let mut r = room.read(&book(&["Раз."]));
    r.play();
    room.hear(&mut r);
    drop(room.speaker);
    finish();
    // The worker's end of the channel went with the voice.
    assert_eq!(room.said.try_iter().count(), 1);
    assert_eq!(room.said.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected));
    assert!(!r.playing());
}
