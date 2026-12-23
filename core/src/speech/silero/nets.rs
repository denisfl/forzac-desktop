//! Silero's networks on PyTorch Lite (`nets.cpp`), and the voice they make with the front end.

use std::ffi::{CString, c_char, c_int};
use std::path::Path;
use std::ptr::NonNull;

use super::{FrontEnd, Input, Logits, Networks};
use crate::speech::aloud::Voice;

/// Samples a second.
pub const RATE: u32 = 24000;

#[repr(C)]
struct Handle {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn silero_load(tts: *const c_char, accentor: *const c_char, homosolver: *const c_char) -> *mut Handle;
    fn silero_unload(nets: *mut Handle);
    fn silero_free(data: *mut f32);
    fn silero_synthesize(nets: *mut Handle, ids: *const i64, types: *const i64, n: i64, rate: f32, len: *mut usize) -> *mut f32;
    fn silero_stress(nets: *mut Handle, words: *const *const c_char, n: usize, vowels: *mut usize, len: *mut usize) -> *mut f32;
    fn silero_homograph(nets: *mut Handle, ids: *const i64, n: i64, start: i64, end: i64, len: *mut usize) -> *mut f32;
    fn silero_threads(n: c_int) -> c_int;
    fn silero_footprint() -> u64;
}

/// The threads the networks use, set first when `n` is above 0.
pub fn threads(n: i32) -> i32 {
    // SAFETY: a call without pointers.
    unsafe { silero_threads(n) }
}

/// The process's memory in bytes; 0 where it is not measured.
pub fn footprint() -> u64 {
    // SAFETY: a call without pointers.
    unsafe { silero_footprint() }
}

/// The three networks. Used by the thread that loaded them.
pub struct Nets(NonNull<Handle>);

impl Nets {
    /// `tts.ptl`, `accentor.ptl` and `homosolver.ptl` from `dir`.
    pub fn load(dir: &Path) -> Result<Nets, String> {
        let path = |name| CString::new(dir.join(name).as_os_str().as_encoded_bytes()).map_err(|e| e.to_string());
        let (tts, accentor, homosolver) = (path("tts.ptl")?, path("accentor.ptl")?, path("homosolver.ptl")?);
        // SAFETY: three C strings that outlive the call.
        let nets = unsafe { silero_load(tts.as_ptr(), accentor.as_ptr(), homosolver.as_ptr()) };
        NonNull::new(nets).map(Nets).ok_or_else(|| "the voice's networks did not load".into())
    }

    /// `rate` times as fast as the voice speaks.
    pub fn synthesize(&mut self, input: &Input, rate: f32) -> Result<Vec<f32>, String> {
        let n = input.ids.len().min(input.type_ids.len()) as i64;
        // SAFETY: both lists hold `n` numbers.
        floats("synthesis", |len| unsafe { silero_synthesize(self.0.as_ptr(), input.ids.as_ptr(), input.type_ids.as_ptr(), n, rate, len) })
    }
}

impl Drop for Nets {
    fn drop(&mut self) {
        // SAFETY: loaded by `silero_load`, let go once.
        unsafe { silero_unload(self.0.as_ptr()) }
    }
}

/// Runs a network and takes its answer over from C++.
fn floats(what: &str, call: impl FnOnce(*mut usize) -> *mut f32) -> Result<Vec<f32>, String> {
    let mut len = 0;
    let data = call(&mut len);
    if data.is_null() {
        return Err(format!("the voice's network failed: {what}"));
    }
    // SAFETY: the shim returns `len` floats of its own malloc, freed once here.
    unsafe {
        let out = std::slice::from_raw_parts(data, len).to_vec();
        silero_free(data);
        Ok(out)
    }
}

impl Networks for Nets {
    fn homographs(&mut self, ids: &[Vec<i64>], starts: &[i64], ends: &[i64]) -> Result<Vec<f32>, String> {
        let marks = starts.iter().zip(ends);
        let one = |(ids, (start, end)): (&Vec<i64>, (&i64, &i64))| {
            // One sentence at a time, so without the padding.
            let n = ids.iter().rposition(|id| *id != 0).map_or(0, |last| last + 1) as i64;
            // SAFETY: `ids` holds at least `n` numbers.
            let logit = floats("homographs", |len| unsafe { silero_homograph(self.0.as_ptr(), ids.as_ptr(), n, *start, *end, len) })?;
            logit.first().copied().ok_or_else(|| "the voice's network gave nothing".to_string())
        };
        ids.iter().zip(marks).map(one).collect()
    }

    fn stresses(&mut self, words: &[String]) -> Result<Vec<Logits>, String> {
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let words: Vec<CString> = words.iter().map(|w| CString::new(w.as_str())).collect::<Result<_, _>>().map_err(|e| e.to_string())?;
        let pointers: Vec<_> = words.iter().map(|w| w.as_ptr()).collect();
        let mut vowels = 0;
        // SAFETY: `pointers` are C strings that outlive the call.
        let logits =
            floats("stress", |len| unsafe { silero_stress(self.0.as_ptr(), pointers.as_ptr(), pointers.len(), &mut vowels, len) })?;
        let row = logits.len() / words.len();
        if row == 0 || vowels > row {
            return Err("the voice's network gave nothing".into());
        }
        Ok(logits.chunks_exact(row).map(|r| (r[..vowels].to_vec(), r[vowels..].to_vec())).collect())
    }
}

/// The Russian voice, Xenia.
pub struct Silero {
    front: FrontEnd,
    nets: Nets,
}

impl Silero {
    /// Reads the voice from its folder (`voices::Pack::folder`).
    pub fn load(dir: &Path) -> Result<Silero, String> {
        let front = FrontEnd::load(dir).map_err(|e| e.to_string())?;
        Ok(Silero { front, nets: Nets::load(dir)? })
    }
}

impl Voice for Silero {
    fn sample_rate(&self) -> u32 {
        RATE
    }

    fn speak(&mut self, text: &str, rate: f32) -> Result<Vec<f32>, String> {
        match self.front.input(text, &mut self.nets)? {
            Some(input) => self.nets.synthesize(&input, rate),
            None => Ok(Vec::new()),
        }
    }
}
