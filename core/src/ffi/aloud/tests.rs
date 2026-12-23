use std::ffi::CStr;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::time::{Duration, Instant};

use super::*;
use crate::model::{Block, Book, Chapter, Kind, Locator, StyledText};

/// Says any sentence as ten samples, a thousand a second.
struct Fake;

impl Voice for Fake {
    fn sample_rate(&self) -> u32 {
        1000
    }

    fn speak(&mut self, text: &str, _: f32) -> Result<Vec<f32>, String> {
        if text.contains("Сломано") { Err("no sound".into()) } else { Ok(vec![0.5; 10]) }
    }
}

extern "C" fn count(ctx: *mut c_void) {
    // SAFETY: the tests pass an `AtomicU32` that outlives the speaker.
    unsafe { &*ctx.cast::<AtomicU32>() }.fetch_add(1, SeqCst);
}

fn context(calls: &AtomicU32) -> *mut c_void {
    std::ptr::from_ref(calls).cast_mut().cast()
}

fn until(mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < end, "nothing happened");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn book(language: &str, text: &str) -> BookRef {
    let block = |t: &str| Block::Paragraph { text: StyledText { text: t.into(), styles: Vec::new() }, kind: Kind::Body };
    let chapters = if text.is_empty() { Vec::new() } else { vec![Chapter { title: None, blocks: text.lines().map(block).collect() }] };
    BookRef(Arc::new(Book { language: Some(language.into()), chapters, ..Book::default() }))
}

fn string(s: *const c_char) -> String {
    unsafe { CStr::from_ptr(s) }.to_str().unwrap().into()
}

fn folder(name: &str) -> (PathBuf, CString) {
    let dir = std::env::temp_dir().join(format!("forzac-ffi-aloud-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let c = CString::new(dir.to_str().unwrap()).unwrap();
    (dir, c)
}

#[test]
fn a_book_read_through_the_c_functions() {
    let calls = AtomicU32::new(0);
    let book = book("ru", "Раз. Два.\nСломано.");
    let start: ForzacLocator = Locator::default().into();
    unsafe {
        let speaker = speaker(|| Ok(Box::new(Fake)), count, context(&calls));
        let output = forzac_speaker_output(speaker);
        until(|| forzac_speaker_rate(speaker) == 1000);
        let reader = forzac_reader_new(speaker, &book, start, std::ptr::null(), std::ptr::null(), 1.0);
        let state = forzac_reader_state(reader);
        assert!(!state.playing && !state.waiting && state.error.is_null());
        assert_eq!((state.start.offset, state.rate, state.timer, state.minutes_left), (0, 1.0, 0, 0));

        forzac_reader_play(reader);
        until(|| !forzac_reader_state(reader).waiting);
        assert!(forzac_reader_state(reader).playing);
        let mut sound = [9.0; 10];
        forzac_output_pull(output, sound.as_mut_ptr(), 10);
        assert_eq!(sound, [0.5; 10]);
        until(|| {
            forzac_output_pull(output, sound.as_mut_ptr(), 1);
            forzac_reader_update(reader)
        });
        let second = forzac_reader_state(reader).start;
        assert!(second.offset > 0, "the second sentence");

        forzac_reader_pause(reader);
        forzac_output_pull(output, sound.as_mut_ptr(), 10);
        assert_eq!(sound, [0.0; 10]);
        assert!(forzac_reader_skip(reader, false) && !forzac_reader_skip(reader, false), "the book's start");
        forzac_reader_set_rate(reader, 1.5);
        forzac_reader_set_timer(reader, 15);
        let state = forzac_reader_state(reader);
        assert_eq!((state.start.offset, state.rate, state.timer, state.minutes_left), (0, 1.5, 15, 15));
        forzac_reader_set_timer(reader, -1);
        assert_eq!(forzac_reader_state(reader).timer, -1);

        assert!(forzac_reader_skip(reader, true) && forzac_reader_skip(reader, true));
        forzac_reader_play(reader);
        until(|| {
            forzac_output_pull(output, sound.as_mut_ptr(), 1);
            forzac_reader_update(reader);
            !forzac_reader_state(reader).playing
        });
        assert_eq!(string(forzac_reader_state(reader).error), "no sound");

        // From the place last read, when it is on the page.
        let resumed = forzac_reader_new(speaker, &book, start, std::ptr::null(), &second, 1.0);
        assert_eq!(forzac_reader_state(resumed).start.offset, second.offset);
        forzac_reader_free(resumed);

        // The reader and the output outlive the voice; the context may go once the speaker is closed.
        forzac_speaker_close(speaker);
        let heard = calls.load(SeqCst);
        assert!(heard > 0);
        forzac_reader_play(reader);
        forzac_output_pull(output, sound.as_mut_ptr(), 10);
        assert_eq!(sound, [0.0; 10]);
        forzac_reader_free(reader);
        forzac_output_free(output);
        forzac_speakers_finish();
        assert_eq!(calls.load(SeqCst), heard, "no call after the close");
    }
}

#[test]
fn a_voice_that_is_not_there() {
    let (dir, path) = folder("none");
    let calls = AtomicU32::new(0);
    unsafe {
        assert!(!forzac_voice_downloaded(0, path.as_ptr()));
        let speaker = forzac_speaker_open(0, path.as_ptr(), count, context(&calls));
        until(|| forzac_speaker_rate(speaker) == -1 && calls.load(SeqCst) > 0);
        forzac_speaker_close(speaker);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_voice_of_a_book() {
    assert_eq!(forzac_voice_count(), 1);
    let voice = forzac_voice(0);
    assert_eq!((string(voice.language), voice.size), ("ru".into(), 223_811_737));
    assert!(!string(voice.name).is_empty() && !string(voice.author).is_empty() && !string(voice.licence).is_empty());
    assert!(string(voice.link).starts_with("https://"));
    unsafe {
        assert_eq!(forzac_voice_of(&book("ru", "Раз.")), 0);
        assert_eq!(forzac_voice_of(&book("en", "One.")), -1);
        assert_eq!(forzac_voice_of(&book("ru", "")), -1, "a book without text");
    }
}

#[test]
fn speeds_and_timers() {
    let timers = std::iter::successors(Some(0), |&t| Some(forzac_next_timer(t))).take(6).collect::<Vec<_>>();
    assert_eq!(timers, [0, 15, 30, 60, -1, 0]);
    let (slowest, fastest) = (aloud::RATES[0], aloud::RATES[aloud::RATES.len() - 1]);
    assert_eq!([forzac_next_rate(fastest, 0), forzac_next_rate(fastest, 1), forzac_next_rate(slowest, -1)], [slowest, fastest, slowest]);
    assert!(forzac_next_rate(1.0, 1) > 1.0 && forzac_next_rate(1.0, -1) < 1.0);
    assert_eq!(forzac_next_rate(1.0, 0), forzac_next_rate(1.0, 1));

    let (dir, _) = folder("rate");
    let file = CString::new(dir.join("state").to_str().unwrap()).unwrap();
    unsafe {
        let state = super::super::forzac_state_open(file.as_ptr());
        assert_eq!(forzac_state_aloud_rate(state), 1.0);
        assert!(forzac_state_set_aloud_rate(state, fastest));
        super::super::forzac_state_close(state);
        let state = super::super::forzac_state_open(file.as_ptr());
        assert_eq!(forzac_state_aloud_rate(state), fastest);
        super::super::forzac_state_close(state);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
