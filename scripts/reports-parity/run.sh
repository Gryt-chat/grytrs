#!/bin/sh
# TS and Rust reports services on fresh data dirs, the same requests against both, then a diff.
# Usage: run.sh <reports checkout with node_modules> <gryt-reports binary> <scratch dir> [ts port] [rust port]
set -u
TS_DIR=$1 BIN=$2 OUT=$3 TS_PORT=${4:-5200} RS_PORT=${5:-5201}
HERE=$(cd "$(dirname "$0")" && pwd)
rm -rf "$OUT/ts-data" "$OUT/rs-data" "$OUT/keys.json"
rm -rf "$OUT/ui"
if [ -z "${NO_UI:-}" ]; then
  mkdir -p "$OUT/ui/assets/sub"
  printf '<!doctype html><title>dash</title><script type="module" src="/admin/assets/app-1a2b.js"></script>\n' > "$OUT/ui/index.html"
  for f in app-1a2b.js style.css logo.svg shot.jpg pic.webp f.woff2 f.woff data.json app.js.map favicon.ico x.xyz UP.JS noext .hidden sub/x.js sub/index.html "a%20b.js" empty.js; do printf 'body of %s\n' "$f" > "$OUT/ui/assets/$f"; done
  printf '\211PNG\r\n\032\n\000\377\376' > "$OUT/ui/assets/pic.png"
  dd if=/dev/zero of="$OUT/ui/assets/big.bin" bs=1024 count=300 2>/dev/null
  : > "$OUT/ui/assets/empty.js"
  export REPORTS_UI_DIR="$OUT/ui"
fi
export REPORTS_APP_KEYS="mobile:k1,desktop:k2" REPORTS_CORS_ORIGINS="https://app.example" REPORTS_UNKNOWN_APPS_TOKEN="tok-unknown-1" REPORTS_ADMIN_TOKEN="admin-tok" HOST=127.0.0.1
(cd "$TS_DIR" && DATA_DIR="$OUT/ts-data" PORT=$TS_PORT exec node --experimental-strip-types src/index.ts) > "$OUT/ts.log" 2>&1 &
TS=$!
DATA_DIR="$OUT/rs-data" PORT=$RS_PORT "$BIN" > "$OUT/rs.log" 2>&1 &
RS=$!
sleep 3
node "$HERE/drive.mjs" "$TS_PORT" "$OUT/ts-data" "$OUT/keys.json" > "$OUT/ts.json"
node "$HERE/drive.mjs" "$RS_PORT" "$OUT/rs-data" "$OUT/keys.json" > "$OUT/rs.json"
kill $TS $RS
diff "$OUT/ts.json" "$OUT/rs.json" > "$OUT/diff.txt"
echo "diff lines: $(grep -c '^[<>]' "$OUT/diff.txt")"
