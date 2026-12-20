#!/bin/sh
# Builds GrytRS for Windows: the updater's zip and signed manifest, and GrytRS-<version>-win-x64-setup.exe.
# Usage: scripts/bundle-win.sh <gryt-voice.exe> <key file> [out dir]
set -eu
voice=${1:?gryt-voice.exe}
key=${2:?key file}
out=${3:-dist}
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/gryt-desktop/Cargo.toml | head -n 1)
target=${CARGO_TARGET_DIR:-target}/release
cargo build --release --locked -p gryt-desktop -p gryt-launcher -p gryt-server -p gryt-sfu -p gryt-image-worker --bin gryt-desktop --bin GrytRS --bin gryt-server --bin gryt-sfu --bin gryt-image-worker

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cp "$target/gryt-desktop.exe" "$stage/gryt-desktop.exe"
# An installed app swaps this launcher in once its version has stayed up; updates have no other way to replace GrytRS.exe.
cp "$target/GrytRS.exe" "$stage/GrytRS.exe"
cp "$voice" "$stage/gryt-voice.exe"
# Hosting finds gryt-server, gryt-sfu and gryt-image-worker beside gryt-desktop.
for bin in gryt-server gryt-sfu gryt-image-worker; do
  cp "$target/$bin.exe" "$stage/$bin.exe"
done
mkdir -p "$out"
zip=GrytRS-$version-win-x64-portable.zip
rm -f "$out/$zip"
# Git Bash's tar can't write a zip; Windows' own bsdtar picks the format from the name.
(cd "$stage" && "$SYSTEMROOT/System32/tar.exe" -a -c -f "$zip" gryt-desktop.exe gryt-voice.exe gryt-server.exe gryt-sfu.exe gryt-image-worker.exe GrytRS.exe)
mv "$stage/$zip" "$out/$zip"
"$target/GrytRS.exe" --make-setup "$out/$zip" "$version" "$out/GrytRS-$version-win-x64-setup.exe"
cargo run -q --release --locked -p gryt-core --example update_release -- manifest "$out/$zip" "$version" win "$key" "$out"
echo "$out: $zip, GrytRS-$version-win-x64-setup.exe, latest-win-rs.yml and its .sig"
