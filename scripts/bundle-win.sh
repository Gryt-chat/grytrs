#!/bin/sh
# Builds GrytRS for Windows: the updater's .tar.xz, the portable zip, their signed manifest, and GrytRS-<version>-win-x64-setup.exe.
# Usage: scripts/bundle-win.sh <gryt-voice.exe> <key file> [out dir]. Needs python, for its xz.
set -eu
voice=${1:?gryt-voice.exe}
key=${2:?key file}
out=${3:-dist}
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/gryt-desktop/Cargo.toml | head -n 1)
target=${CARGO_TARGET_DIR:-target}/app
cargo build --profile app --locked -p gryt-desktop -p gryt-launcher --bin gryt-desktop --bin GrytRS

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cp "$target/gryt-desktop.exe" "$stage/gryt-desktop.exe"
# An installed app swaps this launcher in once its version has stayed up; updates have no other way to replace GrytRS.exe.
cp "$target/GrytRS.exe" "$stage/GrytRS.exe"
cp "$voice" "$stage/gryt-voice.exe"
mkdir -p "$out"
zip=GrytRS-$version-win-x64-portable.zip
rm -f "$out/$zip"
# Git Bash's tar can't write a zip; Windows' own bsdtar picks the format from the name.
(cd "$stage" && "$SYSTEMROOT/System32/tar.exe" -a -c -f "$zip" gryt-desktop.exe gryt-voice.exe GrytRS.exe)
mv "$stage/$zip" "$out/$zip"
xz=GrytRS-$version-win-x64.tar.xz
(cd "$stage" && "$SYSTEMROOT/System32/tar.exe" -c -f app.tar gryt-desktop.exe gryt-voice.exe GrytRS.exe)
# What crates/gryt-xz reads: CRC32 checks and the x86 filter.
python -c 'import lzma, sys
filters = [{"id": lzma.FILTER_X86}, {"id": lzma.FILTER_LZMA2, "preset": 9 | lzma.PRESET_EXTREME, "dict_size": 1 << 26}]
open(sys.argv[2], "wb").write(lzma.compress(open(sys.argv[1], "rb").read(), check=lzma.CHECK_CRC32, filters=filters))' "$stage/app.tar" "$out/$xz"
"$target/GrytRS.exe" --make-setup "$out/$xz" "$version" "$out/GrytRS-$version-win-x64-setup.exe"
cargo run -q --release --locked -p gryt-core --example update_release -- manifest "$out/$zip" "$version" win "$key" "$out" "$out/$xz" "$out/GrytRS-$version-win-x64-setup.exe"
echo "$out: $zip, $xz, GrytRS-$version-win-x64-setup.exe, latest-win-rs.yml and its .sig"
