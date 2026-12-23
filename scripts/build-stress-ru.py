#!/usr/bin/env python3
"""Build a compact gzipped `stress_ru.bin` Russian stress dictionary for Forzac TTS.

Default source: `ruaccent/accentuator` `dictionary/accents.json.gz` (MIT license, ~3.19M word forms).
Also accepts a local `Koziev/NLP_Datasets` `all_accents.zip` (CC0-1.0) via `--input`.

Output format matches `forzac_core::tts::stress_ru::StressDict::load`: gzipped UTF-8 text with one lowercased
Russian word per line and `+` immediately before the stressed vowel (e.g. `к+ошка`, `приш+ёл`).

Usage:
    python3 scripts/build-stress-ru.py --out ~/.local/share/forzac/voices/ru/stress_ru.bin
    python3 scripts/build-stress-ru.py --input ~/.cache/forzac-dev/accents.json.gz --out stress_ru.bin
"""

from __future__ import annotations

import argparse
import gzip
import json
import pathlib
import re
import urllib.request
import zipfile

RUACCENT_URL = "https://huggingface.co/ruaccent/accentuator/resolve/main/dictionary/accents.json.gz"
CYR_WORD_RE = re.compile(r"^[а-яё]+$")
VOWELS = set("аеёиоуыэюя")


def _normalize_entry(stressed: str, marker: str, seen: set[str], lines: list[str]) -> bool:
    stressed = stressed.strip().lower()
    if stressed.count(marker) != 1:
        return False
    idx = stressed.index(marker)
    if idx + 1 >= len(stressed) or stressed[idx + 1] not in VOWELS:
        return False
    plain = stressed[:idx] + stressed[idx + 1 :]
    if not CYR_WORD_RE.match(plain):
        return False
    # Skip single-vowel words without `ё` — Rust handles them deterministically.
    vowel_count = sum(1 for ch in plain if ch in VOWELS)
    if vowel_count < 2 and "ё" not in plain:
        return False
    if plain in seen:
        return False
    seen.add(plain)
    lines.append(f"{plain[:idx]}+{plain[idx:]}")
    return True


def build_from_ruaccent(gz_path: pathlib.Path, out_path: pathlib.Path) -> tuple[int, int]:
    seen: set[str] = set()
    lines: list[str] = []
    with gzip.open(gz_path, "rt", encoding="utf-8") as f:
        data = json.load(f)
    total = len(data)
    for _, stressed in data.items():
        if isinstance(stressed, str):
            _normalize_entry(stressed, "+", seen, lines)
    lines.sort()
    out_path.parent.mkdir(parents=True, exist_ok=True)
    header = "# Forzac Russian stress dictionary (MIT, built from ruaccent/accentuator dictionary/accents.json.gz)\n"
    with gzip.open(out_path, "wt", encoding="utf-8", compresslevel=9) as out:
        out.write(header)
        for line in lines:
            out.write(line)
            out.write("\n")
    return total, len(lines)


def build_from_koziev_zip(zip_path: pathlib.Path, out_path: pathlib.Path) -> tuple[int, int]:
    total = 0
    seen: set[str] = set()
    lines: list[str] = []
    with zipfile.ZipFile(zip_path, "r") as zf:
        member = zf.namelist()[0]
        with zf.open(member, "r") as f:
            for raw_line in f:
                total += 1
                parts = raw_line.decode("utf-8", errors="ignore").rstrip("\r\n").split("\t")
                if len(parts) < 2:
                    continue
                _normalize_entry(parts[1], "^", seen, lines)
    lines.sort()
    out_path.parent.mkdir(parents=True, exist_ok=True)
    header = "# Forzac Russian stress dictionary (CC0-1.0, built from Koziev/NLP_Datasets Stress/all_accents.zip)\n"
    with gzip.open(out_path, "wt", encoding="utf-8", compresslevel=9) as out:
        out.write(header)
        for line in lines:
            out.write(line)
            out.write("\n")
    return total, len(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description="Build compact gzipped stress_ru.bin from MIT ruaccent/accentuator.")
    parser.add_argument("--input", type=pathlib.Path, help="Local accents.json.gz or all_accents.zip (downloaded if omitted)")
    parser.add_argument("--out", type=pathlib.Path, required=True, help="Output path for stress_ru.bin")
    args = parser.parse_args()

    src = args.input
    if src is None:
        cache_dir = pathlib.Path.home() / ".cache" / "forzac-dev"
        cache_dir.mkdir(parents=True, exist_ok=True)
        src = cache_dir / "accents.json.gz"
        if not src.is_file():
            print(f"Downloading {RUACCENT_URL} ...")
            urllib.request.urlretrieve(RUACCENT_URL, src)

    if src.suffix == ".zip":
        total, kept = build_from_koziev_zip(src, args.out)
    else:
        total, kept = build_from_ruaccent(src, args.out)
    size_mb = args.out.stat().st_size / (1024 * 1024)
    print(f"Built {args.out}: {kept:,} entries (from {total:,} raw entries), {size_mb:.2f} MB gzipped.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
