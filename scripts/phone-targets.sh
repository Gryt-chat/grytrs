#!/bin/sh
# Builds gryt-core, gryt-session and the C ABI for the phones and runs their tests there (MOBILE.md, "Building for phones").
# Usage: ANDROID_NDK_HOME=<ndk> [ABI_PORT=<gryt-server port>] scripts/phone-targets.sh [ios-sim-udid] [adb-serial]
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
lib() { echo "${CARGO_TARGET_DIR:-target}/$1/debug/libgryt_ffi.a"; }
abi="$(mktemp -d)"
if [ -n "${1:-}" ]; then
  xcrun -sdk iphonesimulator clang -target arm64-apple-ios17.0-simulator -Wall -Werror -Icrates/gryt-ffi/include crates/gryt-ffi/tests/abi.c "$(lib aarch64-apple-ios-sim)" -o "$abi/abi-ios"
  xcrun simctl spawn "$1" "$abi/abi-ios" ${ABI_PORT:+127.0.0.1:$ABI_PORT} || { echo "FAILED on the iOS simulator: abi.c"; failed=1; }
  for b in $(tests aarch64-apple-ios-sim); do
    xcrun simctl spawn "$1" "$b" -q >/dev/null 2>&1 || { echo "FAILED on the iOS simulator: $b"; failed=1; }
  done
fi
if [ -n "${2:-}" ]; then
  adb -s "$2" shell mkdir -p /data/local/tmp/gryt-tests
  "$tc/aarch64-linux-android26-clang" -Wall -Werror -Icrates/gryt-ffi/include crates/gryt-ffi/tests/abi.c "$(lib aarch64-linux-android)" -lm -o "$abi/abi-android"
  # The emulator reaches the host's loopback at 10.0.2.2.
  adb -s "$2" push "$abi/abi-android" /data/local/tmp/gryt-tests/abi >/dev/null 2>&1
  adb -s "$2" shell "/data/local/tmp/gryt-tests/abi ${ABI_PORT:+10.0.2.2:$ABI_PORT}; s=\$?; rm /data/local/tmp/gryt-tests/abi; exit \$s" </dev/null || { echo "FAILED on Android: abi.c"; failed=1; }
  for b in $(tests aarch64-linux-android); do
    n=$(basename "$b")
    adb -s "$2" push "$b" "/data/local/tmp/gryt-tests/$n" >/dev/null 2>&1
    adb -s "$2" shell "cd /data/local/tmp/gryt-tests && ./$n -q >/dev/null 2>&1; s=\$?; rm $n; exit \$s" </dev/null || { echo "FAILED on Android: $b"; failed=1; }
  done
fi
rm -rf "$abi"
exit $failed
