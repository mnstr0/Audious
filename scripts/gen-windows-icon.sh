#!/usr/bin/env bash
# Turn assets/audious.svg into assets/windows/audious.res, the icon that crates/audious-gui/build.rs
# puts inside audious-gui.exe. Run it again after changing the SVG, and commit the result (the
# Windows build uses it as is, so it needs no icon tools).
#
# A .res file is what Microsoft's resource compiler would make of an icon: a list of numbered
# "resources" that the linker copies into the program. The format is simple enough to write
# ourselves: see crates/audious-gui/examples/pack-windows-icon.rs.
#
# Needs rsvg-convert (Arch: librsvg), magick (Arch: imagemagick) and Rust.
set -euo pipefail
cd "$(dirname "$0")/.."

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
SIZES=(16 20 24 32 40 48 64 256)
for size in "${SIZES[@]}"; do
	rsvg-convert --width "$size" --height "$size" --output "$WORK/$size.png" assets/audious.svg
done
(cd "$WORK" && magick "${SIZES[@]/%/.png}" audious.ico)

cargo run -q -p audious-gui --example pack-windows-icon -- "$WORK/audious.ico" assets/windows/audious.res
