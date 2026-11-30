#!/usr/bin/env bash
# Usage: scripts/crypto-parity/run.sh <gryt superproject checkout> <work dir>
set -euo pipefail
gryt=$1
work=$2
here=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$work/crypto"
git -C "$gryt/packages/crypto" fetch -q origin
git -C "$gryt/packages/crypto" archive origin/main package.json tsconfig.json src scripts | tar -x -C "$work/crypto"
(cd "$work/crypto" && bun install --ignore-scripts >/dev/null 2>&1 && node -e "fs.rmSync('dist',{recursive:true,force:true})" && ./node_modules/.bin/tsc -p tsconfig.json && node scripts/add-esm-extensions.ts)
cargo build -q -p gryt-core --example crypto_parity --manifest-path "$here/Cargo.toml"
cp "${CARGO_TARGET_DIR:-$here/target}/debug/examples/crypto_parity" "$work/"
node "$here/scripts/crypto-parity/parity.mjs" "$work/crypto" "$work/crypto_parity"
