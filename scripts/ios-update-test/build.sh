#!/usr/bin/env bash
# Builds the native app for the simulator into $OUT/GrytNew.app.
set -euo pipefail
cd "$(dirname "$0")/../.."
OUT=${1:?where to put GrytNew.app}
TARGET=${UPDATE_TARGET:-/tmp/update-target} DD=${UPDATE_DD:-/tmp/update-dd}
export CARGO_TARGET_DIR=$TARGET CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 IPHONEOS_DEPLOYMENT_TARGET=17.0
main=$$
(while sleep 10; do
  [ "$(df -g "$HOME" | awk 'END { print $4 }')" -lt 6 ] && { echo "under 6 GB free, stopping" >&2; pkill -P $main; }
done) &
guard=$!
trap 'kill $guard 2>/dev/null' EXIT
headers=apple/build/headers
mkdir -p $headers "$OUT"
cp crates/gryt-ffi/include/gryt.h $headers/
printf 'module GrytFFI {\n    header "gryt.h"\n    export *\n}\n' > $headers/module.modulemap
cargo build -q -p gryt-ffi --target aarch64-apple-ios-sim
rm -rf apple/build/GrytFFI.xcframework
xcodebuild -create-xcframework -library "$TARGET/aarch64-apple-ios-sim/debug/libgryt_ffi.a" -headers $headers -output apple/build/GrytFFI.xcframework > /dev/null
xcodebuild -project apple/App/Gryt.xcodeproj -scheme GrytApp -configuration Debug -destination 'generic/platform=iOS Simulator' \
  -derivedDataPath "$DD" ARCHS=arm64 CODE_SIGN_IDENTITY=- build > "$DD.log" 2>&1 || { grep -E 'error:' "$DD.log" | sort -u | head -20; exit 1; }
rm -rf "$OUT/GrytNew.app"
cp -R "$DD/Build/Products/Debug-iphonesimulator/GrytApp.app" "$OUT/GrytNew.app"
echo "built $OUT/GrytNew.app"
