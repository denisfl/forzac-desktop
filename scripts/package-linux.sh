#!/bin/bash
# Lays out a release build as an archive that runs where it is unpacked:
#   bin/forzac, lib/forzac/libpdfium.so, share/forzac/fonts, share/applications, share/mime/packages, share/icons/hicolor, share/licenses/forzac
#   scripts/package-linux.sh forzac-0.2.0-linux-x86_64   (after cargo build --release -p forzac-gtk --features silero)
set -euo pipefail
name=${1:?usage: scripts/package-linux.sh <archive-name>}
root=$(cd "$(dirname "$0")/.." && pwd)
target=${CARGO_TARGET_DIR:-$root/target}
stage=$(mktemp -d)/$name
install -Dm755 -s "$target/release/forzac" "$stage/bin/forzac"
pdfium=$("$root/scripts/pdfium.sh")
install -Dm644 "$pdfium/lib/libpdfium.so" "$stage/lib/forzac/libpdfium.so"
mkdir -p "$stage/share/licenses/forzac" && cp -r "$pdfium/licenses" "$stage/share/licenses/forzac/pdfium"
mkdir -p "$stage/share/forzac" && cp -r "$root/assets/fonts" "$stage/share/forzac/"
install -Dm644 "$root/data/app.truenrth.forzac.desktop" -t "$stage/share/applications/"
install -Dm644 "$root/data/forzac-mime.xml" "$stage/share/mime/packages/forzac.xml"
mkdir -p "$stage/share/icons" && cp -r "$root/data/icons/hicolor" "$stage/share/icons/"
install -Dm644 "$root/LICENSE" "$root/assets/hyph/hyph-ru.lic.txt" "$root/assets/hyph/hyph-en-us.lic.txt" -t "$stage/share/licenses/forzac/"
for f in pt-serif pt-sans literata source-serif pt-mono golos-text stix-two-math; do
    install -Dm644 "$root/assets/fonts/$f/OFL.txt" "$stage/share/licenses/forzac/$f-OFL.txt"
done
install -Dm644 "$root/assets/pytorch/LICENSES.txt" "$stage/share/licenses/forzac/pytorch-LICENSES.txt"
tar -C "$(dirname "$stage")" -czf "$PWD/$name.tar.gz" "$name"
echo "$PWD/$name.tar.gz"
