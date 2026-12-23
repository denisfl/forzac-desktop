//! Reading aloud (`read-aloud`): the app's one loaded voice with its sound (the room, `ROOM`) and a book read by it
//! ([`ReadAloud`]). The core makes the sound sentence by sentence and says which one is heard; this file gives the sound
//! to ALSA (PipeWire and PulseAudio answer through its plugins), `aloud_media.rs` is the desktop's media controls,
//! `aloud_player.rs` the player in the window. Without the feature `silero` no book has a voice.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use forzac_core::speech::aloud::{self, Output, Phase as Loading, Reader, Speaker, TIMERS, Timer, Voice};
use forzac_core::speech::voices::{self, Download, Failure, Pack};
use forzac_core::{Book, Locator};
use gtk::glib;

use crate::aloud_media as media;

/// Whether this build has the voices' runtime.
pub const AVAILABLE: bool = cfg!(feature = "silero");

/// The voice that reads `book`.
pub fn voice_of(book: &Book) -> Option<&'static Pack> {
    voices::of_book(book).filter(|_| AVAILABLE)
}

/// The folder that holds the voices, beside the reading state.
pub fn folder() -> PathBuf {
    glib::user_data_dir().join("forzac").join("voices")
}

/// The voice stays loaded this long after the last player closes: about 300 MB.
const UNLOAD: Duration = Duration::from_secs(180);
/// The last sound is still on its way to the device this long after the voice stops.
const TAIL: Duration = Duration::from_millis(300);

/// The voice, loaded while somebody listens and `UNLOAD` after, and its sound, which runs only while it speaks.
#[derive(Default)]
struct Room {
    speaker: Option<(Speaker, &'static Pack)>,
    sound: Option<Sound>,
    readers: Vec<Weak<ReadAloud>>,
    unloading: Option<glib::SourceId>,
    silence: Option<glib::SourceId>,
}

thread_local! {
    static ROOM: RefCell<Room> = RefCell::default();
}

fn room<R>(f: impl FnOnce(&mut Room) -> R) -> R {
    ROOM.with(|r| f(&mut r.borrow_mut()))
}

fn stop(timer: &mut Option<glib::SourceId>) {
    if let Some(id) = timer.take() {
        id.remove();
    }
}

/// Runs `f` on the window's thread, from any thread.
fn on_main(f: impl FnOnce() + Send + 'static) {
    let mut f = Some(f);
    glib::idle_add_full(glib::Priority::DEFAULT, move || {
        if let Some(f) = f.take() {
            f();
        }
        glib::ControlFlow::Break
    });
}

#[cfg(feature = "silero")]
fn load(folder: &Path) -> Result<Box<dyn Voice>, String> {
    Ok(Box::new(forzac_core::speech::silero::nets::Silero::load(folder)?))
}

#[cfg(not(feature = "silero"))]
fn load(_: &Path) -> Result<Box<dyn Voice>, String> {
    Err("this build has no runtime for the voices".into())
}

fn readers() -> Vec<Rc<ReadAloud>> {
    room(|r| {
        r.readers.retain(|w| w.strong_count() > 0);
        r.readers.iter().filter_map(Weak::upgrade).collect()
    })
}

/// The voice is loaded, or begins to load, for `reader`, which hears its news until `leave`.
fn enter(reader: &Rc<ReadAloud>) {
    let there = room(|r| {
        stop(&mut r.unloading);
        r.readers.retain(|w| w.upgrade().is_some_and(|o| !Rc::ptr_eq(&o, reader)));
        r.readers.push(Rc::downgrade(reader));
        r.speaker.as_ref().is_some_and(|(s, pack)| *pack == reader.pack && !matches!(s.phase(), Loading::Failed(_)))
    });
    if !there {
        unload();
        let path = reader.pack.folder(&folder());
        // The news come from the voice's and the sound's threads.
        let speaker = Speaker::new(move || load(&path), || on_main(changed));
        room(|r| r.speaker = Some((speaker, reader.pack)));
    }
}

fn leave(reader: &ReadAloud) {
    let empty = room(|r| {
        r.readers.retain(|w| w.upgrade().is_some_and(|o| !std::ptr::eq(&*o, reader)));
        r.readers.is_empty() && r.speaker.is_some()
    });
    changed();
    if empty {
        room(|r| {
            stop(&mut r.unloading);
            r.unloading = Some(glib::timeout_add_local_once(UNLOAD, || {
                room(|r| r.unloading = None); // fired: the id is no longer valid
                unload();
            }));
        });
    }
}

/// Lets the voice go: with the last book window, or for another voice.
pub fn unload() {
    let speaker = room(|r| {
        stop(&mut r.unloading);
        stop(&mut r.silence);
        r.sound = None;
        r.speaker.take()
    });
    drop(speaker);
}

/// Before the process exits: the voice's thread ends before what it uses goes with the process.
pub fn shutdown() {
    unload();
    aloud::finish();
}

/// Every book read by `pack` stops, and the voice is deleted.
pub fn delete(pack: &'static Pack) -> std::io::Result<()> {
    for reader in readers().iter().filter(|r| r.pack == pack) {
        reader.tell(News::Closed);
    }
    if room(|r| r.speaker.as_ref().is_some_and(|(_, p)| *p == pack)) {
        unload();
    }
    pack.delete(&folder())
}

/// The voice has news: the readers follow it, the sound runs while one of them plays.
fn changed() {
    let readers = readers();
    readers.iter().for_each(|r| r.follow());
    let playing = readers.iter().any(|r| r.playing());
    room(|r| {
        if !playing {
            if r.sound.is_some() && r.silence.is_none() {
                r.silence = Some(glib::timeout_add_local_once(TAIL, || {
                    room(|r| {
                        r.silence = None; // fired: the id is no longer valid
                        r.sound = None;
                    });
                }));
            }
            return;
        }
        stop(&mut r.silence);
        if r.sound.is_none()
            && let Some((speaker, _)) = &r.speaker
            && let Loading::Ready(hz) = speaker.phase()
        {
            r.sound = Some(Sound::start(speaker.output(), hz));
        }
    });
}

/// The device went away or never opened: reading pauses, never going on elsewhere by itself.
#[cfg(feature = "silero")]
fn sound_lost(error: &str) {
    eprintln!("no sound: {error}");
    readers().iter().for_each(|r| r.pause());
    room(|r| r.sound = None);
}

/// The sound on its way to the device, on a thread of its own; dropped, it falls silent and lets the device go.
#[cfg(feature = "silero")]
struct Sound(Arc<std::sync::atomic::AtomicBool>);

#[cfg(feature = "silero")]
impl Sound {
    fn start(output: Output, hz: u32) -> Sound {
        let on = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let running = on.clone();
        std::thread::spawn(move || {
            let playing = || running.load(std::sync::atomic::Ordering::Relaxed);
            if let Err(e) = play(&output, hz, &playing)
                && playing()
            {
                on_main(move || sound_lost(&e.to_string()));
            }
        });
        Sound(on)
    }
}

#[cfg(feature = "silero")]
impl Drop for Sound {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Plays `output` while `playing`, a tenth of a second ahead at most: a pause is heard at once.
#[cfg(feature = "silero")]
fn play(output: &Output, hz: u32, playing: &dyn Fn() -> bool) -> alsa::Result<()> {
    use alsa::pcm::{Access, Format, HwParams, PCM};
    let pcm = PCM::new("default", alsa::Direction::Playback, false)?;
    let params = HwParams::any(&pcm)?;
    params.set_rate_resample(true)?;
    params.set_access(Access::RWInterleaved)?;
    params.set_format(Format::float())?;
    params.set_channels(1)?;
    params.set_rate(hz, alsa::ValueOr::Nearest)?;
    params.set_buffer_time_near(100_000, alsa::ValueOr::Nearest)?;
    params.set_period_time_near(25_000, alsa::ValueOr::Nearest)?;
    pcm.hw_params(&params)?;
    let io = pcm.io_f32()?;
    let mut samples = vec![0.0; hz as usize / 50];
    while playing() {
        output.pull(&mut samples);
        let mut rest = &samples[..];
        while !rest.is_empty() {
            match io.writei(rest) {
                Ok(n) => rest = &rest[n..],
                // An interruption (the computer slept, the sound came late) goes on; a device gone does not.
                Err(e) => pcm.try_recover(e, true)?,
            }
        }
    }
    pcm.drop()
}

#[cfg(not(feature = "silero"))]
struct Sound;

#[cfg(not(feature = "silero"))]
impl Sound {
    fn start(_: Output, _: u32) -> Sound {
        Sound
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Bytes there so far.
    Downloading(u64),
    /// The voice did not download.
    Failed,
    /// The voice is being read from the disk.
    Preparing,
    /// It did not load.
    Broken,
    Ready,
}

/// What a reader tells its window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum News {
    /// Another sentence is read.
    Sentence,
    /// The phase, the sound, the speed or the timer changed.
    Changed,
    /// Reading ends: the voice is being deleted, or nothing is left to read.
    Closed,
    /// The media controls ask for the window.
    Raise,
}

type OnNews = Rc<dyn Fn(News)>;

/// Where reading starts: on the page `[from, to)`, at `resume` when it is there.
#[derive(Clone, Copy)]
pub struct Start {
    pub from: Locator,
    pub to: Locator,
    pub resume: Option<Locator>,
}

/// What the media controls show of the book.
#[derive(Default)]
pub struct About {
    pub title: String,
    pub authors: Vec<String>,
    pub cover: Option<PathBuf>,
}

/// A book read aloud in its window, from the press on "Read aloud" to the player's closing.
pub struct ReadAloud {
    pub pack: &'static Pack,
    pub about: About,
    book: Arc<Book>,
    start: Start,
    phase: Cell<Phase>,
    rate: Cell<f32>,
    /// The sentence heard, or to be heard when playing goes on.
    sentence: Cell<Option<(Locator, Locator)>>,
    reader: RefCell<Option<Reader>>,
    download: RefCell<Option<Download>>,
    polling: RefCell<Option<glib::SourceId>>,
    /// The error told last.
    said: RefCell<Option<String>>,
    news: RefCell<Option<OnNews>>,
}

impl ReadAloud {
    pub fn new(book: Arc<Book>, pack: &'static Pack, start: Start, rate: f32, cover: Option<PathBuf>) -> Rc<Self> {
        let about = About { title: book.title.clone(), authors: book.authors.clone(), cover };
        Rc::new(ReadAloud {
            pack,
            about,
            book,
            start,
            phase: Cell::new(Phase::Preparing),
            rate: Cell::new(rate),
            sentence: Cell::default(),
            reader: RefCell::default(),
            download: RefCell::default(),
            polling: RefCell::default(),
            said: RefCell::default(),
            news: RefCell::default(),
        })
    }

    /// Calls `f` with the news until `close`.
    pub fn connect(&self, f: impl Fn(News) + 'static) {
        *self.news.borrow_mut() = Some(Rc::new(f));
    }

    pub fn tell(&self, news: News) {
        let f = self.news.borrow().clone();
        if let Some(f) = f {
            f(news);
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase.get()
    }

    pub fn sentence(&self) -> Option<(Locator, Locator)> {
        self.sentence.get()
    }

    /// The section read.
    pub fn section(&self) -> String {
        self.sentence.get().map_or(String::new(), |(at, _)| self.book.section_at(at))
    }

    pub fn rate(&self) -> f32 {
        self.rate.get()
    }

    pub fn playing(&self) -> bool {
        self.reader.borrow().as_ref().is_some_and(|r| r.playing())
    }

    /// The sleep timer and what is left of it in minutes.
    pub fn timer(&self) -> (Timer, u32) {
        self.reader.borrow().as_ref().map_or((Timer::Off, 0), |r| (r.timer(), r.minutes_left().unwrap_or(0)))
    }

    /// Downloads the voice when it is not there, loads it and reads.
    pub fn start(self: &Rc<Self>) {
        if self.pack.downloaded(&folder()) {
            return self.prepare();
        }
        self.drop_download();
        *self.download.borrow_mut() = Some(Download::start(self.pack, &folder()));
        self.phase.set(Phase::Downloading(0));
        let weak = Rc::downgrade(self);
        *self.polling.borrow_mut() = Some(glib::timeout_add_local(Duration::from_millis(250), move || match weak.upgrade() {
            Some(reader) => reader.poll(),
            None => glib::ControlFlow::Break,
        }));
        self.tell(News::Changed);
    }

    fn poll(self: &Rc<Self>) -> glib::ControlFlow {
        let state = self.download.borrow().as_ref().map(|d| d.state());
        match state {
            Some(voices::State::Downloading(bytes)) => {
                if self.phase.replace(Phase::Downloading(bytes)) != Phase::Downloading(bytes) {
                    self.tell(News::Changed);
                }
                return glib::ControlFlow::Continue;
            }
            Some(voices::State::Done) => {
                self.polling.borrow_mut().take(); // ends with `Break`
                self.drop_download();
                self.prepare();
            }
            Some(voices::State::Failed(why)) => {
                self.polling.borrow_mut().take();
                self.drop_download();
                let why = match why {
                    Failure::Network => "no connection",
                    Failure::Disk => "the disk cannot be written",
                    Failure::Damaged => "a damaged file",
                };
                eprintln!("the voice did not download: {why}");
                self.phase.set(Phase::Failed);
                self.tell(News::Changed);
            }
            None => {
                self.polling.borrow_mut().take();
            }
        }
        glib::ControlFlow::Break
    }

    fn drop_download(&self) {
        stop(&mut self.polling.borrow_mut());
        self.download.borrow_mut().take();
    }

    fn prepare(self: &Rc<Self>) {
        self.phase.set(Phase::Preparing);
        self.tell(News::Changed);
        self.reader.borrow_mut().take();
        enter(self);
        let Start { from, to, resume } = self.start;
        let reader = room(|r| {
            let (speaker, _) = r.speaker.as_ref()?;
            Reader::new(speaker, self.book.clone(), from, Some(to), self.sentence.get().map(|s| s.0).or(resume), self.rate.get())
        });
        let Some(reader) = reader else { return self.tell(News::Closed) };
        *self.reader.borrow_mut() = Some(reader);
        self.read();
        self.tell(News::Sentence);
        self.play_now();
    }

    /// Stops reading; nothing is told after it.
    pub fn close(&self) {
        self.news.borrow_mut().take();
        self.drop_download();
        media::drop(self);
        self.reader.borrow_mut().take();
        leave(self);
    }

    /// Follows the voice after its news.
    fn follow(&self) {
        let moved = match self.reader.borrow_mut().as_mut() {
            Some(reader) => reader.update(),
            None => return,
        };
        self.read();
        if moved {
            self.tell(News::Sentence);
        }
        self.tell(News::Changed);
        media::update(self);
    }

    fn read(&self) {
        let reader = self.reader.borrow();
        let Some(reader) = reader.as_ref() else { return };
        let s = reader.sentence();
        self.sentence.set(Some((s.start, s.end)));
        self.rate.set(reader.rate());
        let error = reader.error();
        if error.is_some() && *self.said.borrow() != error {
            eprintln!("reading aloud stopped: {}", error.as_deref().unwrap_or_default());
            *self.said.borrow_mut() = error;
        }
        if self.phase.get() == Phase::Preparing {
            match room(|r| r.speaker.as_ref().map(|(s, _)| s.phase())) {
                Some(Loading::Failed(_)) => self.phase.set(Phase::Broken),
                Some(Loading::Ready(_)) if !reader.waiting() => self.phase.set(Phase::Ready),
                _ => {}
            }
        }
    }

    /// Does `f` with the reader once the voice reads; its news follow.
    fn act(&self, f: impl FnOnce(&mut Reader)) {
        if self.phase.get() == Phase::Ready
            && let Some(reader) = self.reader.borrow_mut().as_mut()
        {
            f(reader);
        }
        changed();
    }

    /// Play or pause; the download or the loading again after it failed.
    pub fn toggle(self: &Rc<Self>) {
        match self.phase.get() {
            Phase::Failed | Phase::Broken => self.start(),
            _ if self.playing() => self.pause(),
            _ => self.play(),
        }
    }

    pub fn play(self: &Rc<Self>) {
        if self.phase.get() == Phase::Ready {
            self.play_now();
        }
    }

    fn play_now(self: &Rc<Self>) {
        if let Some(reader) = self.reader.borrow_mut().as_mut() {
            reader.play();
        }
        media::take(self);
        changed();
    }

    pub fn pause(&self) {
        self.act(|r| r.pause());
    }

    pub fn skip(&self, forward: bool) {
        let mut moved = false;
        self.act(|r| moved = r.skip(forward));
        if moved {
            // `follow` saw no move of the voice: the reader's own.
            self.tell(News::Sentence);
        }
    }

    /// The next preset round and round (a click).
    pub fn next_rate(&self) {
        self.act(|r| r.set_rate(aloud::next_rate(r.rate())));
    }

    /// The preset faster or slower (`>` and `<`).
    pub fn step_rate(&self, faster: bool) {
        self.act(|r| r.set_rate(aloud::step_rate(r.rate(), faster)));
    }

    pub fn next_timer(&self) {
        self.act(|r| {
            let at = TIMERS.iter().position(|&t| t == r.timer()).unwrap_or(0);
            r.set_timer(TIMERS[(at + 1) % TIMERS.len()]);
        });
    }
}
