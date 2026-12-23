//! Reading aloud over the C ABI: the voices and their download ([`crate::speech::voices`]), the loaded voice and a book
//! read by it ([`crate::speech::aloud`]). A voice is its number in the app's list.

use std::ffi::{CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use super::{BookRef, ForzacLocator, State, c_static, cstring, str};
use crate::speech::aloud::{self, Output, Phase, Reader, Speaker, Timer, Voice};
use crate::speech::voices::{self, Download, Failure, Pack};

#[repr(C)]
pub struct ForzacVoice {
    pub language: *const c_char,
    pub name: *const c_char,
    pub author: *const c_char,
    pub link: *const c_char,
    pub licence: *const c_char,
    pub size: u64,
}

fn pack(voice: u32) -> &'static Pack {
    &voices::PACKS[voice as usize]
}

unsafe fn path(s: *const c_char) -> PathBuf {
    PathBuf::from(unsafe { str(s) }.into_owned())
}

/// Whether this build can read aloud: it has the voices' runtime (the feature `silero`).
#[unsafe(no_mangle)]
pub extern "C" fn forzac_can_read_aloud() -> bool {
    cfg!(feature = "silero")
}

/// The voice that reads `book`, or −1; any thread.
///
/// # Safety
/// `book` from `forzac_book`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_voice_of(book: *const BookRef) -> i32 {
    let voice = voices::of_book(&unsafe { &*book }.0);
    voice.and_then(|v| voices::PACKS.iter().position(|p| p == v)).map_or(-1, |i| i as i32)
}

#[unsafe(no_mangle)]
pub extern "C" fn forzac_voice_count() -> u32 {
    voices::PACKS.len() as u32
}

/// Its strings are valid for good. `voice` below [`forzac_voice_count`], here and below.
#[unsafe(no_mangle)]
pub extern "C" fn forzac_voice(voice: u32) -> ForzacVoice {
    let p = pack(voice);
    ForzacVoice {
        language: c_static(p.language),
        name: c_static(p.name),
        author: c_static(p.author),
        link: c_static(p.link),
        licence: c_static(p.licence),
        size: p.size(),
    }
}

/// Whether the voice is in `folder`, the one that holds the voices.
///
/// # Safety
/// `folder` a valid NUL-terminated string, here and below.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_voice_downloaded(voice: u32, folder: *const c_char) -> bool {
    pack(voice).downloaded(&unsafe { path(folder) })
}

/// False when it cannot be deleted.
///
/// # Safety
/// As [`forzac_voice_downloaded`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_voice_delete(voice: u32, folder: *const c_char) -> bool {
    pack(voice).delete(&unsafe { path(folder) }).is_ok()
}

/// Starts the voice's download, or follows the one going ([`Download::start`]); freed with
/// [`forzac_voice_download_free`].
///
/// # Safety
/// As [`forzac_voice_downloaded`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_voice_download(voice: u32, folder: *const c_char) -> *mut Download {
    Box::into_raw(Box::new(Download::start(pack(voice), &unsafe { path(folder) })))
}

#[repr(C)]
pub struct ForzacDownload {
    /// 0 downloading, 1 done, 2 no connection, 3 the disk cannot be written, 4 a damaged file.
    pub state: u32,
    /// Of the voice's `size`.
    pub bytes: u64,
}

/// # Safety
/// `download` from [`forzac_voice_download`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_voice_download_state(download: *const Download) -> ForzacDownload {
    let (state, bytes) = match unsafe { &*download }.state() {
        voices::State::Downloading(bytes) => (0, bytes),
        voices::State::Done => (1, 0),
        voices::State::Failed(Failure::Network) => (2, 0),
        voices::State::Failed(Failure::Disk) => (3, 0),
        voices::State::Failed(Failure::Damaged) => (4, 0),
    };
    ForzacDownload { state, bytes }
}

/// Cancels the download when nobody else follows it.
///
/// # Safety
/// `download` from [`forzac_voice_download`]; it is invalid afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_voice_download_free(download: *mut Download) {
    if !download.is_null() {
        drop(unsafe { Box::from_raw(download) });
    }
}

/// The caller's `changed` and its context; none once the speaker is closed.
type Listener = Arc<Mutex<Option<(extern "C" fn(*mut c_void), Context)>>>;

#[derive(Clone, Copy)]
struct Context(*mut c_void);
// SAFETY: only handed back to the caller's function, which any thread may call.
unsafe impl Send for Context {}

/// A loaded voice ([`Speaker`]).
pub struct SpeakerRef {
    speaker: Speaker,
    listener: Listener,
}

fn speaker(
    load: impl FnOnce() -> Result<Box<dyn Voice>, String> + Send + 'static,
    changed: extern "C" fn(*mut c_void),
    ctx: *mut c_void,
) -> *mut SpeakerRef {
    let listener: Listener = Arc::new(Mutex::new(Some((changed, Context(ctx)))));
    let to = listener.clone();
    let speaker = Speaker::new(load, move || {
        if let Some((changed, ctx)) = *to.lock().unwrap_or_else(PoisonError::into_inner) {
            changed(ctx.0);
        }
    });
    Box::into_raw(Box::new(SpeakerRef { speaker, listener }))
}

/// Loads the downloaded voice from `folder` in the background. `changed(ctx)` is
/// called on other threads, the audio device's too, when [`forzac_reader_update`] or [`forzac_speaker_rate`] has news: it
/// must only wake the main thread. It is not called any more once [`forzac_speaker_close`] returned.
///
/// # Safety
/// As [`forzac_voice_downloaded`]; `ctx` whatever `changed` expects.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_speaker_open(
    voice: u32,
    folder: *const c_char,
    changed: extern "C" fn(*mut c_void),
    ctx: *mut c_void,
) -> *mut SpeakerRef {
    let folder = pack(voice).folder(&unsafe { path(folder) });
    speaker(move || load(&folder), changed, ctx)
}

#[cfg(feature = "silero")]
fn load(folder: &Path) -> Result<Box<dyn Voice>, String> {
    Ok(Box::new(crate::speech::silero::nets::Silero::load(folder)?))
}

#[cfg(not(feature = "silero"))]
fn load(_: &Path) -> Result<Box<dyn Voice>, String> {
    Err("this build has no runtime for the voices".into())
}

/// The voice's samples a second; 0 while it loads, −1 when it did not load.
///
/// # Safety
/// `speaker` from [`forzac_speaker_open`], here and below.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_speaker_rate(speaker: *const SpeakerRef) -> i32 {
    match unsafe { &*speaker }.speaker.phase() {
        Phase::Loading => 0,
        Phase::Ready(hz) => hz as i32,
        Phase::Failed(_) => -1,
    }
}

/// The voice stops and leaves memory in the background. Its readers and outputs stay valid and silent.
///
/// # Safety
/// `speaker` from [`forzac_speaker_open`]; it is invalid afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_speaker_close(speaker: *mut SpeakerRef) {
    if !speaker.is_null() {
        let SpeakerRef { speaker, listener } = *unsafe { Box::from_raw(speaker) };
        *listener.lock().unwrap_or_else(PoisonError::into_inner) = None;
        drop(speaker);
    }
}

/// Before the process exits, after every speaker was closed: waits for their threads ([`aloud::finish`]).
#[unsafe(no_mangle)]
pub extern "C" fn forzac_speakers_finish() {
    aloud::finish();
}

/// The speaker's sound for the audio device; freed with [`forzac_output_free`].
///
/// # Safety
/// `speaker` from [`forzac_speaker_open`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_speaker_output(speaker: *const SpeakerRef) -> *mut Output {
    Box::into_raw(Box::new(unsafe { &*speaker }.speaker.output()))
}

/// The next `count` mono samples into `out` ([`Output::pull`]); on the audio device's thread.
///
/// # Safety
/// `output` from [`forzac_speaker_output`]; `out` writable for `count` samples.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_output_pull(output: *const Output, out: *mut f32, count: u32) {
    // SAFETY: all bits zero is a sample, so the slice is initialised first.
    let out = unsafe {
        std::ptr::write_bytes(out, 0, count as usize);
        std::slice::from_raw_parts_mut(out, count as usize)
    };
    unsafe { &*output }.pull(out);
}

/// # Safety
/// `output` from [`forzac_speaker_output`], no longer pulled from; it is invalid afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_output_free(output: *mut Output) {
    if !output.is_null() {
        drop(unsafe { Box::from_raw(output) });
    }
}

/// A book read aloud ([`Reader`]), used on one thread.
pub struct ReaderRef {
    reader: Reader,
    /// The error last returned.
    error: CString,
}

/// What a reader does now.
#[repr(C)]
pub struct ForzacReading {
    /// The sentence heard, or to be heard when playing goes on: its text is `[start, end)`.
    pub start: ForzacLocator,
    pub end: ForzacLocator,
    pub playing: bool,
    /// Playing with nothing to hear yet.
    pub waiting: bool,
    /// Why reading stopped by itself, for the log, or null; valid until the next call on the reader.
    pub error: *const c_char,
    pub rate: f32,
    /// As [`forzac_reader_set_timer`] takes it.
    pub timer: i32,
    /// Of a timer of minutes, begun ones counted.
    pub minutes_left: u32,
}

/// Reads `book` from the page `[from, to)`, paused; `to` and `resume`, the sentence last read, may be null
/// ([`Reader::new`]). Null when nothing is left to read; freed with [`forzac_reader_free`].
///
/// # Safety
/// `speaker` from [`forzac_speaker_open`]; `book` from `forzac_book`; `to` and `resume` valid or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_reader_new(
    speaker: *const SpeakerRef,
    book: *const BookRef,
    from: ForzacLocator,
    to: *const ForzacLocator,
    resume: *const ForzacLocator,
    rate: f32,
) -> *mut ReaderRef {
    let (speaker, book) = unsafe { (&(*speaker).speaker, (*book).0.clone()) };
    let [to, resume] = unsafe { [to.as_ref(), resume.as_ref()] }.map(|at| at.map(|&at| at.into()));
    let Some(reader) = Reader::new(speaker, book, from.into(), to, resume, rate) else { return std::ptr::null_mut() };
    Box::into_raw(Box::new(ReaderRef { reader, error: CString::default() }))
}

/// Stops reading.
///
/// # Safety
/// `reader` from [`forzac_reader_new`]; it is invalid afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_reader_free(reader: *mut ReaderRef) {
    if !reader.is_null() {
        drop(unsafe { Box::from_raw(reader) });
    }
}

/// # Safety
/// `reader` from [`forzac_reader_new`], here and below.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_reader_state(reader: *mut ReaderRef) -> ForzacReading {
    let r = unsafe { &mut *reader };
    let error = r.reader.error().map(|e| {
        r.error = cstring(&e);
        r.error.as_ptr()
    });
    let sentence = r.reader.sentence();
    ForzacReading {
        start: sentence.start.into(),
        end: sentence.end.into(),
        playing: r.reader.playing(),
        waiting: r.reader.waiting(),
        error: error.unwrap_or(std::ptr::null()),
        rate: r.reader.rate(),
        timer: timer_code(r.reader.timer()),
        minutes_left: r.reader.minutes_left().unwrap_or(0),
    }
}

/// After the speaker's `changed`: follows the voice. True when another sentence is read.
///
/// # Safety
/// As [`forzac_reader_state`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_reader_update(reader: *mut ReaderRef) -> bool {
    unsafe { &mut *reader }.reader.update()
}

/// From the start of the sentence.
///
/// # Safety
/// As [`forzac_reader_state`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_reader_play(reader: *mut ReaderRef) {
    unsafe { &mut *reader }.reader.play();
}

/// Silence at once.
///
/// # Safety
/// As [`forzac_reader_state`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_reader_pause(reader: *mut ReaderRef) {
    unsafe { &mut *reader }.reader.pause();
}

/// To the next sentence or the previous one; false at the book's ends.
///
/// # Safety
/// As [`forzac_reader_state`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_reader_skip(reader: *mut ReaderRef, forward: bool) -> bool {
    unsafe { &mut *reader }.reader.skip(forward)
}

/// The speed, from the next sentence on.
///
/// # Safety
/// As [`forzac_reader_state`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_reader_set_rate(reader: *mut ReaderRef, rate: f32) {
    unsafe { &mut *reader }.reader.set_rate(rate);
}

/// The sleep timer: minutes, 0 off, −1 to the end of the chapter.
///
/// # Safety
/// As [`forzac_reader_state`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_reader_set_timer(reader: *mut ReaderRef, timer: i32) {
    unsafe { &mut *reader }.reader.set_timer(match timer {
        0 => Timer::Off,
        ..0 => Timer::Chapter,
        minutes => Timer::Minutes(minutes as u32),
    });
}

fn timer_code(timer: Timer) -> i32 {
    match timer {
        Timer::Off => 0,
        Timer::Minutes(m) => m as i32,
        Timer::Chapter => -1,
    }
}

/// The timer a click goes to from `timer`.
#[unsafe(no_mangle)]
pub extern "C" fn forzac_next_timer(timer: i32) -> i32 {
    let at = aloud::TIMERS.iter().position(|&t| timer_code(t) == timer).unwrap_or(0);
    timer_code(aloud::TIMERS[(at + 1) % aloud::TIMERS.len()])
}

/// The speed `by` presets from `rate` (`<` −1, `>` 1), staying at the ends; 0: the one a click goes to, round and round.
#[unsafe(no_mangle)]
pub extern "C" fn forzac_next_rate(rate: f32, by: i32) -> f32 {
    if by == 0 { aloud::next_rate(rate) } else { aloud::step_rate(rate, by > 0) }
}

/// The speed reading aloud starts at, as last chosen.
///
/// # Safety
/// `state` from `forzac_state_open`, here and below.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_state_aloud_rate(state: *const State) -> f32 {
    aloud::rate(&unsafe { &*state }.store)
}

/// False when the state cannot be written.
///
/// # Safety
/// As [`forzac_state_aloud_rate`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forzac_state_set_aloud_rate(state: *mut State, rate: f32) -> bool {
    aloud::remember_rate(&mut unsafe { &mut *state }.store, rate).is_ok()
}

#[cfg(test)]
mod tests;
