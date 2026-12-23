#!/usr/bin/env python3
"""Generate 24 kHz WAV audition samples for all 29 Russian voices in Silero v5_cis_base ONNX.

Uses the exported `model.onnx`, `manifest.json`, and `stress_ru.bin` from `~/.local/share/forzac/voices/ru/` with
the exact same tokenization rules as `forzac_core::tts::silero::SileroTokenizer::encode`.

Outputs:
  - One WAV per `ru_*` speaker at `speed=1.0`
  - Speed comparison WAVs (`1.0`, `1.10`, `1.15`) for selected speakers
  - Summary table with duration and speech rate (chars/sec, syllables/sec)
"""

from __future__ import annotations

import argparse
import gzip
import json
import pathlib
import re
import time
import wave

import numpy as np
import onnxruntime as ort

VOWELS = set("аеёиоуыэюя")
WORD_RE = re.compile(r"[а-яёА-ЯЁ]+")
UNSTRESSED_PARTICLES = {
    "а", "и", "о", "у", "в", "к", "с", "во", "со", "ко", "об", "от", "до", "из", "за", "на", "по",
    "не", "ни", "но", "же", "ли", "бы", "да", "ну", "то", "для", "без", "под", "над", "при", "про",
    "что", "как", "так", "где", "кто", "чем", "вот", "тут", "там", "уж", "ведь", "лишь", "хоть",
}
UZE_COMPARATIVE_PREV = {
    "гораздо", "намного", "чуть", "немного", "значительно", "ещё", "еще",
    "стал", "стала", "стало", "стали", "быть", "будет", "вдвое", "втрое",
}

# Representative Russian literary paragraph: commas, dashes, parentheses, year, dialogue, homographs.
SAMPLE_TEXT = (
    "Поздней осенью, в тысяча девятьсот четырнадцатом году, Андрей вышел на старое крыльцо. "
    "Ветер гнал по двору сухие листья (пахло дымом и мокрой землёй), а вдали уже темнел лес. "
    "Он постоял немного, прислушался — и тихо сказал: «Пора возвращаться домой»."
)


def load_stress_dict(path: pathlib.Path) -> dict[str, int]:
    entries: dict[str, int] = {}
    if not path.is_file():
        return entries
    opener = gzip.open if path.read_bytes()[:2] == b"\x1f\x8b" else open
    with opener(path, "rt", encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line or line.startswith("#") or "+" not in line:
                continue
            idx = line.index("+")
            plain = line[:idx] + line[idx + 1 :]
            if "ё" in plain:
                entries.setdefault(plain.replace("ё", "е"), idx | 0x80)
            entries.setdefault(plain, idx)
    return entries


def apply_stress(text: str, stress_dict: dict[str, int]) -> str:
    last_word = [""]

    def replace(match: re.Match[str]) -> str:
        word = match.group(0)
        lower = word.lower()
        prev = last_word[0]
        last_word[0] = lower
        vowel_indices = [i for i, ch in enumerate(lower) if ch in VOWELS]
        if len(vowel_indices) == 0:
            return word
        if lower == "уже":
            return "+уже" if prev in UZE_COMPARATIVE_PREV else "уж+е"
        if "ё" in lower:
            idx = lower.index("ё")
            return word[:idx] + "+" + word[idx:]
        if len(vowel_indices) == 1:
            if lower in UNSTRESSED_PARTICLES:
                return word
            idx = vowel_indices[0]
            return word[:idx] + "+" + word[idx:]
        if lower in stress_dict:
            code = stress_dict[lower]
            idx = code & 0x7F
            restore_yo = bool(code & 0x80)
            if idx < len(word):
                ch = "ё" if (restore_yo and lower[idx] == "е") else word[idx]
                return word[:idx] + "+" + ch + word[idx + 1 :]
        # Fallback: penultimate vowel for unknown multi-syllable words.
        idx = vowel_indices[-2]
        return word[:idx] + "+" + word[idx:]

    return WORD_RE.sub(replace, text)


def encode(stressed: str, manifest: dict) -> np.ndarray:
    vocab: dict[str, int] = manifest["symbols"]
    sos_id = int(manifest["sos_id"])
    eos_id = int(manifest["eos_id"])
    space_id = int(vocab.get(" ", 0))
    comma_id = vocab.get(",")
    dash_id = vocab.get("—")
    ids = [sos_id]
    n = len(stressed)
    for i, ch in enumerate(stressed):
        lc = ch.lower()
        if lc in ("(", ")"):
            if comma_id is not None:
                nxt = next((c for c in stressed[i + 1 :] if not c.isspace()), None)
                next_is_punct = nxt in (".", ",", ";", ":", "!", "?", "—", "–", ")")
                if ids[-1] != comma_id and len(ids) > 1 and not next_is_punct:
                    ids.append(int(comma_id))
        elif lc == "–":
            if dash_id is not None:
                ids.append(int(dash_id))
        elif lc in vocab:
            ids.append(int(vocab[lc]))
        elif lc.isspace():
            ids.append(space_id)
    pad_id = int(vocab.get(".", space_id))
    while len(ids) < 3:
        ids.append(pad_id)
    ids.append(eos_id)
    return np.asarray([ids], dtype=np.int64)


def write_wav(path: pathlib.Path, samples: np.ndarray, sample_rate: int) -> None:
    clipped = np.clip(samples, -1.0, 1.0)
    pcm16 = (clipped * 32767.0).astype(np.int16)
    with wave.open(str(path), "wb") as wf:
        wf.setnchannels(1)
        wf.setsampwidth(2)
        wf.setframerate(sample_rate)
        wf.writeframes(pcm16.tobytes())


def main() -> int:
    parser = argparse.ArgumentParser(description="Audition all 29 Russian Silero v5_cis_base voices.")
    parser.add_argument("--pack", type=pathlib.Path, default=pathlib.Path.home() / ".local/share/forzac/voices/ru")
    parser.add_argument("--out", type=pathlib.Path, required=True)
    args = parser.parse_args()

    manifest = json.loads((args.pack / "manifest.json").read_text(encoding="utf-8"))
    sample_rate = int(manifest.get("sample_rate", 24000))
    stress_dict = load_stress_dict(args.pack / "stress_ru.bin")
    stressed = apply_stress(SAMPLE_TEXT, stress_dict)
    input_ids = encode(stressed, manifest)
    syllables = sum(1 for ch in SAMPLE_TEXT.lower() if ch in VOWELS)

    print(f"Loaded stress dict: {len(stress_dict):,} entries")
    print(f"Stressed sample:\n  {stressed}\n")

    sess_opts = ort.SessionOptions()
    sess_opts.intra_op_num_threads = 4
    session = ort.InferenceSession(str(args.pack / "model.onnx"), sess_opts, providers=["CPUExecutionProvider"])

    args.out.mkdir(parents=True, exist_ok=True)
    speakers = sorted(manifest["speakers"].items(), key=lambda kv: kv[0])
    rows = []
    for name, spk_id in speakers:
        t0 = time.perf_counter()
        audio = session.run(
            None,
            {
                "input_ids": input_ids,
                "speaker_id": np.asarray([spk_id], dtype=np.int64),
                "speed": np.asarray([1.0], dtype=np.float32),
            },
        )[0][0]
        dt = time.perf_counter() - t0
        dur = len(audio) / sample_rate
        rtf = dt / max(dur, 1e-6)
        write_wav(args.out / f"{name}.wav", audio, sample_rate)
        rows.append((name, spk_id, dur, syllables / max(dur, 1e-6), rtf))

    print(f"{'Speaker':<16} {'ID':>3} {'Dur(s)':>7} {'Syl/s':>7} {'RTF':>6}")
    print("-" * 44)
    for name, spk_id, dur, syl_s, rtf in sorted(rows, key=lambda r: r[2]):
        print(f"{name:<16} {spk_id:>3} {dur:>7.2f} {syl_s:>7.2f} {rtf:>6.2f}")

    # Generate speed variants for a few representative voices.
    speed_voices = ["ru_dmitriy", "ru_alexandr", "ru_ekaterina", "ru_vika"]
    speed_dir = args.out / "speed_variants"
    speed_dir.mkdir(parents=True, exist_ok=True)
    for name in speed_voices:
        if name not in manifest["speakers"]:
            continue
        spk_id = manifest["speakers"][name]
        for spd in (1.0, 1.10, 1.15):
            audio = session.run(
                None,
                {
                    "input_ids": input_ids,
                    "speaker_id": np.asarray([spk_id], dtype=np.int64),
                    "speed": np.asarray([spd], dtype=np.float32),
                },
            )[0][0]
            write_wav(speed_dir / f"{name}_spd{int(round(spd * 100))}.wav", audio, sample_rate)

    print(f"\nSaved {len(rows)} speaker WAVs + speed variants to {args.out}")

    # Quick fixed comparison for default/runner-up voices: full paragraph + sentence-by-sentence stitched with 250 ms pause.
    fixed_dir = args.out / "fixed"
    fixed_dir.mkdir(parents=True, exist_ok=True)
    sentences = [s.strip() for s in re.split(r"(?<=[.!?])\s+", SAMPLE_TEXT) if s.strip()]
    silence = np.zeros(int(sample_rate * 0.25), dtype=np.float32)
    for name in ("ru_miyau", "ru_zinaida"):
        if name not in manifest["speakers"]:
            continue
        spk_id = manifest["speakers"][name]
        full = session.run(
            None,
            {
                "input_ids": input_ids,
                "speaker_id": np.asarray([spk_id], dtype=np.int64),
                "speed": np.asarray([1.0], dtype=np.float32),
            },
        )[0][0]
        write_wav(fixed_dir / f"{name}_full.wav", full, sample_rate)

        parts = []
        for idx, sent in enumerate(sentences):
            sent_ids = encode(apply_stress(sent, stress_dict), manifest)
            chunk = session.run(
                None,
                {
                    "input_ids": sent_ids,
                    "speaker_id": np.asarray([spk_id], dtype=np.int64),
                    "speed": np.asarray([1.0], dtype=np.float32),
                },
            )[0][0]
            parts.append(chunk)
            if idx + 1 < len(sentences):
                parts.append(silence)
        write_wav(fixed_dir / f"{name}_sentences.wav", np.concatenate(parts), sample_rate)
    print(f"Saved fixed comparison WAVs to {fixed_dir}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
