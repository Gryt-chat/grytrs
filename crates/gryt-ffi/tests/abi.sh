#!/bin/sh
# Builds the static library and links tests/abi.c, and with a server tests/dm.c, against it. Usage: abi.sh [server host:port [relay port]]
# With a relay port, the server must have GRYT_PUSH_RELAY_URL=http://127.0.0.1:<relay port>; dm.c answers there.
# With GRYT_STOP_SERVER and GRYT_START_SERVER (shell commands), dm.c also sends a DM while the server is down.
# GRYT_SECOND_SERVER=<host:port> also connects one session to each server on a single store.
set -eu
here="$(cd "$(dirname "$0")/.." && pwd)"
cargo build -q -p gryt-ffi
lib="${CARGO_TARGET_DIR:-$here/../../target}/debug/libgryt_ffi.a"
out="$(mktemp -d)"
cc -Wall -Werror -I"$here/include" "$here/tests/abi.c" "$lib" -o "$out/abi"
"$out/abi" ${1+"$1"}
if [ $# -gt 0 ]; then
  cc -Wall -Werror -I"$here/include" "$here/tests/dm.c" "$lib" -o "$out/dm"
  "$out/dm" "$@"
fi
rm -rf "$out"
