#!/bin/sh
# Builds gryt-ffi for iOS, the iOS simulator and macOS (arm64) and packs build/GrytFFI.xcframework for Package.swift.
# Voice needs GRYT_VOICE_SRC; GRYT_FFI_FEATURES=tone swaps the mic and speaker for test tones; GRYT_FFI_RELEASE=1 builds optimised.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
cd "$here/.."
target="${CARGO_TARGET_DIR:-$PWD/target}"
headers="$here/build/headers"
rm -rf "$here/build"
mkdir -p "$headers"
cp crates/gryt-ffi/include/gryt.h "$headers/"
printf 'module GrytFFI {\n    header "gryt.h"\n    export *\n}\n' > "$headers/module.modulemap"
export IPHONEOS_DEPLOYMENT_TARGET=16.0 MACOSX_DEPLOYMENT_TARGET=14.0
profile=debug; [ -z "${GRYT_FFI_RELEASE:-}" ] || profile=release
set --
for t in aarch64-apple-ios aarch64-apple-ios-sim aarch64-apple-darwin; do
  cargo build -q -p gryt-ffi --target "$t" ${GRYT_FFI_RELEASE:+--release} ${GRYT_FFI_FEATURES:+--features "$GRYT_FFI_FEATURES"}
  set -- "$@" -library "$target/$t/$profile/libgryt_ffi.a" -headers "$headers"
done
xcodebuild -create-xcframework "$@" -output "$here/build/GrytFFI.xcframework" >/dev/null
echo "built $here/build/GrytFFI.xcframework"
