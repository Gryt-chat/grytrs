#!/usr/bin/env bash
# Builds a folder where Gryt's own pairing code runs under bun, from a checkout of the superproject.
# Usage: scripts/pairing-harness/setup.sh <gryt superproject> <out dir>
set -euo pipefail
GRYT="$1"; OUT="$2"
mkdir -p "$OUT/src" "$OUT/core/pairing" "$OUT/core/mls" "$OUT/node_modules/@gryt/crypto"
for f in $(git -C "$GRYT/packages/crypto" ls-tree --name-only origin/main src/); do
  git -C "$GRYT/packages/crypto" show "origin/main:$f" > "$OUT/src/$(basename "$f")"
done
for f in $(git -C "$GRYT/packages/core" ls-tree --name-only origin/main src/pairing/); do
  git -C "$GRYT/packages/core" show "origin/main:$f" > "$OUT/core/pairing/$(basename "$f")"
done
git -C "$GRYT/packages/core" show origin/main:src/mls/interfaces.ts > "$OUT/core/mls/interfaces.ts"
echo '{"name":"@gryt/crypto","main":"index.ts","type":"module"}' > "$OUT/node_modules/@gryt/crypto/package.json"
printf 'export * from "../../../src/%s";\n' pairing pairing-envelope pairing-emoji history-chunks base64 > "$OUT/node_modules/@gryt/crypto/index.ts"
cp "$(dirname "$0")/approve.ts" "$(dirname "$0")/newdevice.ts" "$OUT/"
cd "$OUT" && echo '{"name":"pairing-harness","private":true}' > package.json && bun add @noble/ciphers@2 @noble/curves@2 @noble/hashes@2 fflate@0.8.3 >/dev/null
echo "Then: (cd $OUT && bun run approve.ts code.txt) with links_through_a_relay below, or newdevice.ts with approves_through_a_relay:"
echo "RELAY=http://127.0.0.1:8799 CODE_FILE=$OUT/code.txt cargo test -p gryt-core --lib links_through_a_relay -- --ignored --nocapture"
