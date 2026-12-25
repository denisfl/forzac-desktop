## 1. Spike: the runtime

- [x] 1.1 PyTorch Lite 2.1 (lite interpreter, static, no Python) built for macOS arm64; `tts.ptl`, `accentor.ptl`,
  `homosolver.ptl` from the Android app's export run from a Rust example through a C++ shim — ✓ the 30 references:
  correlation ≥ 0.99 with Python's sound; RTF and load time on the M1 — 2026-12-23: built (`scripts/pytorch-macos.sh`)
  and run (`core/examples/silero`, feature `silero`): 1.00000 on 30 of 30, stress and homographs as in Python; on an
  M2 Max RTF 0.026, load 0.6 s (design, decision 2), accepted in place of the M1 (maintainer)
- [x] 1.2 The same for Linux aarch64 and x86_64 (built in `ci/` containers) — ✓ the references pass on the Pi 5 and in
  an x86_64 container; the x86_64 build's CPU requirements (AVX2) written down — 2026-12-23: both built
  (`scripts/pytorch-linux.sh`), 30 of 30 in aarch64 and x86_64 containers; no AVX needed (design, open questions);
  30 of 30 on the Pi 5 (2026-12-24)
- [x] 1.3 Measurements on hardware — ✓ RTF ≤ 0.33 and first sentence ≤ 1.5 s with the networks loaded on the Pi 5 and
  the M1; library size per target ≤ 25 MB; memory while loaded — 2026-12-23, macOS on an M2 Max, not the M1: RTF and
  first sentence within the budgets, 293 MB while loaded; **the size is over: +29.9 MB**, +25.8 MB with only the
  networks' operators (design, decision 2). The M2 Max stands in for the M1 (maintainer). Pi 5, 2026-12-24: RTF 0.082, first sound 1.3 s cold,
  about 480 MB for the whole app while reading. The size is accepted (1.4)
- [x] 1.4 The decision in design.md, decision 2 — ✓ chosen runtime and why; if not PyTorch Lite, this task list is
  updated before group 2 — 2026-12-24: PyTorch Lite, whole, +30 MB accepted

## 2. Core

- [x] 2.1 Sentences from a `Locator` on, with `Locator` ranges and pauses: notes markers skipped, pictures, tables,
  empty lines and code skipped, formulas linear, verse lines, long sentences split at punctuation — ✓ tests ported from
  the Android app's (`:core:model`) plus FB2, EPUB and Markdown samples — 2026-11-30: `core/src/speech.rs`, the Android
  tests plus an FB2 and a Markdown sample (no EPUB one: the same blocks); in the C ABI already (`forzac_sentences`),
  as the iOS app reads it first
- [x] 2.2 `russian_numbers`: numbers and Roman numerals in words, inflected — ✓ the Android app's `RussianNumbersTest`
  cases pass — 2026-12-23: `core/src/speech/russian_numbers.rs`, no regex dependency; 60,000 generated lines read the
  same as by the iOS app's port
- [x] 2.3 The Silero front end (text to ids, stress, homographs, phrases) ported from `SileroText.kt`,
  `SileroStress.kt`, `Silero.kt` — ✓ ids and stresses equal the references for all 30 sentences
  — 2026-12-23: ported (`core/src/speech/silero.rs`, `silero/stress.rs`), the networks behind the `Networks` trait;
  `FORZAC_SILERO=folder cargo test -p forzac-core silero`. All 30 references hold for the prepared text, the homograph
  network's token ids, the final ids and types from the reference's stressed text; 59,142 sentences of real books give
  the same as the iOS app's port with the same stand-in networks. With the real networks
  (`examples/silero`, macOS): 30 of 30 sentences give Python's ids and types from their plain text, 2.5 ms a sentence
- [x] 2.4 The `Voice` trait and the Silero voice; the synthesis worker: one or two sentences ahead, cancel between
  sentences, speed as the model's tempo — ✓ tests with a fake voice: order, cancel, pause, sleep timer ("to the end of
  the chapter" included)
  — 2026-12-23: `core/src/speech/aloud.rs` (a `Speaker` with its worker, a `Reader` a book, `Output::pull` for the audio
  device), Silero in `speech/silero/nets.rs` behind the feature `silero`. A real book in real time (`examples/silero
  --read`, M2 Max): 8 sentences in 40 s without a gap, the first sound 0.11 s after the voice loaded (0.6 s). The shells
  call `aloud::finish` before the process exits
- [x] 2.5 The voice table (`ru-xenia`), download into a temporary folder, SHA-256 checks, one rename into place,
  cancel, one download per process, delete — ✓ tests against a local HTTP server: success, a bad checksum, offline,
  cancel leave the folder as specified
  — 2026-12-23: `core/src/speech/voices.rs`, through `curl`; tested over plain HTTP against a local server, the list
  against the exported files; not yet the whole voice from `voices.forzac.app` (with the player, 3.5 and 4.4). "Downloaded"
  is by the files' names and sizes, their SHA-256 is checked as they come
- [x] 2.6 The C ABI for macOS (`ffi.rs`, `forzac.h`): sentences, the worker, the sound, voice state and progress
  — 2026-12-23: `core/src/ffi/aloud.rs`; the speed is kept in the state. A Swift program over `forzac.h` read a real book
  for 25 s with the real voice through `AVAudioSourceNode` (rendered offline at the real pace, M2 Max): the first sound
  after 0.09 s, no gaps, silence while paused. The macOS build itself still comes without the runtime (5.1)

## 3. GTK shell

- [x] 3.1 Keys `a`, `Shift+A`, `,` `.` `<` `>` — ✓ none taken in either shell or by the help card; the help's "Read
  aloud" section
- [x] 3.2 The top bar's button (headphones icon), only for text books with a voice
- [x] 3.3 Sound through PulseAudio's simple API (design, decision 3), taken from `Output::pull`, pause within 200 ms, device loss pauses — ✓ 30 minutes on
  the Pi 5 without a gap longer than the pause + 150 ms
- [x] 3.4 The highlight in each theme's colour, automatic turns in "Slide" and "Scroll", "Back to reading" — ✓ no extra
  missed frames against key turns (`--turns`-style measurement)
- [x] 3.5 The player: expanded, the pill after 4 s, progress ring and lines, "Try again", speed, sleep timer
- [x] 3.6 MPRIS over GIO D-Bus — ✓ `playerctl play-pause`, `next`, `metadata` on the Pi 5 desktop
- [x] 3.7 Settings › Voices: the row, the credit, Delete with its question

Checked 2026-12-23 in containers and 2026-12-24 on the Pi 5's desktop (Raspberry Pi OS 13), a real novel: 30 minutes
without a gap (the longest silence 1.1 s, at a chapter), 24 to 44 % of one core while reading and none while paused; the
voice downloaded from `voices.forzac.app` and its SHA-256 right; MPRIS through `busctl`. `--turns 40` beside silence: one
frame more missed of 514, once as the voice loads. Headphones unplugged were a virtual output taken away: WirePlumber 0.5.19 pauses, the Pi's
0.5.8 does not (design, 7). Not tried: real Bluetooth headphones, a desktop's own media keys.

## 4. macOS shell

- [x] 4.1 The button, keys and help, as 3.1–3.2 (the button is in the reading bar's toolbar, after Search)
- [ ] 4.2 Sound through `AVAudioEngine`/`AVAudioSourceNode`, taken from `Output::pull`; route change pauses — ✓ 30 minutes on the M1 without a gap;
  AirPods out pauses. Written, heard only for short runs; the 30 minutes and the AirPods are still to be checked
- [x] 4.3 The highlight, automatic turns with Core Animation, "Back to reading". On the way: `Line::glyphs` were not
  shifted with a centred or right-aligned line, so search and highlights in headings were marked left of the text too
- [x] 4.4 The player as 3.5
- [ ] 4.5 Now Playing and remote commands — ✓ Control Centre shows the book, the keyboard's play/pause key works. Written, not checked yet: neither Control Centre nor the key
- [x] 4.6 Settings › Voices as 3.7, and the credit in About

## 5. Packaging and the voice's release

- [x] 5.1 The runtime in the DMG, the archives, the `.deb` and both PKGBUILDs, `curl` a dependency on Linux; its licence
  beside the app's — ✓
  `ci/` containers (Arch, Debian 13, Fedora) install and read the references; size growth recorded in
  `docs/publishing.md`
- [x] 5.2 `voices.forzac.app/ru-xenia-1/`, already served for the iOS app: the licence text and a note beside the files
  (CC BY-NC-SA 4.0, credit and link, converted by `export.py` with weights unchanged, no commercial use) — ✓ the
  files' SHA-256 equal the app's table — 2026-12-25: `LICENSE.txt` there, kept in `docs/voices/ru-xenia-1/`
- [x] 5.3 The release workflow builds the runtime per target (or caches it) — ✓ a tag builds all assets — v0.21.0,
  2026-12-24: 9 minutes from the cache that CI on `main` had filled

## 6. Words

- [x] 6.1 Strings in English and Russian (`i18n`): the button, the player's lines, the Voices section, the question on
  delete, the errors — done with the macOS player; the GTK shell adds its own if it needs others
- [x] 6.2 README (features, keys, the voices' folder, the new request), `docs/android-parity.md`
- [ ] 6.3 The Android repository: `docs/platforms.md` (read aloud on macOS and Linux, free), the site's desktop page,
  `site/public/llms.txt` (voices' folder, uninstall removes it, troubleshooting a failed download), the privacy policy's
  paragraph on the voice download

## 7. Checks on hardware

- [ ] 7.1 A Russian novel read for an hour on the Pi 5 and on the M1: no gaps, the position follows, closing and
  reopening the book continues at the sentence
- [ ] 7.2 First sound: warm ≤ 1.5 s, cold within 1.5 s + 3 s, on both — the Pi 5: 1.3 s with the networks still to load
- [x] 7.3 Idle: paused and closed players use no CPU; networks unloaded 3 minutes after closing — the Pi 5, 2026-12-24:
  0 ticks in 10 s paused, 491 → 285 MB after closing; the Mac on 2026-12-23
- [ ] 7.4 Memory on a 4 GB Raspberry Pi (or with the Pi 5 limited to 4 GB): reading aloud works beside the library
