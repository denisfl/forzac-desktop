//! Reading aloud: the book's sentences said one after another by a [`Voice`]. A worker thread makes the sounds ahead of
//! the one heard; the shell's audio device takes them from [`Output::pull`] on its own thread, the pauses after the
//! sentences as silence. [`Reader`] is a book being read, used on the window's thread: the Android app's
//! `ReadAloudController.kt`.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{Sentence, sentences};
use crate::model::{Book, Locator};
use crate::state::Store;

/// The speeds, slowest first (`<` and `>`; a click goes round).
pub const RATES: [f32; 5] = [0.8, 1.0, 1.2, 1.5, 2.0];

/// The speed kept in the state, 1 at first.
pub fn rate(store: &Store) -> f32 {
    store.setting(RATE).and_then(|r| r.parse().ok()).filter(|r| RATES.contains(r)).unwrap_or(1.0)
}

pub fn remember_rate(store: &mut Store, rate: f32) -> io::Result<()> {
    store.set_setting(RATE, &rate.to_string())
}

const RATE: &str = "aloud-rate";

/// The speed a click goes to: the next preset, the slowest after the fastest.
pub fn next_rate(rate: f32) -> f32 {
    RATES.into_iter().find(|&r| r > rate).unwrap_or(RATES[0])
}

/// The next preset up or down; the last one stays.
pub fn step_rate(rate: f32, faster: bool) -> f32 {
    let next = if faster { RATES.into_iter().find(|&r| r > rate) } else { RATES.into_iter().rfind(|&r| r < rate) };
    next.unwrap_or(rate)
}

/// The sentence heard and those after it that the worker makes ahead.
const PLANNED: usize = 3;

/// What makes the sound of a sentence; used by one thread.
pub trait Voice {
    /// Samples a second.
    fn sample_rate(&self) -> u32;
    /// `text` as mono samples from −1 to 1, `rate` times as fast as the voice speaks; nothing when there is nothing to
    /// say in it.
    fn speak(&mut self, text: &str, rate: f32) -> Result<Vec<f32>, String>;
}

/// The sleep timer: reading pauses after the sentence during which it runs out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Timer {
    #[default]
    Off,
    Minutes(u32),
    /// To the end of the chapter.
    Chapter,
}

/// The timers in the order a click goes through.
pub const TIMERS: [Timer; 5] = [Timer::Off, Timer::Minutes(15), Timer::Minutes(30), Timer::Minutes(60), Timer::Chapter];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    /// The voice is read from the disk.
    Loading,
    /// Samples a second.
    Ready(u32),
    Failed(String),
}

/// A sentence's chapter and its number there.
type Place = (usize, usize);
/// A sentence's samples with its pause, or why there are none.
type Sound = Result<Arc<[f32]>, String>;

/// A sentence to say, and its sound's key in [`State::sounds`].
#[derive(Debug, Clone, PartialEq)]
struct Planned {
    reader: u64,
    place: Place,
    rate: f32,
    text: Arc<str>,
    pause_ms: u32,
}

struct State {
    phase: Phase,
    /// The reader heard, the last one that played.
    reader: u64,
    playing: bool,
    /// The sentence heard (or to be heard when playing goes on) and the next ones; never empty once a reader played.
    plan: VecDeque<Planned>,
    /// The plan reaches the book's end.
    ends: bool,
    /// Samples of the first sentence already taken.
    taken: usize,
    /// The sounds of the plan's sentences, made so far.
    sounds: Vec<(Planned, Sound)>,
    error: Option<String>,
    timer: Timer,
    deadline: Option<Instant>,
    closed: bool,
}

struct Shared {
    state: Mutex<State>,
    /// The worker has something to do.
    work: Condvar,
    changed: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    fn sound(&self, of: &Planned) -> Option<&Sound> {
        self.sounds.iter().find(|(p, _)| p == of).map(|(_, sound)| sound)
    }

    fn forget_unplanned(&mut self) {
        let plan = &self.plan;
        self.sounds.retain(|(p, _)| plan.contains(p));
    }

    /// The first sentence was heard to its end: on to the next one, or a stop. False while the next is not known yet.
    fn advance(&mut self) -> bool {
        let next = self.plan.get(1).map(|p| p.place.0);
        if next.is_none() && !self.ends {
            return false;
        }
        let fired = match self.timer {
            Timer::Off => false,
            Timer::Minutes(_) => self.deadline.is_some_and(|d| Instant::now() >= d),
            Timer::Chapter => next != Some(self.plan[0].place.0),
        };
        if fired {
            (self.timer, self.deadline) = (Timer::Off, None);
        }
        self.playing = next.is_some() && !fired;
        self.taken = 0;
        if next.is_some() {
            self.plan.pop_front();
        }
        true
    }
}

/// A loaded voice and its worker thread. One book is read at a time: a reader that starts takes over from another.
/// Dropped, it lets the voice go after the sentence being made, without waiting for that; see [`finish`].
pub struct Speaker {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

/// The workers of dropped speakers.
static LEAVING: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

/// Waits until the voices of dropped speakers are gone. Called before the process exits: a network still running then
/// would crash on what the exit takes down.
pub fn finish() {
    let leaving = std::mem::take(&mut *LEAVING.lock().unwrap_or_else(PoisonError::into_inner));
    for worker in leaving {
        let _ = worker.join();
    }
}

impl Speaker {
    /// Loads the voice with `load` on the worker thread. `changed` is called when anything the readers tell changed, on
    /// the worker's or the audio thread: it should only wake the window's thread, which then calls [`Reader::update`].
    pub fn new(
        load: impl FnOnce() -> Result<Box<dyn Voice>, String> + Send + 'static,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Speaker {
        let state = State {
            phase: Phase::Loading,
            reader: 0,
            playing: false,
            plan: VecDeque::new(),
            ends: false,
            taken: 0,
            sounds: Vec::new(),
            error: None,
            timer: Timer::Off,
            deadline: None,
            closed: false,
        };
        let shared = Arc::new(Shared { state: Mutex::new(state), work: Condvar::new(), changed: Box::new(changed) });
        let own = shared.clone();
        let worker = std::thread::spawn(move || match load() {
            Ok(voice) => work(&own, voice),
            Err(e) => {
                let mut state = own.lock();
                (state.phase, state.playing) = (Phase::Failed(e), false);
                drop(state);
                (own.changed)();
            }
        });
        Speaker { shared, worker: Some(worker) }
    }

    pub fn phase(&self) -> Phase {
        self.shared.lock().phase.clone()
    }

    /// The sound, for the audio device.
    pub fn output(&self) -> Output {
        Output { shared: self.shared.clone() }
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        (state.closed, state.playing) = (true, false);
        self.shared.work.notify_all();
        drop(state);
        let mut leaving = LEAVING.lock().unwrap_or_else(PoisonError::into_inner);
        leaving.retain(|w| !w.is_finished());
        leaving.extend(self.worker.take());
    }
}

/// Makes the planned sounds, the nearest first, until the speaker goes; sleeps while there is nothing to make.
fn work(shared: &Shared, mut voice: Box<dyn Voice>) {
    let hz = voice.sample_rate();
    shared.lock().phase = Phase::Ready(hz);
    (shared.changed)();
    loop {
        let mut state = shared.lock();
        let next = loop {
            if state.closed {
                return;
            }
            let missing = state.plan.iter().find(|p| state.sound(p).is_none());
            if let Some(next) = missing.filter(|_| state.playing) {
                break next.clone();
            }
            state = shared.work.wait(state).unwrap_or_else(PoisonError::into_inner);
        };
        drop(state);
        let sound = voice.speak(&next.text, next.rate).map(|mut samples| {
            samples.resize(samples.len() + (hz as u64 * next.pause_ms as u64 / 1000) as usize, 0.0);
            samples.into()
        });
        let mut state = shared.lock();
        state.sounds.push((next, sound));
        // The plan may have changed meanwhile: a sentence skipped, another speed.
        state.forget_unplanned();
        drop(state);
        (shared.changed)();
    }
}

/// The sound for the audio device, on its own thread.
#[derive(Clone)]
pub struct Output {
    shared: Arc<Shared>,
}

impl Output {
    /// Fills `out` with the next mono samples: silence while paused or while the sentence's sound is not made yet.
    pub fn pull(&self, out: &mut [f32]) {
        out.fill(0.0);
        let (mut at, mut changed) = (0, false);
        let mut state = self.shared.lock();
        while state.playing && at < out.len() {
            let Some(sound) = state.plan.front().and_then(|p| state.sound(p)) else { break };
            let sound = match sound {
                Ok(sound) => sound.clone(),
                Err(e) => {
                    // Playing again tries again.
                    state.error = Some(e.clone());
                    state.playing = false;
                    state.sounds.clear();
                    changed = true;
                    break;
                }
            };
            let n = (sound.len() - state.taken).min(out.len() - at);
            out[at..at + n].copy_from_slice(&sound[state.taken..state.taken + n]);
            at += n;
            state.taken += n;
            if state.taken == sound.len() {
                if !state.advance() {
                    break;
                }
                changed = true;
            }
        }
        drop(state);
        if changed {
            (self.shared.changed)();
        }
    }
}

/// A book read aloud. Dropped, it stops.
pub struct Reader {
    shared: Arc<Shared>,
    id: u64,
    book: Arc<Book>,
    /// The sentences of the chapters around the one read.
    chapters: HashMap<usize, Vec<Sentence>>,
    place: Place,
    /// The sentence at `place`.
    sentence: Sentence,
    rate: f32,
}

impl Reader {
    /// Reading `book` from the page `[from, to)`, paused: from the sentence last read (`resume`) when it begins there,
    /// else from the first one that begins there, else from the one that goes on there. `None` when nothing is left to
    /// read.
    pub fn new(
        speaker: &Speaker,
        book: Arc<Book>,
        from: Locator,
        to: Option<Locator>,
        resume: Option<Locator>,
        rate: f32,
    ) -> Option<Reader> {
        static ID: AtomicU64 = AtomicU64::new(1);
        let id = ID.fetch_add(1, Ordering::Relaxed);
        let shown = |at: Locator| to.is_none_or(|to| at < to);
        let from = resume.filter(|&at| at >= from && shown(at)).unwrap_or(from);
        let sentence = Sentence { text: String::new(), start: from, end: from, pause_ms: 0 };
        let mut reader =
            Reader { shared: speaker.shared.clone(), id, book, chapters: HashMap::new(), place: (from.chapter, 0), sentence, rate };
        let list = reader.sentences(from.chapter);
        let place = match list.iter().position(|s| s.end > from) {
            Some(i) if list[i].start < from && list.get(i + 1).is_some_and(|s| shown(s.start)) => (from.chapter, i + 1),
            Some(i) => (from.chapter, i),
            None => reader.first_from(from.chapter + 1)?,
        };
        reader.go(place);
        reader.plan(false);
        Some(reader)
    }

    /// The sentence heard, or to be heard when playing goes on.
    pub fn sentence(&self) -> &Sentence {
        &self.sentence
    }

    pub fn playing(&self) -> bool {
        self.mine(|s| s.playing)
    }

    /// Playing, with nothing to hear yet: the voice is loading or the sentence's sound is being made.
    pub fn waiting(&self) -> bool {
        self.mine(|s| s.playing && s.plan.front().is_some_and(|p| s.sound(p).is_none()))
    }

    /// Why reading stopped by itself.
    pub fn error(&self) -> Option<String> {
        let state = self.shared.lock();
        match &state.phase {
            Phase::Failed(e) => Some(e.clone()),
            _ => state.error.clone().filter(|_| state.reader == self.id),
        }
    }

    /// From the start of the sentence.
    pub fn play(&mut self) {
        if !self.playing() {
            self.plan(true);
        }
    }

    /// Silence at once.
    pub fn pause(&mut self) {
        self.follow();
        let mut state = self.shared.lock();
        if state.reader == self.id {
            (state.playing, state.taken) = (false, 0);
        }
    }

    /// To the next sentence, or the previous one, from its start, playing or not. False at the book's ends.
    pub fn skip(&mut self, forward: bool) -> bool {
        self.follow();
        let Some(place) = (if forward { self.next(self.place) } else { self.previous(self.place) }) else { return false };
        self.go(place);
        let playing = self.playing();
        self.plan(playing);
        true
    }

    pub fn rate(&self) -> f32 {
        self.rate
    }

    /// The speed, from the next sentence on.
    pub fn set_rate(&mut self, rate: f32) {
        self.rate = rate;
        let mut state = self.shared.lock();
        if state.reader == self.id {
            let heard = state.playing as usize;
            state.plan.iter_mut().skip(heard).for_each(|p| p.rate = rate);
            state.forget_unplanned();
            self.shared.work.notify_all();
        }
    }

    pub fn timer(&self) -> Timer {
        self.mine(|s| s.timer)
    }

    pub fn set_timer(&mut self, timer: Timer) {
        let time = if let Timer::Minutes(m) = timer { Some(Duration::from_secs(m as u64 * 60)) } else { None };
        self.arm(timer, time);
    }

    fn arm(&mut self, timer: Timer, time: Option<Duration>) {
        let mut state = self.shared.lock();
        if state.reader == self.id {
            (state.timer, state.deadline) = (timer, time.map(|t| Instant::now() + t));
        }
    }

    /// What is left of a timer in minutes, begun ones counted.
    pub fn minutes_left(&self) -> Option<u32> {
        self.mine(|s| s.deadline).map(|d| d.saturating_duration_since(Instant::now()).as_secs().div_ceil(60) as u32)
    }

    /// After the speaker's `changed`: follows the voice and plans the next sentences. True when another sentence is read.
    pub fn update(&mut self) -> bool {
        let moved = self.follow();
        if moved {
            // What was heard, let go here and not on the audio thread.
            self.shared.lock().forget_unplanned();
        }
        // Only this thread adds to the plan, so its end stays while the audio thread takes from its start.
        while let Some(last) = self.mine(|s| s.plan.back().filter(|_| s.plan.len() < PLANNED && !s.ends).map(|p| p.place)) {
            let next = self.next(last).map(|p| self.planned(p));
            let mut state = self.shared.lock();
            if state.reader != self.id {
                break;
            }
            state.ends = next.is_none();
            state.plan.extend(next);
            self.shared.work.notify_all();
        }
        moved
    }

    /// Takes over the place the audio thread came to.
    fn follow(&mut self) -> bool {
        let heard = self.mine(|s| s.plan.front().map(|p| p.place)).unwrap_or(self.place);
        let moved = heard != self.place;
        if moved {
            self.go(heard);
        }
        moved
    }

    fn go(&mut self, place: Place) {
        self.place = place;
        self.sentence = self.sentences(place.0)[place.1].clone();
    }

    /// The speaker's state when this reader is the one heard, else as if nothing were.
    fn mine<T: Default>(&self, get: impl FnOnce(&State) -> T) -> T {
        let state = self.shared.lock();
        if state.reader == self.id { get(&state) } else { T::default() }
    }

    /// Plans reading from `place` on.
    fn plan(&mut self, playing: bool) {
        let first = self.planned(self.place);
        let mut state = self.shared.lock();
        if state.reader != self.id {
            // Another book is heard: it goes on until this one plays.
            if state.playing && !playing {
                return;
            }
            (state.reader, state.timer, state.deadline) = (self.id, Timer::Off, None);
        }
        state.plan.clear();
        state.plan.push_back(first);
        (state.ends, state.taken, state.error) = (false, 0, None);
        state.playing = playing && !matches!(state.phase, Phase::Failed(_));
        drop(state);
        self.update();
        // Now that the next sentences are planned: their sounds may be made already.
        self.shared.lock().forget_unplanned();
        self.shared.work.notify_all();
    }

    fn planned(&mut self, place: Place) -> Planned {
        let (reader, rate) = (self.id, self.rate);
        let s = &self.sentences(place.0)[place.1];
        Planned { reader, place, rate, text: s.text.as_str().into(), pause_ms: s.pause_ms }
    }

    fn sentences(&mut self, chapter: usize) -> &[Sentence] {
        let near = self.place.0;
        self.chapters.retain(|&c, _| c == chapter || c.abs_diff(near) <= 1);
        let book = &self.book;
        self.chapters.entry(chapter).or_insert_with(|| {
            let start = Locator { chapter, block: 0, offset: 0 };
            sentences(book, start).take_while(|s| s.start.chapter == chapter).collect()
        })
    }

    fn first_from(&mut self, chapter: usize) -> Option<Place> {
        (chapter..self.book.chapters.len()).find(|&c| !self.sentences(c).is_empty()).map(|c| (c, 0))
    }

    fn next(&mut self, (chapter, i): Place) -> Option<Place> {
        if i + 1 < self.sentences(chapter).len() { Some((chapter, i + 1)) } else { self.first_from(chapter + 1) }
    }

    fn previous(&mut self, (chapter, i): Place) -> Option<Place> {
        if i > 0 {
            return Some((chapter, i - 1));
        }
        (0..chapter).rev().find(|&c| !self.sentences(c).is_empty()).map(|c| (c, self.sentences(c).len() - 1))
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        if state.reader == self.id {
            (state.playing, state.timer, state.deadline) = (false, Timer::Off, None);
            state.plan.clear();
            state.sounds.clear();
        }
    }
}

#[cfg(test)]
mod tests;
