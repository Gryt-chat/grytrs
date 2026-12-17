#!/bin/sh
# Builds GrytRS-<version>-linux-<arch>-portable.tar.gz: the release binary with the voice helper, gryt-helper and the hosting binaries next to it.
# Usage: scripts/bundle-linux.sh <gryt-voice> [out dir]. After unpacking, `./gryt-desktop --register-protocol` adds the menu entry and gryt:// links.
# Needs from the system: libxcb, libxkbcommon(-x11), freetype, fontconfig and libdav1d.so.7; PipeWire and libavcodec are loaded when there.
set -eu
voice=${1:?path to a built gryt-voice}
out=${2:-target/bundle}
root=$(cd "$(dirname "$0")/.." && pwd)
target=${CARGO_TARGET_DIR:-$root/target}

cargo build --release -p gryt-desktop -p gryt-helper -p gryt-server -p gryt-sfu -p gryt-image-worker --manifest-path "$root/Cargo.toml"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/crates/gryt-desktop/Cargo.toml" | head -1)
name="GrytRS-$version-linux-$(uname -m)"
rm -rf "${out:?}/$name"
mkdir -p "$out/$name"
for bin in gryt-desktop gryt-helper gryt-server gryt-sfu gryt-image-worker; do
  cp "$target/release/$bin" "$out/$name/"
done
cp "$voice" "$out/$name/gryt-voice"
tar -C "$out" -czf "$out/$name-portable.tar.gz" "$name"
echo "$out/$name-portable.tar.gz"
