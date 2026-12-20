#!/bin/sh
# Both workers on copies of one job queue, then the diff. Needs TS_WORKER (an image-worker checkout),
# NODE_MODULES (with sharp, ts-node, consola), WORK (scratch) and RS_BIN; uses ports 5100-5101.
set -eu
H=$(cd "$(dirname "$0")" && pwd)
NODE=$(command -v node)
: "${TS_WORKER:?}" "${NODE_MODULES:?}" "${WORK:?}" "${RS_BIN:?}"
C="$WORK/corpus"
if [ ! -d "$C" ]; then
  mkdir -p "$C"
  ff() { ffmpeg -hide_banner -loglevel error -y "$@"; }
  pal="split[a][b];[a]palettegen[p];[b][p]paletteuse"
  ff -f lavfi -i mandelbrot=size=3000x2000 -frames:v 1 -q:v 3 "$C/photo.jpg"
  ff -f lavfi -i testsrc2=size=1280x720 -frames:v 1 "$C/test.png"
  ff -f lavfi -i "cellauto=s=600x400:rule=110,format=gray" -frames:v 1 "$C/gray.jpg"
  ff -f lavfi -i testsrc2=size=320x240:rate=10:duration=2 -vf "$pal" "$C/anim.gif"
  ff -f lavfi -i testsrc2=size=96x96:rate=25:duration=16 -vf "$pal" "$C/long400.gif"
  ff -f lavfi -i testsrc2=size=640x640:rate=25:duration=12 -vf "$pal" "$C/big300.gif"
  ff -f lavfi -i testsrc2=size=1000x100 -frames:v 1 "$C/wide.png"
  ff -f lavfi -i testsrc2=size=12x12 -frames:v 1 "$C/tiny.png"
  NODE_PATH="$NODE_MODULES" "$NODE" "$H/mkcorpus.cjs" "$C"
fi
for side in ts rs; do "$NODE" "$H/parity.cjs" setup "$C" "$WORK/data-$side"; done
common="env -i PATH=/usr/bin:/bin HOME=$HOME IMAGE_WORKER_CONCURRENCY=2 IMAGE_WORKER_POLL_MS=500 IMAGE_WORKER_BACKFILL_MS=3600000 IMAGE_WORKER_BACKFILL_BATCH=5"
(cd "$TS_WORKER" && exec $common DATA_DIR="$WORK/data-ts" HEALTH_PORT=5100 NODE_PATH="$NODE_MODULES" "$NODE" -r ts-node/register/transpile-only src/index.ts > "$WORK/ts.log" 2>&1) &
TS=$!
$common GRYT_ALLOW_UNJAILED_IMAGES=1 DATA_DIR="$WORK/data-rs" HEALTH_PORT=5101 "$RS_BIN" > "$WORK/rs.log" 2>&1 &
RS=$!
"$NODE" "$H/parity.cjs" wait "$WORK/data-ts/gryt.db"
"$NODE" "$H/parity.cjs" wait "$WORK/data-rs/gryt.db"
sleep 2
for p in 5100 5101; do curl -s "127.0.0.1:$p/health"; echo; done
kill $TS $RS
NODE_PATH="$NODE_MODULES" "$NODE" "$H/parity.cjs" diff "$WORK/data-ts" "$WORK/data-rs" > "$WORK/diff.jsonl"
grep -v '^{' "$WORK/diff.jsonl"
