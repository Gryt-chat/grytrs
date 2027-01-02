#!/bin/sh
# Builds gryt-ffi for Android and links the JNI shim into core/src/main/jniLibs. Usage: ANDROID_NDK_HOME=<ndk> build-native.sh
# Voice needs GRYT_VOICE_SRC; GRYT_FFI_FEATURES=tone swaps the mic and speaker for test tones.
set -eu
cd "$(dirname "$0")/.."
out=android/core/src/main/jniLibs
tc="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/$(uname -s | tr A-Z a-z)-x86_64/bin"
# ring builds C with cc, which looks for an unversioned clang the NDK doesn't ship.
export CC_aarch64_linux_android="$tc/aarch64-linux-android26-clang" AR_aarch64_linux_android="$tc/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$tc/aarch64-linux-android26-clang"
export CC_x86_64_linux_android="$tc/x86_64-linux-android26-clang" AR_x86_64_linux_android="$tc/llvm-ar"
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$tc/x86_64-linux-android26-clang"
export CC_armv7_linux_androideabi="$tc/armv7a-linux-androideabi26-clang" AR_armv7_linux_androideabi="$tc/llvm-ar"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$tc/armv7a-linux-androideabi26-clang"
profile="${GRYT_FFI_PROFILE:-dev}"
dir=$([ "$profile" = dev ] && echo debug || echo "$profile")
# GRYT_ANDROID_TARGETS=x86_64-linux-android:x86_64:x86_64-linux-android builds one ABI, for an emulator.
for t in ${GRYT_ANDROID_TARGETS:-aarch64-linux-android:arm64-v8a:aarch64-linux-android x86_64-linux-android:x86_64:x86_64-linux-android \
  armv7-linux-androideabi:armeabi-v7a:armv7a-linux-androideabi}; do
  triple="${t%%:*}" rest="${t#*:}"
  abi="${rest%%:*}" clang="${rest#*:}"
  cargo build -q -p gryt-ffi --profile "$profile" --target "$triple" ${GRYT_FFI_FEATURES:+--features "$GRYT_FFI_FEATURES"}
  mkdir -p "$out/$abi"
  "$tc/$clang"26-clang -shared -fPIC -Wall -Werror -Icrates/gryt-ffi/include android/core/src/main/c/gryt_jni.c \
    "${CARGO_TARGET_DIR:-target}/$triple/$dir/libgryt_ffi.a" -lm -ldl -llog \
    -Wl,--gc-sections -Wl,--exclude-libs,ALL -Wl,-z,max-page-size=16384 -s -o "$out/$abi/libgryt.so"
done
