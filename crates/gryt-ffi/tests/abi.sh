#!/bin/sh
# Builds the static library and links tests/abi.c, and with a server tests/dm.c, against it. Usage: abi.sh [server host:port [relay port]]
# With a relay port, the server must have GRYT_PUSH_RELAY_URL=http://127.0.0.1:<relay port>; dm.c answers there.
# With GRYT_STOP_SERVER and GRYT_START_SERVER (shell commands), dm.c also sends a DM while the server is down.
# GRYT_SECOND_SERVER=<host:port> also connects one session to each server on a single store.
# GRYT_PAIRING_RELAY=<origin> also runs tests/pairing.c against scripts/pairing-harness/relay.ts there.
# With GRYT_VOICE_SRC set, tests/voice.c puts two tone members in the server's voice channel; the server needs an SFU with AUDIO_UDP_PORT.
set -eu
here="$(cd "$(dirname "$0")/.." && pwd)"
cargo build -q -p gryt-ffi
lib="${CARGO_TARGET_DIR:-$here/../../target}/debug/libgryt_ffi.a"
out="$(mktemp -d)"
frameworks=""
[ "$(uname)" = Darwin ] && frameworks="-framework AudioToolbox -framework CoreAudio -framework CoreFoundation -framework Network -framework Security"
cc -Wall -Werror -I"$here/include" "$here/tests/abi.c" "$lib" $frameworks -o "$out/abi"
"$out/abi" ${1+"$1"}
if [ $# -gt 0 ]; then
  cc -Wall -Werror -I"$here/include" "$here/tests/dm.c" "$lib" $frameworks -o "$out/dm"
  "$out/dm" "$@"
fi
if [ $# -gt 0 ] && [ -n "${GRYT_VOICE_SRC:-}" ]; then
  cargo build -q -p gryt-ffi --features tone
  cc -Wall -Werror -I"$here/include" "$here/tests/voice.c" "$lib" $frameworks -lm -o "$out/voice"
  "$out/voice" "$1" 5 tone:440 tone:660
fi
if [ -n "${GRYT_PAIRING_RELAY:-}" ]; then
  cc -Wall -Werror -I"$here/include" "$here/tests/pairing.c" "$lib" $frameworks -o "$out/pairing"
  "$out/pairing" "$GRYT_PAIRING_RELAY"
fi
rm -rf "$out"
