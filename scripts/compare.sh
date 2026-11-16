#!/usr/bin/env bash
# One state, both clients, at the same client size: the port through its debug
# socket, Gryt's Electron client through CDP on 9333. Writes the two captures and
# a diff sheet to shots/cmp/<name>-*.png and prints the share of pixels that differ.
#
#   scripts/compare.sh general
#
# Put both in the state first (gq.mjs on the port, cdp.mjs on Gryt).
set -euo pipefail
cd "$(dirname "$0")/.."
name=${1:?name}
W=${CMP_W:-1600}
H=${CMP_H:-900}
mkdir -p shots/cmp
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/size.ps1 -Process gryt-desktop -X 0 -Y 0 -Width "$W" -Height "$H" -Client >/dev/null
# Off the window, so a hover state the real pointer left behind isn't in the capture.
node scripts/gq.mjs "pointer -100 -100" >/dev/null
node -e "setTimeout(()=>{}, ${CMP_SETTLE_MS:-800})"
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/shot.ps1 "shots/cmp/$name-port.png" -Client >/dev/null
node scripts/cdp.mjs shot "shots/cmp/$name-gryt.png" >/dev/null
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/diff.ps1 "shots/cmp/$name-port.png" "shots/cmp/$name-gryt.png" "shots/cmp/$name-diff.png"
