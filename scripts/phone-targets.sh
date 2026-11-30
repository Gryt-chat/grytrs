#!/bin/sh
# Builds gryt-core, gryt-session and the C ABI for the phones and runs their tests there (MOBILE.md, "Building for phones").
# Usage: ANDROID_NDK_HOME=<ndk> scripts/phone-targets.sh [ios-sim-udid] [adb-serial]
set -eu
cd "$(dirname "$0")/.."
crates="-p gryt-core -p gryt-session"
tc="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/darwin-x86_64/bin"
# ring builds C with cc, which looks for an unversioned clang the NDK doesn't ship.
export CC_aarch64_linux_android="$tc/aarch64-linux-android26-clang" AR_aarch64_linux_android="$tc/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$tc/aarch64-linux-android26-clang"
tests() {
  cargo test -q $crates --target "$1" --no-run --message-format=json 2>/dev/null |
    sed -n 's/.*"profile":{[^}]*"test":true[^}]*}.*"executable":"\([^"]*\)".*/\1/p'
}
for t in aarch64-apple-ios aarch64-apple-ios-sim aarch64-linux-android; do
  cargo build -q $crates -p gryt-ffi --target "$t"
  echo "built $t"
done
failed=0
if [ -n "${1:-}" ]; then
  for b in $(tests aarch64-apple-ios-sim); do
    xcrun simctl spawn "$1" "$b" -q >/dev/null 2>&1 || { echo "FAILED on the iOS simulator: $b"; failed=1; }
  done
fi
if [ -n "${2:-}" ]; then
  adb -s "$2" shell mkdir -p /data/local/tmp/gryt-tests
  for b in $(tests aarch64-linux-android); do
    n=$(basename "$b")
    adb -s "$2" push "$b" "/data/local/tmp/gryt-tests/$n" >/dev/null 2>&1
    adb -s "$2" shell "cd /data/local/tmp/gryt-tests && ./$n -q >/dev/null 2>&1; s=\$?; rm $n; exit \$s" </dev/null || { echo "FAILED on Android: $b"; failed=1; }
  done
fi
exit $failed
