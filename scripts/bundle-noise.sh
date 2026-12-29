#!/bin/sh
# Packs what the app downloads for noise suppression next to the model: the library build-denoise.mts in the voice repo builds, with a signed list.
# Usage: VERSION=1.0.0 scripts/bundle-noise.sh <library> <mac-arm64|win-x64|linux-x64|linux-arm64> <key file> <out dir> [identity]
# On macOS an identity signs it, and NOTARY_KEY, NOTARY_KEY_ID and NOTARY_ISSUER have Apple notarize it.
set -eu
library=${1:?library}
platform=${2:?platform}
key=${3:?key file}
out=${4:?out dir}
identity=${5:-}
: "${VERSION:?VERSION}"
sign() {
  codesign --force --options runtime --timestamp "$@" || { sleep 5; codesign --force --options runtime --timestamp "$@"; } || { sleep 15; codesign --force --options runtime --timestamp "$@"; }
}
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$out/symbols"
file="$stage/$(basename "$library")"
cp "$library" "$file"
case $platform in
  win-*) ;;
  *)
    cp "$library" "$out/symbols/"
    strip -x "$file" ;;
esac
if [ -n "$identity" ]; then sign -s "$identity" "$file"; fi
if [ -n "${NOTARY_KEY:-}" ]; then
  ditto -c -k "$file" "$stage/notary.zip"
  xcrun notarytool submit "$stage/notary.zip" --key "$NOTARY_KEY" --key-id "${NOTARY_KEY_ID:?}" --issuer "${NOTARY_ISSUER:?}" --wait
fi
cargo run -q --release --locked -p gryt-core --example update_release -- noise "$file" "$VERSION" "$platform" "$key" "$out"
