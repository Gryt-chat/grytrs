#!/bin/sh
# TS and Rust servers, each with its own data dir and plugin folder, then one driver script diffs them.
# Usage: run.sh <TS server checkout with node_modules> <gryt-server binary> <out> [parity|events|actions|presence|guard|all] [ts port] [rust port]
# Run build.sh <out> first. The TS server runs through ts-node from its own node_modules, or NODE_PATH.
set -u
TS_DIR=$1 BIN=$2 OUT=$3 WHAT=${4:-all} TS_PORT=${5:-5310} RS_PORT=${6:-5311}
HERE=$(cd "$(dirname "$0")" && pwd)
export NODE_PATH=${NODE_PATH:-$TS_DIR/node_modules}
[ "$WHAT" = all ] && WHAT="parity events actions presence guard"
sh "$HERE/dirs.sh" "$OUT" "$TS_DIR"
base="NODE_ENV=production JWT_SECRET=parity-secret-that-is-long-enough-for-prod-0123456789 HOST=127.0.0.1 GRYT_IDENTITY_TIERS=local,account STORAGE_BACKEND=filesystem SERVER_ID=srv-x METRICS_PORT=0"
for script in $WHAT; do
  D=$OUT/run; rm -rf "$D"; mkdir -p "$D/ts" "$D/rs"
  (cd "$TS_DIR" && exec env $base DATA_DIR="$D/ts" GRYT_PLUGINS_DIR="$OUT/ts-plugins" PORT=$TS_PORT node -r ts-node/register/transpile-only src/index.ts) > "$D/ts.log" 2>&1 &
  TS=$!
  env $base DATA_DIR="$D/rs" GRYT_PLUGINS_DIR="$OUT/rs-plugins" PORT=$RS_PORT "$BIN" > "$D/rs.log" 2>&1 &
  RS=$!
  for i in $(seq 1 60); do curl -s "127.0.0.1:$TS_PORT/health" >/dev/null && curl -s "127.0.0.1:$RS_PORT/health" >/dev/null && break; sleep 1; done
  sleep 2
  TS_PORT=$TS_PORT RS_PORT=$RS_PORT node "$HERE/$script.cjs" "$D" > "$OUT/$script.out" 2>&1
  kill $TS $RS 2>/dev/null; wait $TS $RS 2>/dev/null
  echo "$script: $(grep -E '^(same|DIFF|order)' "$OUT/$script.out" | tr '\n' ' ')$(tail -1 "$OUT/$script.out")"
done
