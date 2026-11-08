## Why

Forzac for Android reads Russian books aloud with Silero's "Xenia" voice, offline (Forzac Pro 1.1, change `pro` in
the Android repository). The desktop is free and open source, and the maintainer wants reading aloud there too, free
(2026-11-08): listen to a book at the desk, in the kitchen or with the eyes closed, and pick it up on the page where the
voice stopped.

The maintainer's rule for voices: each language gets its own model, chosen for that language, rather than one
multilingual model that is mediocre everywhere. Silero is good for Russian only (its English is poor), so this change
ships Russian; English comes with another model in `voice-en`, and further languages as their own changes.

## What Changes

- **"Read aloud"** in a book window: a button in the menu's top bar and the key `a`, for a text book whose language has
  a voice. Reading starts from the first sentence that begins on the page, goes sentence by sentence to the end of the
  book, highlights the sentence being read and turns the page by itself; the `Locator` follows the voice.
- **The player**: a bar at the foot of the page while reading (pause/play, previous and next sentence, speed presets,
  sleep timer, close), shrinking to a pill after 4 s, as on Android. Keys for all of it. The system's media keys work:
  Now Playing on macOS, MPRIS on Linux (`playerctl`, media keys in Hyprland, GNOME and KDE).
- **One voice per language, no voice picker.** The first: Russian — Silero `v5_6_ru`, voice `xenia`, the same model
  and voice the Android app ships, so a reader hears the same voice on the phone and the computer.
- **The voice downloads on first use** (about 223 MB): the first "Read aloud" in a Russian book downloads it from
  `voices.forzac.app`, checks it against a SHA-256 built into the app and starts reading; the player shows the progress.
  Settings list the downloaded voices with their size, a Delete button and the voice's credit.
- **Books in a language without a voice have no "Read aloud"**: no system voices (the maintainer's decision for
  Android, 2026-11-05, applies here too). PDFs and picture books have none either.
- **The core** gets the speech side: sentences from the book model with their `Locator` ranges, numbers and Roman
  numerals in words, Silero's text front end (stress, homographs — a port of the Android app's), synthesis ahead of the
  voice on a worker thread. The shells play the sound, draw the highlight and the player, and talk to the system's
  media controls.
- **The runtime** that runs Silero's networks is decided by the spike in task group 1; the default is the PyTorch Lite
  interpreter built for the three desktop targets, which runs exactly the files the Android app runs.
- No new settings: speed and the sleep timer are presets in the player, remembered, as on Android.

## Capabilities

### New Capabilities

- `read-aloud`: starting and stopping, what is read and how, the highlight and following it, the player, speed, the
  sleep timer, media keys, keys and budgets.
- `voices`: one voice per language, the download on first use, where voice files live, deleting a voice, credits and
  licences.

### Modified Capabilities

- `update-check`: Forzac sends one more kind of request — downloading a voice the reader asked for — under the same
  rules (HTTPS, user agent, nothing about the reader), from `voices.forzac.app`.
- `settings`: a "Voices" section.

## Impact

- **Core** (`core/`): a `speech` module (sentences, Russian numbers, the Silero front end, the synthesis worker), the
  runtime binding, the voice manifest and download, the C ABI for macOS (`core/src/ffi.rs`, `macos/forzac.h`).
- **GTK shell**: audio output, the button and keys, the player bar, the highlight, MPRIS over D-Bus, the Voices section.
- **macOS shell**: `AVAudioEngine` output, the same UI, `MPNowPlayingInfoCenter` and `MPRemoteCommandCenter`.
- **Packaging**: the runtime library in the DMG, the archives, the `.deb` and the PKGBUILDs; its licence (BSD-3-Clause
  for PyTorch). The app grows by the runtime's size (budget: +25 MB); the voice is not in the app.
- **Voice files**: `voices.forzac.app`, where the iOS app already gets the same files.
- **Privacy**: a new request, made only when the reader starts reading a book whose voice is not downloaded yet. The
  README, the site's download page, `forzac.app/llms.txt` and the privacy policy say so.
- **Licence**: `v5_6_ru` is CC BY-NC-SA 4.0, and Silero says its models are free for individuals and non-commercial
  projects. The desktop app is free and open source, so the voice ships under that licence with the credit, the
  licence text and a note that the files are converted.
- **Pricing**: free, voice included (maintainer, 2026-11-08).
