use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::*;

const FILES: &[VoiceFile] = &[
    file("a.txt", 5, "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"),
    file("b.txt", 5, "486ea46224d1bb4fb680f34f7c9ad96a8f24ec88be73ea8e5a6c65260e9cb8a7"),
];

/// What the server does with `b.txt`; `a.txt` is always "hello".
#[derive(Clone, Copy)]
enum B {
    Whole,
    Damaged,
    Longer,
    Missing,
    /// Two bytes and the end of the connection.
    Broken,
    /// Two bytes, then nothing until the reader goes.
    Stuck,
}

/// A local server for one test, its requests, and an empty folder.
struct Server {
    pack: &'static Pack,
    requests: Arc<Mutex<Vec<String>>>,
    b: Arc<Mutex<B>>,
    root: PathBuf,
}

impl Server {
    fn new(b: B) -> Server {
        static N: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!("forzac-voices-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/ru-test-1/", listener.local_addr().unwrap());
        let (requests, b) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(b)));
        let (seen, how) = (requests.clone(), b.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (seen, how) = (seen.clone(), *how.lock().unwrap());
                std::thread::spawn(move || answer(stream.unwrap(), &seen, how));
            }
        });
        let pack = Pack { language: "ru", id: "ru-test", name: "", author: "", link: "", licence: "", url: url.leak(), files: FILES };
        Server { pack: Box::leak(Box::new(pack)), requests, b, root }
    }

    fn voices(&self) -> PathBuf {
        self.root.join("voices")
    }

    fn start(&self) -> Download {
        Download::start(self.pack, &self.voices())
    }

    /// Nothing of a download is left.
    fn clean(&self) -> bool {
        !self.root.join("voices.part").exists() && !self.pack.folder(&self.voices()).exists()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn answer(mut stream: TcpStream, seen: &Mutex<Vec<String>>, b: B) {
    let (mut request, mut byte) = (Vec::new(), [0]);
    while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
        request.push(byte[0]);
    }
    let request = String::from_utf8(request).unwrap();
    let is_b = request.starts_with("GET /ru-test-1/b.txt ");
    seen.lock().unwrap().push(request);
    let (status, body) = match b {
        _ if !is_b => ("200 OK", "hello"),
        B::Whole => ("200 OK", "world"),
        B::Damaged => ("200 OK", "worlD"),
        B::Longer => ("200 OK", "world!"),
        B::Missing => ("404 Not Found", "there is no such file"),
        B::Broken | B::Stuck => ("200 OK", "wo"),
    };
    let length = if is_b && matches!(b, B::Broken | B::Stuck) { 5 } else { body.len() };
    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}");
    if is_b && matches!(b, B::Stuck) {
        let _ = stream.read(&mut byte);
    }
}

fn wait(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn ended(download: &Download) -> State {
    wait("the download did not end", || !matches!(download.state(), State::Downloading(_)));
    download.state()
}

#[test]
fn the_russian_voice() {
    let pack = of("ru-RU").unwrap();
    assert_eq!((pack.id, pack.size()), ("ru-xenia", 223_811_737));
    assert_eq!(of("RU").map(|p| p.id), Some("ru-xenia"));
    assert_eq!((of("de"), of("rus"), of("")), (None, None, None));
    assert!(pack.url.starts_with("https://voices.forzac.app/") && pack.url.ends_with('/'));
}

/// The list against the exported voice, when it is there.
#[test]
fn the_list_is_the_exported_voice() {
    let Some(dir) = std::env::var_os("FORZAC_SILERO").map(PathBuf::from) else {
        return eprintln!("FORZAC_SILERO is not set: skipped");
    };
    let copy = std::env::temp_dir().join(format!("forzac-voice-copy-{}", std::process::id()));
    let progress = Progress { state: Mutex::new(State::Done), transfer: Mutex::default() };
    for f in of("ru").unwrap().files {
        assert_eq!(keep(File::open(dir.join(f.name)).unwrap(), f, &copy, 0, &progress), Ok(true), "{}", f.name);
    }
    fs::remove_file(copy).unwrap();
}

#[test]
fn a_voice_comes_whole_into_its_folder() {
    let s = Server::new(B::Whole);
    let voices = s.voices();
    // Files of another size are no voice; they are replaced.
    fs::create_dir_all(s.pack.folder(&voices)).unwrap();
    fs::write(s.pack.folder(&voices).join("a.txt"), "hel").unwrap();
    assert!(!s.pack.downloaded(&voices));
    assert_eq!(ended(&s.start()), State::Done);
    assert!(s.pack.downloaded(&voices));
    assert_eq!(fs::read_to_string(s.pack.folder(&voices).join("b.txt")).unwrap(), "world");
    assert!(!s.root.join("voices.part").exists());

    let requests = s.requests.lock().unwrap().join("");
    assert!(requests.starts_with("GET /ru-test-1/a.txt HTTP/1.1\r\n"), "no query: {requests}");
    assert!(requests.contains(if cfg!(target_os = "macos") { "User-Agent: Forzac\r\n" } else { "User-Agent: curl/" }));
    assert!(!requests.contains("Cookie") && !requests.contains("Referer"));

    // It is there: nothing is asked for again.
    let before = s.requests.lock().unwrap().len();
    drop(requests);
    assert_eq!(ended(&s.start()), State::Done);
    assert_eq!(s.requests.lock().unwrap().len(), before);
    s.pack.delete(&voices).unwrap();
    assert!(!s.pack.downloaded(&voices) && s.clean());
    s.pack.delete(&voices).unwrap();
}

#[test]
fn a_damaged_file_leaves_nothing_and_may_be_tried_again() {
    for b in [B::Damaged, B::Longer] {
        let s = Server::new(b);
        assert_eq!(ended(&s.start()), State::Failed(Failure::Damaged));
        assert!(s.clean());
        *s.b.lock().unwrap() = B::Whole;
        assert_eq!(ended(&s.start()), State::Done);
    }
}

#[test]
fn no_file_a_broken_connection_or_no_server() {
    let s = Server::new(B::Missing);
    for b in [B::Missing, B::Broken] {
        *s.b.lock().unwrap() = b;
        assert_eq!(ended(&s.start()), State::Failed(Failure::Network));
        assert!(s.clean());
    }
    // A port nobody listens on.
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let pack = Pack {
        language: "ru",
        id: "ru-test",
        name: "",
        author: "",
        link: "",
        licence: "",
        url: format!("http://127.0.0.1:{port}/").leak(),
        files: FILES,
    };
    let download = Download::start(Box::leak(Box::new(pack)), &s.voices());
    assert_eq!(ended(&download), State::Failed(Failure::Network));
    assert!(s.clean());
}

#[test]
fn a_folder_that_cannot_be_written() {
    let s = Server::new(B::Whole);
    fs::write(&s.root, "a file where the folder would be").unwrap();
    assert_eq!(ended(&s.start()), State::Failed(Failure::Disk));
    fs::remove_file(&s.root).unwrap();
}

#[test]
fn two_windows_share_a_download_and_the_last_one_cancels_it() {
    let s = Server::new(B::Stuck);
    let one = s.start();
    wait("the second file begins", || matches!(one.state(), State::Downloading(n) if n >= 5));
    let two = s.start();
    assert_eq!(two.state(), one.state());
    drop(one);
    std::thread::sleep(Duration::from_millis(250));
    assert!(matches!(two.state(), State::Downloading(_)), "one window still waits");
    assert_eq!(s.requests.lock().unwrap().len(), 2, "each file once");
    drop(two);
    // Asked for again at once: after the cancelled one cleared up.
    *s.b.lock().unwrap() = B::Whole;
    let three = s.start();
    assert_eq!(ended(&three), State::Done);

    s.pack.delete(&s.voices()).unwrap();
    *s.b.lock().unwrap() = B::Stuck;
    let four = s.start();
    wait("the second file begins", || matches!(four.state(), State::Downloading(n) if n >= 5));
    drop(four);
    wait("the partial files are deleted", || s.clean());
}
