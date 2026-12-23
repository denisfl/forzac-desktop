//! Silero's networks on PyTorch Lite against Python's references (read-aloud, tasks 1.1 to 1.3): the 30 sentences'
//! ids in, the sound compared with Python's; the stress and homograph networks on the same sentences; load time, RTF
//! and memory. The folder holds `tts.ptl`, `accentor.ptl`, `homosolver.ptl`, the dictionaries and `reference/`, all made
//! by the Android repository's `tools/silero/export.py`. Fails if a sentence is below 0.99. Then the core's front end with
//! these networks: each sentence's plain text must give Python's ids and types (task 2.3).
//!
//!     PYTORCH_LITE=$(scripts/pytorch-macos.sh) cargo run --release -p forzac-core --features silero --example silero -- NETS [threads]
//!     … -- NETS --say out.wav "Любой текст."     the sentence as sound, to listen to

use std::collections::{HashMap, HashSet};
use std::ffi::{CString, c_char, c_int};
use std::path::Path;
use std::time::Instant;

use forzac_core::speech::silero::{FrontEnd, Input, Networks};

const RATE: f64 = 24000.0;
const HOMO: [i64; 2] = [83828, 83829]; // [HOMO] and [/HOMO] in vocab.txt

#[repr(C)]
struct Nets {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn silero_load(tts: *const c_char, accentor: *const c_char, homosolver: *const c_char) -> *mut Nets;
    fn silero_unload(nets: *mut Nets);
    fn silero_free(data: *mut f32);
    fn silero_synthesize(nets: *mut Nets, ids: *const i64, types: *const i64, n: i64, rate: f32, len: *mut usize) -> *mut f32;
    fn silero_stress(nets: *mut Nets, words: *const *const c_char, n: usize, vowels: *mut usize, len: *mut usize) -> *mut f32;
    fn silero_homograph(nets: *mut Nets, ids: *const i64, n: i64, start: i64, end: i64, len: *mut usize) -> *mut f32;
    fn silero_threads(n: c_int) -> c_int;
    fn silero_footprint() -> u64;
}

/// Runs a network and takes its answer over from C++.
fn floats(call: impl FnOnce(*mut usize) -> *mut f32) -> Vec<f32> {
    let mut len = 0;
    let data = call(&mut len);
    assert!(!data.is_null(), "a network failed");
    // SAFETY: the shim returns `len` floats of its own malloc, freed once here.
    unsafe {
        let out = std::slice::from_raw_parts(data, len).to_vec();
        silero_free(data);
        out
    }
}

impl Nets {
    fn synthesize(&mut self, input: &Input) -> Vec<f32> {
        assert_eq!(input.ids.len(), input.type_ids.len());
        let (ids, types, n) = (input.ids.as_ptr(), input.type_ids.as_ptr(), input.ids.len() as i64);
        floats(|len| unsafe { silero_synthesize(self, ids, types, n, 1.0, len) })
    }
}

impl Networks for Nets {
    fn homographs(&mut self, ids: &[Vec<i64>], starts: &[i64], ends: &[i64]) -> Vec<f32> {
        let marks = starts.iter().zip(ends);
        let one = |(ids, (start, end)): (&Vec<i64>, (&i64, &i64))| {
            // One sentence at a time, so without the padding.
            let n = ids.iter().rposition(|id| *id != 0).map_or(0, |last| last + 1) as i64;
            floats(|len| unsafe { silero_homograph(self, ids.as_ptr(), n, *start, *end, len) })[0]
        };
        ids.iter().zip(marks).map(one).collect()
    }

    fn stresses(&mut self, words: &[String]) -> Vec<(Vec<f32>, Vec<f32>)> {
        if words.is_empty() {
            return Vec::new();
        }
        let words: Vec<CString> = words.iter().map(|w| CString::new(w.as_str()).unwrap()).collect();
        let pointers: Vec<_> = words.iter().map(|w| w.as_ptr()).collect();
        let mut vowels = 0;
        let logits = floats(|len| unsafe { silero_stress(self, pointers.as_ptr(), pointers.len(), &mut vowels, len) });
        logits.chunks(logits.len() / words.len()).map(|row| (row[..vowels].to_vec(), row[vowels..].to_vec())).collect()
    }
}

/// `sound` as a 16-bit mono WAV.
fn save(path: &str, sound: &[f32]) {
    let (rate, size) = (RATE as u32, sound.len() as u32 * 2);
    let mut out = [b"RIFF", &(36 + size).to_le_bytes()[..], b"WAVEfmt ", &16u32.to_le_bytes(), &[1, 0, 1, 0]].concat();
    out.extend([&rate.to_le_bytes()[..], &(rate * 2).to_le_bytes(), &[2, 0, 16, 0], b"data", &size.to_le_bytes()].concat());
    out.extend(sound.iter().flat_map(|x| ((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()));
    std::fs::write(path, out).expect("the sound is written");
}

/// The values of `key` in export.py's JSON (`indent=1`, so a key's depth is its indent), up to `end`.
fn values<'a>(json: &'a str, indent: usize, key: &str, end: &'a str) -> impl Iterator<Item = &'a str> {
    let start = format!("\n{}\"{key}\": ", " ".repeat(indent));
    json.split(&start).skip(1).map(|v| v[1..].split(end).next().unwrap()).collect::<Vec<_>>().into_iter()
}

fn longs(list: &str) -> Vec<i64> {
    list.split(',').map(|n| n.trim().parse().expect("a number")).collect()
}

/// The samples of a 16-bit mono WAV as export.py writes it: a 44-byte header, then the data.
fn wav(path: &Path) -> Vec<f64> {
    let bytes = std::fs::read(path).expect("a reference's sound");
    assert_eq!(&bytes[36..40], b"data");
    bytes[44..].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b) as f64 / 32767.0).collect()
}

fn correlation(a: &[f32], b: &[f64]) -> f64 {
    let n = a.len().min(b.len());
    let mean = |v: &mut dyn Iterator<Item = f64>| v.sum::<f64>() / n as f64;
    let (ma, mb) = (mean(&mut a[..n].iter().map(|x| *x as f64)), mean(&mut b[..n].iter().copied()));
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (*x as f64 - ma, y - mb);
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    ab / (aa * bb).sqrt()
}

fn vowels(word: &str) -> usize {
    word.chars().filter(|c| "аоуыэиеяёю".contains(*c)).count()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("usage: silero <folder with the networks and reference/> [threads]");
    let dir = Path::new(&dir);
    let mut threads = args.next();
    let say = threads.take_if(|a| a == "--say").map(|_| (args.next().expect("a WAV file"), args.next().expect("a text")));
    let threads = threads.map_or(0, |n| n.parse().expect("a number of threads"));
    let megabytes = || unsafe { silero_footprint() } as f64 / 1e6;
    println!("{} threads, {:.0} MB before loading", unsafe { silero_threads(threads) }, megabytes());

    let path = |name: &str| CString::new(dir.join(name).to_str().unwrap()).unwrap();
    let (tts, accentor, homosolver) = (path("tts.ptl"), path("accentor.ptl"), path("homosolver.ptl"));
    let t = Instant::now();
    let nets = unsafe { silero_load(tts.as_ptr(), accentor.as_ptr(), homosolver.as_ptr()) };
    assert!(!nets.is_null(), "the networks did not load");
    println!("loaded in {:.0?}, {:.0} MB", t.elapsed(), megabytes());

    let front = FrontEnd::load(dir).expect("the voice's dictionaries");
    if let Some((file, text)) = say {
        // SAFETY: `nets` was loaded above and nothing else uses it.
        let nets = unsafe { &mut *nets };
        let input = front.input(&text, nets).expect("something to read");
        return save(&file, &nets.synthesize(&input));
    }

    let text = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    let json = text("reference/reference.json");
    let refs: Vec<&str> = json.split("\n {").skip(1).collect();
    let string = |r, key| values(r, 2, key, "\"").next().unwrap();

    // The sound. The first sentence is timed on its own, as the reader waits for it: no warming up before it.
    let (mut synthesis, mut sound, mut worst, mut failed) = (0.0, 0.0, 1f64, 0);
    for (i, r) in refs.iter().enumerate() {
        let ids = longs(values(r, 2, "ids", "]").next().unwrap());
        let types = longs(values(r, 2, "type_ids", "]").next().unwrap());
        let input = Input { ids, type_ids: types };
        let t = Instant::now();
        let audio = unsafe { &mut *nets }.synthesize(&input);
        let took = t.elapsed().as_secs_f64();
        let reference = wav(&dir.join(format!("reference/{i:02}.wav")));
        let (length, corr) = (audio.len() as f64 / RATE, correlation(&audio, &reference));
        let same = audio.len() == reference.len();
        println!("{i:02}  {:4.0} ms for {length:.2} s, correlation {corr:.5}{}", took * 1e3, if same { "" } else { ", another length" });
        synthesis += took;
        sound += length;
        worst = worst.min(corr);
        failed += (corr < 0.99 || !same) as usize;
    }
    println!(
        "sound: {} sentences, worst correlation {worst:.5}, {failed} failed; RTF {:.3} ({synthesis:.2} s for {sound:.1} s); {:.0} MB",
        refs.len(),
        synthesis / sound,
        megabytes()
    );

    // The stress network on the words it decides alone: the front end's dictionary, homographs and «ё» left out.
    let exceptions = text("exceptions.tsv");
    let exceptions: HashSet<&str> = exceptions.lines().filter_map(|l| l.split('\t').next()).collect();
    let (mut words, mut expected) = (Vec::new(), Vec::new());
    for r in &refs {
        let letters = |c: char| !c.is_alphabetic() && c != '+';
        let before = string(r, "homo").split(letters).filter(|w| !w.is_empty());
        for (word, stressed) in before.zip(string(r, "stressed").split(letters).filter(|w| !w.is_empty())) {
            if vowels(word) > 1 && !word.contains('+') && !stressed.contains('ё') && !exceptions.contains(word) {
                words.push(word.to_string());
                expected.push(vowels(stressed.split('+').next().unwrap()));
            }
        }
    }
    let logits = unsafe { &mut *nets }.stresses(&words);
    let argmax = |row: &[f32]| (0..row.len()).max_by(|a, b| row[*a].total_cmp(&row[*b])).unwrap();
    let right = logits.iter().zip(&expected).filter(|((row, _), e)| argmax(row) == **e).count();
    println!("stress: {right} of {} words as in Python", words.len());

    // The homograph network on the inputs Python gave it: the reading it chooses is in Python's sentence.
    let homodict = text("homodict.tsv");
    let homodict: HashMap<&str, Vec<&str>> =
        homodict.lines().filter_map(|l| l.split_once('\t')).map(|(w, v)| (w, v.split('\t').collect())).collect();
    let (mut solved, mut inputs) = (0, 0);
    for r in &refs {
        for (marked, ids) in values(r, 4, "text", "\"").zip(values(r, 4, "ids", "]")) {
            let word = marked.split("[HOMO] ").nth(1).unwrap().split(" [/HOMO]").next().unwrap();
            let ids = longs(ids);
            let [start, end] = HOMO.map(|mark| ids.iter().position(|id| *id == mark).expect("a mark") as i64);
            let logit = floats(|len| unsafe { silero_homograph(nets, ids.as_ptr(), ids.len() as i64, start, end, len) })[0];
            let mut variants = homodict[word].clone();
            variants.sort();
            inputs += 1;
            solved += string(r, "homo").contains(variants[(logit > 0.0) as usize]) as usize;
        }
    }
    println!("homographs: {solved} of {inputs} as in Python; {:.0} MB with all three used", megabytes());

    // The whole way from the text.
    let (mut whole, mut took) = (0, 0.0);
    for (i, r) in refs.iter().enumerate() {
        let plain = string(r, "text");
        let t = Instant::now();
        let input = front.input(plain, unsafe { &mut *nets });
        took += t.elapsed().as_secs_f64();
        let list = |key| longs(values(r, 2, key, "]").next().unwrap());
        let same = input == Some(Input { ids: list("ids"), type_ids: list("type_ids") });
        whole += same as usize;
        if !same {
            println!("{i:02}  other ids than Python's: {plain}");
        }
    }
    println!("text to ids: {whole} of {} sentences as in Python, {:.1} ms a sentence", refs.len(), took * 1e3 / refs.len() as f64);
    unsafe { silero_unload(nets) };
    println!("{:.0} MB after unloading", megabytes());
    if failed + (words.len() - right) + (inputs - solved) + (refs.len() - whole) > 0 {
        std::process::exit(1);
    }
}
