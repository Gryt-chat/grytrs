#!/usr/bin/env bash
# Usage: scripts/tsmls-interop/run.sh <node_modules holding @gryt/crypto> <work dir>
# ts-mls makes a DM group, Rust joins it from the old app's GroupInfo and adds a device, ts-mls reads the result.
set -euo pipefail
modules=$1
work=$2
here=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$work"
cargo build -q -p gryt-core --example tsmls_interop --manifest-path "$here/Cargo.toml"
node "$here/scripts/tsmls-interop/interop.mjs" make "$modules" "$work/made.json"
"${CARGO_TARGET_DIR:-$here/target}/debug/examples/tsmls_interop" "$work/made.json" "$work/rust.json"
node "$here/scripts/tsmls-interop/interop.mjs" check "$modules" "$work/made.json" "$work/rust.json"
