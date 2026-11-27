#!/bin/sh
# Builds testplug and the presence example to wasm and copies both into <out>.
# Usage: build.sh <out>. Set RUST_TOOLCHAIN if wasm32-unknown-unknown is only on a non-default one.
set -eu
OUT=$1 HERE=$(cd "$(dirname "$0")" && pwd)
TC=${RUST_TOOLCHAIN:+"+$RUST_TOOLCHAIN"}
mkdir -p "$OUT"
(cd "$HERE/testplug" && cargo $TC build -q --release --target wasm32-unknown-unknown)
(cd "$HERE/../.." && cargo $TC build -q -p gryt-plugin --example presence --release --target wasm32-unknown-unknown)
T=${CARGO_TARGET_DIR:-}
cp "${T:-$HERE/testplug/target}/wasm32-unknown-unknown/release/testplug.wasm" "$OUT/"
cp "${T:-$HERE/../../target}/wasm32-unknown-unknown/release/examples/presence.wasm" "$OUT/"
