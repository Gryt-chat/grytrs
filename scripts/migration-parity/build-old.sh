#!/bin/sh
# Makes OUT/old/TAG/gryt.db: that TS server tag's initSqlite on a fresh DATA_DIR, then two rows in every table.
# Usage: build-old.sh <TS server git checkout> <node_modules with ts-node> <scratch dir> <tag>
set -eu
SERVER=$1 MODULES=$2 OUT=$3 TAG=$4
HERE=$(cd "$(dirname "$0")" && pwd)
SRC="$OUT/src-$(echo "$TAG" | tr / _)" DB="$OUT/old/$(echo "$TAG" | tr / _)"
if [ ! -d "$SRC" ]; then mkdir -p "$SRC"; git -C "$SERVER" archive "$TAG" src tsconfig.json package.json | tar -x -C "$SRC"; fi
rm -rf "$DB"; mkdir -p "$DB"
# Old tags use better-sqlite3; the shim runs them on node:sqlite.
(cd "$SRC" && DATA_DIR="$DB" NODE_PATH="$HERE/shim:$MODULES" node -r ts-node/register/transpile-only \
  -e 'require("./src/db/sqlite/connection").initSqlite().then(() => process.exit(0), (e) => { console.error(e); process.exit(1); })')
node "$HERE/seed.cjs" "$DB/gryt.db"
node -e 'new (require("node:sqlite").DatabaseSync)(process.argv[1]).exec("PRAGMA wal_checkpoint(TRUNCATE)")' "$DB/gryt.db"
rm -f "$DB/gryt.db-wal" "$DB/gryt.db-shm"
