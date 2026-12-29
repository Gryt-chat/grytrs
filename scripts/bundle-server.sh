#!/bin/sh
# Builds what the app downloads to host a server: gryt-server, gryt-sfu and gryt-image-worker, packed, with a signed list.
# Usage: VERSION=1.2.3 scripts/bundle-server.sh <mac-arm64|win-x64|linux-x64> <beta|latest> <key file> <out dir> [identity]
# On macOS an identity signs them, and NOTARY_KEY, NOTARY_KEY_ID and NOTARY_ISSUER have Apple notarize them.
set -eu
platform=${1:?platform}
channel=${2:?beta or latest}
key=${3:?key file}
out=${4:?out dir}
identity=${5:-}
: "${VERSION:?VERSION}"
sign() {
  codesign --force --options runtime --timestamp "$@" || { sleep 5; codesign --force --options runtime --timestamp "$@"; } || { sleep 15; codesign --force --options runtime --timestamp "$@"; }
}
cargo build --release --locked -p gryt-server -p gryt-sfu -p gryt-image-worker --bin gryt-server --bin gryt-sfu --bin gryt-image-worker
bin=${CARGO_TARGET_DIR:-target}/release
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
exe=
case $platform in win-*) exe=.exe ;; esac
mkdir -p "$out/symbols" "$stage/files"
for name in gryt-server gryt-sfu gryt-image-worker; do
  cp "$bin/$name$exe" "$stage/files/"
  if [ -z "$exe" ]; then
    cp "$bin/$name" "$out/symbols/"
    strip "$stage/files/$name"
  fi
done
case $platform in
  mac-*)
    # Homebrew's libdav1d goes in the same folder, since a host has no Homebrew.
    for name in gryt-server gryt-sfu gryt-image-worker; do
      for lib in $(otool -L "$stage/files/$name" | awk '/\/opt\/homebrew\//{print $1}'); do
        file=$(basename "$lib")
        if [ ! -e "$stage/files/$file" ]; then
          cp "$lib" "$stage/files/$file"
          chmod u+w "$stage/files/$file"
          install_name_tool -id "@executable_path/$file" "$stage/files/$file"
        fi
        install_name_tool -change "$lib" "@executable_path/$file" "$stage/files/$name"
      done
    done
    if otool -L "$stage/files"/* | grep -q "/opt/homebrew/"; then
      echo "still linked against Homebrew" >&2
      exit 1
    fi
    if [ -n "$identity" ]; then
      for file in "$stage/files"/*; do sign -s "$identity" "$file"; done
    fi
    if [ -n "${NOTARY_KEY:-}" ]; then
      ditto -c -k "$stage/files" "$stage/notary.zip"
      # The ticket can't be stapled to a bare program. macOS looks it up when it needs it.
      xcrun notarytool submit "$stage/notary.zip" --key "$NOTARY_KEY" --key-id "${NOTARY_KEY_ID:?}" --issuer "${NOTARY_ISSUER:?}" --wait
    fi ;;
esac
cargo run -q --release --locked -p gryt-core --example update_release -- server "$stage/files" "$VERSION" "$platform" "$channel" "$key" "$out"
