#!/bin/sh
# Upgrades one copy of OUT/old/TAG with the TS server at REF and one with the Rust binary, then diffs dumps of both.
# Usage: upgrade.sh <TS server git checkout> <node_modules with ts-node> <gryt-server binary> <scratch dir> <tag> [ref, default origin/main] [port]
set -u
SERVER=$1 MODULES=$2 BIN=$3 OUT=$4 TAG=$(echo "$5" | tr / _) REF=${6:-origin/main} PORT=${7:-5480}
HERE=$(cd "$(dirname "$0")" && pwd)
SRC="$OUT/src-$(echo "$REF" | tr / _)" UP="$OUT/up/$TAG"
if [ ! -d "$SRC" ]; then mkdir -p "$SRC"; git -C "$SERVER" archive "$REF" src tsconfig.json package.json | tar -x -C "$SRC"; fi
for side in ts rs; do rm -rf "$UP/$side"; mkdir -p "$UP/$side"; cp "$OUT/old/$TAG/gryt.db" "$UP/$side/"; done
ms() { node -p 'Date.now()'; }
A=$(ms)
(cd "$SRC" && DATA_DIR="$UP/ts" NODE_PATH="$MODULES" node -r ts-node/register/transpile-only \
  -e 'require("./src/db/sqlite/connection").initSqlite().then(() => process.exit(0), (e) => { console.error(e); process.exit(1); })') \
  > "$UP/ts.log" 2>&1 || { echo "$TAG: TS upgrade failed"; cat "$UP/ts.log"; }
# An address that can't resolve, so the server exits right after opening the database.
DATA_DIR="$UP/rs" HOST=256.256.256.256 PORT=$PORT "$BIN" > "$UP/rs.log" 2>&1
grep "SQLite initialization failed" "$UP/rs.log" && echo "$TAG: Rust upgrade failed"
B=$(ms)
for side in ts rs; do node "$HERE/dump.cjs" "$UP/$side/gryt.db" "$A" "$B" > "$UP/$side.dump"; done
diff "$UP/ts.dump" "$UP/rs.dump" > "$UP/diff.txt"
echo "$TAG: $(wc -l < "$UP/ts.dump" | tr -d ' ') lines, $(grep -c '^[<>]' "$UP/diff.txt") diffs"
