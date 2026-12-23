//! The voices for reading aloud: one a language, in a list built into the app, downloaded from `voices.forzac.app` when
//! a book is first read aloud. The files come through `curl`, which macOS and the Linux desktops have (GTK's update check
//! uses it too), into a folder beside the voices, checked as they come, and are moved into place together.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use sha2::{Digest, Sha256};

use crate::model::Book;

/// A language's voice.
#[derive(Debug, PartialEq, Eq)]
pub struct Pack {
    /// The first part of a book's language tag.
    pub language: &'static str,
    /// The folder's name.
    pub id: &'static str,
    pub name: &'static str,
    /// Who made it, named with a link as the licence asks.
    pub author: &'static str,
    pub link: &'static str,
    pub licence: &'static str,
    /// The folder with the files of this release; they never change.
    pub url: &'static str,
    pub files: &'static [VoiceFile],
}

#[derive(Debug, PartialEq, Eq)]
pub struct VoiceFile {
    pub name: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

const fn file(name: &'static str, size: u64, sha256: &'static str) -> VoiceFile {
    VoiceFile { name, size, sha256 }
}

/// The voices, one a language. Russian: Silero's `v5_6_ru`, speaker `xenia`, taken apart by the Android
/// repository's `tools/silero/export.py`.
pub const PACKS: &[Pack] = &[Pack {
    language: "ru",
    id: "ru-xenia",
    name: "Xenia",
    author: "Silero",
    link: "https://silero.ai",
    licence: "CC BY-NC-SA 4.0",
    url: "https://voices.forzac.app/ru-xenia-1/",
    files: &[
        file("tts.ptl", 91_924_251, "18a4950a8ba7e1b5b6cca2177e1080257903dadd8e327630816ec01238fe14f3"),
        file("accentor.ptl", 11_002_627, "dbda1afc6f617a9cfa00e8d27748fa4e50b5689a0286fddc5bc09be0f8d6d0cd"),
        file("homosolver.ptl", 117_526_523, "21ed18be5c9486dde5e6a79494e03aa807e2a73208d8572ade6497887be62479"),
        file("vocab.txt", 1_080_682, "ba3e116441d46278b3b13f633351230714118e7b58838951c56288879667bc1f"),
        file("homodict.tsv", 100_008, "5a1879a53b6283da7a474721141bad20bf6f844b556b9ae7b7741433c21556f1"),
        file("phrases.tsv", 1_677_515, "35781dce7a1cf47f2c2728d53d78ad3da24f4ed48b7250f073c384217f6799f5"),
        file("exceptions.tsv", 500_131, "827a100ebc45e4f0e418009655e3e4f99ae605681ca646a5814b17192e9ffd0f"),
    ],
}];

/// The voice for a book's `language` (`speech::language`): `ru`, `ru-RU`.
pub fn of(language: &str) -> Option<&'static Pack> {
    let first = language.split(['-', '_']).next()?;
    PACKS.iter().find(|p| p.language.eq_ignore_ascii_case(first))
}

/// The voice that reads `book`; none for a book without text (a PDF, a picture book).
pub fn of_book(book: &Book) -> Option<&'static Pack> {
    if book.chapters.is_empty() { None } else { of(&super::language(book)) }
}

impl Pack {
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    /// The voice's own folder in `voices`.
    pub fn folder(&self, voices: &Path) -> PathBuf {
        voices.join(self.id)
    }

    /// Every file is there with its size. What is in them was checked when they came.
    pub fn downloaded(&self, voices: &Path) -> bool {
        let folder = self.folder(voices);
        self.files.iter().all(|f| fs::metadata(folder.join(f.name)).is_ok_and(|m| m.is_file() && m.len() == f.size))
    }

    pub fn delete(&self, voices: &Path) -> io::Result<()> {
        remove(&self.folder(voices))
    }
}

/// Removes a folder that may not be there.
fn remove(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Bytes of the voice there so far, of [`Pack::size`].
    Downloading(u64),
    Done,
    Failed(Failure),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// No connection, or the server did not give the file.
    Network,
    /// The files cannot be written: no space, no permission.
    Disk,
    /// A file is not the one in the list.
    Damaged,
}

struct Progress {
    state: Mutex<State>,
    transfer: Mutex<Transfer>,
}

/// The `curl` running, to be stopped when nobody waits any more.
#[derive(Default)]
struct Transfer {
    curl: Option<Child>,
    cancelled: bool,
}

impl Progress {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn transfer(&self) -> MutexGuard<'_, Transfer> {
        self.transfer.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the windows waiting for one voice share.
struct Job {
    folder: PathBuf,
    progress: Arc<Progress>,
}

impl Drop for Job {
    fn drop(&mut self) {
        let mut transfer = self.progress.transfer();
        transfer.cancelled = true;
        if let Some(curl) = &mut transfer.curl {
            let _ = curl.kill();
        }
    }
}

/// A voice being downloaded, for one window. When the last window waiting drops it, the download is cancelled and its
/// files deleted.
pub struct Download(Arc<Job>);

/// The process's downloads, and the turn of their threads: one voice downloads at a time, and a cancelled one clears up
/// before the next begins.
static JOBS: Mutex<Vec<Weak<Job>>> = Mutex::new(Vec::new());
static TURN: Mutex<()> = Mutex::new(());

impl Download {
    /// Downloads `pack` into its folder in `voices` in the background, or follows the download already going.
    pub fn start(pack: &'static Pack, voices: &Path) -> Download {
        let folder = pack.folder(voices);
        let mut jobs = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
        jobs.retain(|j| j.strong_count() > 0);
        let going = |j: &Arc<Job>| j.folder == folder && matches!(*j.progress.state(), State::Downloading(_));
        if let Some(job) = jobs.iter().filter_map(Weak::upgrade).find(going) {
            return Download(job);
        }
        let progress = Arc::new(Progress { state: Mutex::new(State::Downloading(0)), transfer: Mutex::default() });
        let job = Arc::new(Job { folder: folder.clone(), progress: progress.clone() });
        jobs.push(Arc::downgrade(&job));
        // Beside the voices' folder, so the move into it is one rename.
        let part = voices.with_extension("part").join(pack.id);
        std::thread::spawn(move || {
            let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
            let result = fetch(pack, &part, &folder, &progress);
            let _ = remove(&part);
            let _ = part.parent().map(fs::remove_dir);
            *progress.state() = result.map_or_else(State::Failed, |()| State::Done);
        });
        Download(job)
    }

    pub fn state(&self) -> State {
        *self.0.progress.state()
    }
}

/// Gathers the voice in `part` and moves it to `folder`. A cancelled download ends with any failure: nobody waits for it.
fn fetch(pack: &Pack, part: &Path, folder: &Path, progress: &Progress) -> Result<(), Failure> {
    if folder.parent().is_some_and(|voices| pack.downloaded(voices)) {
        return Ok(());
    }
    let disk = |_| Failure::Disk;
    // What a crash left.
    remove(part).map_err(disk)?;
    fs::create_dir_all(part).map_err(disk)?;
    let mut done = 0;
    for file in pack.files {
        let mut transfer = progress.transfer();
        if transfer.cancelled {
            return Err(Failure::Network);
        }
        let mut curl = curl(&format!("{}{}", pack.url, file.name)).map_err(|_| Failure::Network)?;
        let from = curl.stdout.take();
        transfer.curl = Some(curl);
        drop(transfer);
        let kept = from.map_or(Err(Failure::Network), |from| keep(from, file, &part.join(file.name), done, progress));
        let mut transfer = progress.transfer();
        let mut came = false;
        if let Some(mut curl) = transfer.curl.take() {
            if kept.is_err() {
                let _ = curl.kill();
            }
            came = curl.wait().is_ok_and(|status| status.success());
        }
        let same = kept?;
        if !came || transfer.cancelled {
            return Err(Failure::Network);
        }
        if !same {
            return Err(Failure::Damaged);
        }
        done += file.size;
    }
    // A folder there has files missing or of another size.
    remove(folder).map_err(disk)?;
    folder.parent().map_or(Ok(()), fs::create_dir_all).map_err(disk)?;
    fs::rename(part, folder).map_err(disk)
}

/// `curl` as the update check runs it: no cookies, no query, the reader's `~/.curlrc` left out. It gives up on a server
/// that does not answer for 15 s or sends nothing for 30 s. Its output is read here, so it ends with Forzac.
fn curl(url: &str) -> io::Result<Child> {
    let mut curl = Command::new("curl");
    curl.args(["-q", "-fsS", "--connect-timeout", "15", "--speed-limit", "1", "--speed-time", "30"]);
    if cfg!(target_os = "macos") {
        curl.args(["-A", "Forzac"]);
    }
    curl.arg(url).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
}

/// Writes what comes `from` the server to `to`; whether that was `file`. `done`: the bytes of the files before it.
fn keep(mut from: impl Read, file: &VoiceFile, to: &Path, done: u64, progress: &Progress) -> Result<bool, Failure> {
    let mut to = File::create(to).map_err(|_| Failure::Disk)?;
    let (mut hash, mut piece, mut size) = (Sha256::new(), vec![0; 1 << 16], 0);
    loop {
        let n = from.read(&mut piece).map_err(|_| Failure::Network)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > file.size {
            return Err(Failure::Damaged);
        }
        hash.update(&piece[..n]);
        to.write_all(&piece[..n]).map_err(|_| Failure::Disk)?;
        *progress.state() = State::Downloading(done + size);
    }
    let hex: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok(size == file.size && hex == file.sha256)
}

#[cfg(test)]
mod tests;
