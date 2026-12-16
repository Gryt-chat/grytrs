#!/bin/sh
# TS and Rust servers with no image worker, each on a fresh DATA_DIR, the same uploads to both, then the diff.
# Needs TS_SERVER (a server checkout), NODE_MODULES (with jose, socket.io-client, sharp), WORK, RS_BIN, ffmpeg,
# zip and sqlite3. PORT is the first of two ports (default 6120).
set -eu
H=$(cd "$(dirname "$0")" && pwd)
: "${TS_SERVER:?}" "${NODE_MODULES:?}" "${WORK:?}" "${RS_BIN:?}"
P=${PORT:-6120}
rm -rf "$WORK/data-ts" "$WORK/data-rs"
mkdir -p "$WORK/data-ts" "$WORK/data-rs"
NODE=$(command -v node)
base="env -i PATH=$(dirname "$NODE"):/usr/bin:/bin HOME=$HOME NODE_ENV=development JWT_SECRET=parity-secret-that-is-long-enough-for-prod-0123456789 HOST=127.0.0.1 GRYT_IDENTITY_TIERS=local GRYT_DISABLE_RATE_LIMITS=true GRYT_ALLOW_UNJAILED_IMAGES=1 STORAGE_BACKEND=filesystem SERVER_ID=srv-x METRICS_PORT=0"
(cd "$TS_SERVER" && exec $base DATA_DIR="$WORK/data-ts" PORT=$P NODE_PATH="$NODE_MODULES" node -r ts-node/register/transpile-only src/index.ts > "$WORK/ts.log" 2>&1) &
TS=$!
(cd "$WORK" && exec $base DATA_DIR="$WORK/data-rs" PORT=$((P + 1)) "$RS_BIN" > "$WORK/rs.log" 2>&1) &
RS=$!
trap 'kill $TS $RS 2>/dev/null' EXIT
for port in $P $((P + 1)); do
  i=0
  until curl -s "127.0.0.1:$port/health" > /dev/null; do i=$((i + 1)); [ $i -lt 90 ] || exit 1; sleep 1; done
done
NODE_PATH="$NODE_MODULES" node "$H/uploads.cjs" "$H/../../crates/gryt-server/src/svg_corpus.json" "$WORK" "$P"
