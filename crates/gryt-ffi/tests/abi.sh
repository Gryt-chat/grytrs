#!/bin/sh
# Builds the static library and links tests/abi.c, and with a server tests/dm.c, against it. Usage: abi.sh [server host:port]
set -eu
here="$(cd "$(dirname "$0")/.." && pwd)"
cargo build -q -p gryt-ffi
lib="${CARGO_TARGET_DIR:-$here/../../target}/debug/libgryt_ffi.a"
out="$(mktemp -d)"
cc -Wall -Werror -I"$here/include" "$here/tests/abi.c" "$lib" -o "$out/abi"
"$out/abi" "$@"
if [ $# -gt 0 ]; then
  cc -Wall -Werror -I"$here/include" "$here/tests/dm.c" "$lib" -o "$out/dm"
  "$out/dm" "$@"
fi
rm -rf "$out"
