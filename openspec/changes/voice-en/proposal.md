> **Draft.** After `read-aloud`. The model is Kokoro-82M, chosen by listening for the Android app's `voice-en`
> (maintainer, 2026-11-26) and confirmed for the desktop (2026-12-23), so both platforms read English with the same
> voice. Specs and design come when `read-aloud` is done; group 1 of [tasks.md](tasks.md) does not wait for it.

## Why

`read-aloud` reads Russian books only. The maintainer's rule is a model made for each language (2026-11-08), and
Silero's English model (`v3_en`) is poor, so English needs a different model than Russian.

## What Changes

- An English voice (`en`) in the voice table: a book in English gets "Read aloud", the voice downloads on first use
  from `voices.forzac.app`, as Xenia does.
- The model is **Kokoro-82M** (Apache-2.0). It needs its own word-to-phoneme step without espeak-ng (misaki's
  dictionaries plus g2p_en for the rest, both Apache-2.0), because proper names fall outside misaki's dictionary; this
  step comes first, checked on a corpus of names.
- English numbers in words (`english_numbers`): Kokoro has no phonemes for digits.
- A second runtime, ONNX Runtime (`ort`), beside the one `read-aloud` chose for Silero. The Russian voice stays Xenia.
- No new settings: one English voice, its accent chosen once (American or British).

## Desktop-specific

- The desktop is open source (MPL-2.0), so GPL components such as espeak-ng would be allowed here, unlike in the
  Android app. They are not used anyway: the point is the same voice on both platforms, and the Android app cannot ship
  them.

## Capabilities

### Modified Capabilities

- `voices`: an English voice in the table, its credit and licence.
- `read-aloud`: English books get "Read aloud"; English numbers.

## Impact

- Core: the English voice behind the `Voice` trait, its G2P, `english_numbers`; ONNX Runtime.
- Packaging: the second runtime's library and licence.
- `voices.forzac.app`: a folder `en-<voice>-1`.
