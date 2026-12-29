#!/bin/sh
# Puts the current theme index and its previews in gryt-core. Usage: scripts/update-themes.sh <checkout of Gryt-chat/themes, built>
set -eu
to="$(cd "$(dirname "$0")/.." && pwd)/crates/gryt-core/data/chat-themes"
rm -rf "$to"
mkdir -p "$to/thumbs"
cp "$1/dist/index/index.json" "$1/dist/index/index.json.sig" "$to/"
cp "$1"/previews/*.webp "$to/thumbs/"
{
  echo "["
  for f in "$to"/thumbs/*.webp; do
    n="$(basename "$f")"
    echo "    (\"$n\", include_bytes!(\"thumbs/$n\")),"
  done
  echo "]"
} > "$to/previews.rs"
