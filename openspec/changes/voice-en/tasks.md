Group 1 needs nothing from `read-aloud`: core only, no window, no sound output, no settings. It is open to contributors
and lands as four pull requests, in order, each reviewed and merged before the next. Group 2 is the maintainer's.

Pull request #1 (`tts`, by Gandalf-Rus) has a Kokoro backend; "from #1" names what carries over.

## 1. English text to sound, in the core

- [ ] 1.1 `core/src/speech/english_numbers.rs`: a sentence with its numbers in words — cardinals with thousands
  separators, ordinals, years, decimals, money, percentages, times, ranges, Roman numerals after a name or "Chapter"
  (but not the pronoun "I"). A pure function, no new dependency — ✓ a table of tests: "In 1984" → "In nineteen
  eighty-four", "10,000 men" → "ten thousand men", "the 21st" → "the twenty-first", "Henry VIII" → "Henry the Eighth",
  "Chapter XIV" → "Chapter fourteen"; no digit is left in any output
- [ ] 1.2 `core/src/speech/english.rs`: words to Kokoro's phonemes from misaki's dictionaries (`us_gold`, `us_silver`,
  Apache-2.0) at a pinned revision. From #1: `EnglishLexicon`, the endings (-s, -ed, -ing), `encode_kokoro_ipa` and the
  token table. New: accented letters ("café", "Brontë"), abbreviations matched as whole words only ("Mr.", "Dr."), and
  nothing dropped in silence: a character without a token is an error in tests — ✓ phonemes equal misaki's (without
  espeak) for 100 sentences of public-domain prose; the difference listed where a word's part of speech decides
- [ ] 1.3 Words outside the dictionaries, above all names. #1's letter rules give no stress; compare them with g2p_en
  (Apache-2.0: CMUdict and a small network) mapped to misaki's phonemes — ✓ a list of 100 names from public-domain
  novels (Natasha, Dmitri, Bennet, Phileas…), samples of both, the maintainer picks by ear; no GPL code or data
- [ ] 1.4 Kokoro-82M int8 through ONNX Runtime behind a Cargo feature that is off by default, with
  `core/examples/kokoro.rs`: text in, WAV out. From #1: `KokoroBackend` without the list of voices, and
  `scripts/onnxruntime.sh`. One voice, `af_heart` until 2.1 — ✓ sound against the Python reference (correlation ≥ 0.99
  for the same phonemes); model files pinned by revision and SHA-256; load time, RTF and memory on Linux x86_64 from the
  author, on the Pi 5 and the M1 from the maintainer (RTF ≤ 0.33)

## 2. After `read-aloud`

- [ ] 2.1 The voice and its accent chosen by ear: one, no picker
- [ ] 2.2 Specs and design; Kokoro behind the `Voice` trait; the voice in the table and on `voices.forzac.app`; "Read
  aloud" in English books
- [ ] 2.3 ONNX Runtime and its licence in every package
- [ ] 2.4 An English novel read for an hour on the Pi 5 and the M1

## Not part of this change

The Russian voice, a choice of voices, new settings, a player or sound output of its own (`read-aloud` has them).
