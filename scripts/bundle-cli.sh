#!/bin/sh
# Builds the gryt CLI for one target and puts its archive, signed manifest and .sig in <out dir>.
# Usage: VERSION=1.2.3 scripts/bundle-cli.sh <rust target> <os-arch, as gryt update names it> <key file> <out dir>
set -eu
target=${1:?rust target}
platform=${2:?os-arch}
key=${3:?key file}
out=${4:?out dir}
: "${VERSION:?VERSION}"
GRYT_VERSION=$VERSION cargo build --release --locked -p gryt-cli --target "$target"
bin=${CARGO_TARGET_DIR:-target}/$target/release
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
name=gryt-cli-$VERSION-$platform
case $platform in
  windows-*)
    cp "$bin/gryt.exe" "$stage/gryt.exe"
    # Git Bash's tar can't write a zip; Windows' own bsdtar picks the format from the name.
    (cd "$stage" && "$SYSTEMROOT/System32/tar.exe" -a -c -f "$name.zip" gryt.exe)
    archive=$name.zip ;;
  *)
    cp "$bin/gryt" "$stage/gryt"
    tar -C "$stage" -czf "$stage/$name.tar.gz" gryt
    archive=$name.tar.gz ;;
esac
cargo run -q --release --locked -p gryt-core --example update_release -- manifest "$stage/$archive" "$VERSION" "cli-$platform" "$key" "$stage"
mkdir -p "$out"
mv "$stage/$archive" "$stage"/latest-cli-*-rs.yml "$stage"/latest-cli-*-rs.yml.sig "$out/"
echo "$out: $archive, latest-cli-$platform-rs.yml and its .sig"
