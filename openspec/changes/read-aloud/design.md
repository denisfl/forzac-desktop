## Context

The Android app reads aloud since Forzac Pro 1.1 (Android repository: changes `read-aloud` and `pro`). What it has, and
this change ports or reuses:

- **The model**: Silero `v5_6_ru`, speaker `xenia`, 24 kHz. `tools/silero/export.py` takes Silero's `torch.package`
  apart into three TorchScript networks saved for the PyTorch Lite interpreter — `tts.ptl` (text to sound),
  `accentor.ptl` (stress), `homosolver.ptl` (homographs) — plus the front end's data (`vocab.txt`, `exceptions.tsv`,
  `homodict.tsv`, `phrases.tsv`) and references: what each step of Silero's own `apply_tts` gives for 30 sentences, and
  their sound. About 223 MB in all, almost all of it weights (they do not compress).
- **The front end** in Kotlin (`silero/…/speech/silero/`: `Silero.kt`, `SileroText.kt`, `SileroStress.kt`, about 570
  lines): the text to token ids, stress and homographs, the networks' inputs; the speed is the model's own tempo input.
- **The text** in pure Kotlin (`:core:model`): sentences with pauses, notes and pictures skipped, `RussianNumbers`
  (numbers and Roman numerals in words, inflected).
- **Measured**: RTF 0.043 on the Nothing Phone (2) (Snapdragon 8+ Gen 1), first sound 0.4 s once the networks are
  loaded, loading them 1.4 s; ~300 MB of memory while loaded.

The desktop core is Rust with no platform code (`CLAUDE.md`); the shells are GTK 4 in Rust and AppKit in Swift over a C
ABI. The reference hardware: the Raspberry Pi 5 (Cortex-A76, 8 GB), the M1 MacBook Pro.

## Goals / Non-Goals

**Goals:**
- Russian books read aloud with the same voice as on Android, offline once the voice is downloaded, free.
- The same behaviour as the Android app's read-aloud where the platform allows (start, highlight, following, player,
  speed, sleep timer), with desktop keys and the system's media controls.
- A shape that takes the next language's voice — possibly another kind of model and runtime (`voice-en`) — without
  touching the player or the shells.
- Budgets: first sound ≤ 1.5 s with the voice loaded; RTF ≤ 0.33 on the Pi 5 (synthesis three times faster than the
  voice); no extra missed frames on automatic page turns; no CPU while paused.

**Non-Goals:**
- Languages other than Russian (`voice-en`, later changes per language).
- System voices (`AVSpeechSynthesizer`, Speech Dispatcher): the maintainer turned them down on Android (2026-11-05).
- A voice picker, pitch, volume of its own, exporting audio files.
- Intel Macs (not supported by the app at all).

## Decisions

### 1. One voice per language, built into the app's list
- A table in the core: language → voice (id `ru-xenia`, name, files with size and SHA-256, credit, licence, the kind of
  model). New voices come with app versions; no catalogue request, so there is nothing to fetch until the reader asks
  for a voice.
- Russian uses Silero because Silero is the best Russian voice the maintainer found and the Android app already ships
  it. Silero's English (`v3_en`) is poor (maintainer, 2026-11-08), so English is `voice-en` with another model.
- The engine behind a voice is a trait in the core (`Voice::speak(text, rate) -> Pcm`, sample rate, the longest input),
  so a voice of another kind (Kokoro, Supertonic) plugs in without changing the player.

### 2. The runtime: decided by a spike, cheapest first
Silero ships as TorchScript; the Android app runs it with the PyTorch Lite interpreter 2.1 (rebuilt from source for
16 KB pages, `tools/pytorch-lite/build.sh` in the Android repository).

1. **PyTorch Lite 2.1 built for macOS arm64, Linux aarch64 and Linux x86_64** (`BUILD_LITE_INTERPRETER=1`, static,
   no Python), called from the core through a small C++ shim (`cc` crate) — the default.
   - For: runs exactly the `.ptl` files and passes exactly the references the Android app does; one export for both
     platforms; small (the Android `.so` is about 15 MB).
   - Against: an old PyTorch built with new compilers; three builds to keep; x86_64 needs a check for CPUs without
     AVX2.
   - Check: the 30 references give sound with correlation ≥ 0.99 against Python's; RTF on the Pi 5 and the M1; the
     library's size per target.
2. **libtorch (full TorchScript) through `tch`**: loads TorchScript, prebuilt for all three targets — but 150–250 MB
   unpacked, ten times the app. Only if 1 does not build, and then downloaded with the voice rather than shipped.
3. **ONNX Runtime through `ort`**: prebuilt, maintained, about 15–20 MB, and the likely runtime of an English voice
   (Kokoro and Supertonic are ONNX). But Silero's networks do not export to ONNX as they are (dictionaries and lists in
   `forward`); they would have to be re-described in Python, as RuVoice did. Revisited with `voice-en`: if English
   brings ONNX Runtime, moving Russian onto it removes the second runtime — a change of its own.

**Default:** option 1 if it builds and passes the references on all three targets within the budgets.

**Measured on macOS arm64, 2026-12-23** (`scripts/pytorch-macos.sh`, `core/examples/silero`; the decision, task 1.4, is
still open). The machine was an **M2 Max** MacBook Pro (macOS 15.7, other builds running beside), not the M1:

| | Result | Budget |
|---|---|---|
| Sound against Python's | correlation 1.00000 on 30 of 30, the same lengths | ≥ 0.99 |
| Stress and homographs | 106 of 106 words, 15 of 15 inputs as in Python | — |
| RTF, 6 threads (the default) | 0.026–0.030 | ≤ 0.33 |
| RTF, 1 thread | 0.054 | ≤ 0.33 |
| First sentence (5.6 s of sound), no warming up | 0.13–0.20 s; 0.28 s on 1 thread | ≤ 1.5 s |
| Loading the three networks, files in the disk cache | 0.6 s | — |
| Memory | 266 MB loaded, 293 MB after 30 sentences, 360 MB at the peak, 60 MB after unloading | — |
| Added to a stripped binary (`bench`, 3.9 MB → 33.8 MB) | **29.9 MB** (28.5 MiB), 9.0 MB zipped | ≤ 25 MB: **over** |

The maintainer accepted the M2 Max in place of the M1 (2026-12-23). The M1 is expected within the time budgets, not
measured: the same networks and PyTorch give RTF 0.057 on the older
A10X (iPad Pro 10.5, the iOS app's spike).

**Linux aarch64, 2026-12-23** (`scripts/pytorch-linux.sh` in Debian 12, run in a Fedora container on the M2 Max; not the
Pi 5): the same 30, 106 and 15 as in Python; RTF 0.079 (Eigen's matrices, no Accelerate). The stripped GTK program grows
from 8.7 to 38.3 MB: **29.5 MB**, over the budget as on macOS.

**Raspberry Pi 5, 2026-12-24** (Raspberry Pi OS 13, its desktop at 1080p60): the same 30, 106 and 15; RTF 0.082 on
4 threads, 0.141 on 1; the voice downloaded from `voices.forzac.app` in 15 s; the first sound about 1.3 s after the key
with the networks still to load from the disk cache; 44 % of one core while reading, nothing while paused.

**Decided (the maintainer, 2026-12-24): PyTorch Lite, whole, and its 30 MB accepted** over the 25 MB budget. The
smaller builds below stay for later.

What could shrink the runtime:
- **Only the operators of the three networks** (`SELECTED_OP_LIST`, 147 names from the `.ptl` files' `bytecode.pkl`),
  built as a trial: passes every reference at the same speed, adds 25.8 MB (24.6 MiB), 7.6 MB zipped — still just over.
  A new export with another operator would need a new list.
- **The Sobol sequence's table**, 3.2 MB of numbers no network uses, stays even in that build. With both, about 22.5 MB:
  an estimate, not built; it needs a patch to PyTorch or a stub at linking.
- Not worth it: XNNPACK and QNNPACK, 0.3 MB together once linked.
- The rest is mostly kernels (9.3 MB) and operator registration (6.6 MB); a tracing-based build would cut there, with a
  tracer run over the networks. Not tried.

### 3. What lives where
- **Core** (`core/src/speech/`): the sentences of a book from a `Locator` on, each with its `Locator` range and its
  pause, from the same model the typesetter uses (so the highlight is exactly the sentence); `russian_numbers` and the
  Silero front end ported from Kotlin, tested against the Android app's tests and Silero's references; a synthesis
  worker thread that keeps one or two sentences ahead and can be cancelled between sentences; the voice table, its
  download and checks. Pure computation and files — still no platform code; the runtime is a native library like
  PDFium is for the GTK shell.
- **Shells**: sound output, the highlight (a range drawn like a search match, a redraw only), turning the page, the
  player, keys, the system's media controls, the Voices section.
- **Sound**: the core gives one stream of 24 kHz mono `f32`, the pauses as silence in it (`Output::pull`), and the
  device takes it on a thread of its own: GTK — PulseAudio's simple API
  (three functions of `libpulse-simple`, declared in `aloud.rs`), which PipeWire answers on every target distribution,
  written a fiftieth of a second at a time with a tenth ahead. Not ALSA, tried first: its way to PipeWire is a plugin
  package that Raspberry Pi OS 13 comes without, so the sound went to HDMI past PipeWire, or nowhere (`snd_pcm_open`
  failed on the Pi 5, 2026-12-24). Not `cpal`: ALSA too, with dozens of crates; macOS — `AVAudioEngine` with an `AVAudioSourceNode`. Not sentences scheduled as buffers in each
  shell (`AVAudioPlayerNode`, as on iOS): a buffer given cannot be taken back, so a new speed would come a sentence late
  and the sleep timer would let the next one begin; and pausing, order and the timer are written and tested once.

### 4. Where the voice comes from
- **`voices.forzac.app`**, a folder per release of a voice (`ru-xenia-1/`), its files never changed afterwards: the
  same address and the same files the iOS app already downloads. Not the app's GitHub releases: the voice is not
  MPL-2.0 and versions apart from the app; the app's `releases/latest` links stay the app's.
- **Not Silero's own server**: it serves the `torch.package` (`.pt`), which needs Python to take apart.
- **Not inside the app**: +223 MB to every download for a feature many readers never use.
- The files are the same as the Android app's `voice_ru` pack, so `export.py` stays the one place they are made.
- Download over HTTPS under the update check's rules (`update-check`), by the core through `curl`, as GTK's update check:
  no HTTP and TLS library in the app for one download; files land in a temporary folder,
  are checked against the SHA-256 built into the app, then moved into place in one rename.

### 5. Loading, warming up, memory
The networks load when the reader presses "Read aloud", stay loaded 3 minutes after the player closes, and are unloaded
when the last book window closes. Not already when the menu opens, as on Android: on a computer the key `a` needs no
menu, and loading takes 0.6 s (M2 Max) — not worth 300 MB for everyone who only opens the menu. The Pi 5 may decide
otherwise (task 7.4). Memory while loaded: about 300 MB, acceptable on the 8 GB
Pi 5 and on Macs; a 4 GB Pi is checked in task 7.4.

### 6. Keys and the player
- `a` for "aloud" is free in both shells (checked in task 3.1); `,` `.` for sentences and `<` `>` for speed follow
  common media-player keys; `Shift+A` closes. `Space` stays the page key: the book's own keys keep working while
  listening.
- The player is the Android app's, drawn in the theme's colours at the page's foot; the pill in place of the page
  number keeps the last lines visible.

### 7. Media controls
- macOS: `MPNowPlayingInfoCenter` (title = the book, artist = the author, album = the chapter) and
  `MPRemoteCommandCenter` (play, pause, toggle, next/previous track = sentence). An `AVAudioEngine` configuration
  change (the output device went away) pauses. The engine runs only while the voice speaks: paused, it is stopped and
  let go, and is made anew for the device there is on the next play. Measured on the M2 Max: 4.1 % of one core while
  reading, 0.03 % paused, 0.02 % closed.
- Linux: an MPRIS player `org.mpris.MediaPlayer2.forzac` over GIO's D-Bus, alive only while reading aloud; Hyprland
  and Omarchy bind media keys through `playerctl`, GNOME and KDE show it in their media widgets. A write error
  (the sound server went away) pauses. When the output in use goes away, the server moves the stream to the next one,
  and WirePlumber pauses the players it knows by MPRIS (`linking.pause-playback`, on by default): checked with 0.5.19
  (Fedora, 2026-12-24). Raspberry Pi OS 13 has 0.5.8, without it: there the voice goes on through the next output.
  Accepted for now: the Pi 5 has no speakers of its own, and our own watch of the output would need the asynchronous API.

### 8. Licences and pricing
- `v5_6_ru` is CC BY-NC-SA 4.0 (silero-models' LICENSE), and Silero says its models are free for individuals and
  non-commercial projects. The desktop app is free and open source, so it uses the voice under the licence itself.
- What CC BY-NC-SA asks, and where it is met:
  - the credit and a link: "Xenia voice by Silero" → silero.ai (the text agreed for Android), in Settings › Voices and
    About;
  - the licence: its text among the app's licences and beside the files on `voices.forzac.app`;
  - the changes: the licence note says the files are Silero's networks converted for the PyTorch Lite interpreter by
    `tools/silero/export.py` (Android repository), weights unchanged;
  - share-alike: the converted files are published under CC BY-NC-SA 4.0 too;
  - non-commercial: the note says the voice files may not be used commercially. The app's MPL-2.0 does not extend to
    them.
- **Pricing.** Reading aloud is free on the desktop, voice included (maintainer, 2026-11-08).
- PyTorch is BSD-3-Clause: its licence goes with the app's licences.

## Risks / Trade-offs

- [PyTorch Lite 2.1 does not build for one of the targets] → option 2 or 3 of decision 2; the spike runs first, before
  any UI work.
- [The Pi 5 is too slow] → measured first (task 1.3). Silero runs at RTF 0.043 on the Nothing Phone (2); a CPU seven
  times slower still meets 0.33, and the Pi 5's Cortex-A76 at 2.4 GHz is not expected to be that far behind.
- [A 223 MB download surprises someone on a metered connection] → the player shows the size before the first byte
  ("0 of 223 MB") and closing it cancels; no download starts without the reader pressing "Read aloud".
- [Two runtimes once English arrives] → accepted for now (+~15 MB); revisited with `voice-en`.

## Migration Plan

Nothing to migrate: a new feature, a new folder for voices. "Read aloud" stays hidden by a build flag until the change
is complete, so the code can land on `main` early.

## Open Questions

- How fast the voice is on an x86_64 CPU without AVX. It does run there: x86_64 passes the 30 references (Rosetta), and
  the first 26 of them on an emulated Nehalem (2008, SSE4.2 only) before the run was cut off for time (2026-12-23).
- Whether the Linux archive's GTK shell should inhibit screen locking while reading aloud (probably not: the voice is
  for listening with the screen off).
