#!/bin/sh
# Both workers on copies of one video job queue, then the diff. Needs TS_WORKER (an image-worker
# checkout), NODE_MODULES, WORK (scratch), RS_BIN and ffmpeg; uses ports 5460-5461. MODE is the
# server's chat video setting (original, balanced or small).
set -eu
H=$(cd "$(dirname "$0")" && pwd)
NODE=$(command -v node)
: "${TS_WORKER:?}" "${NODE_MODULES:?}" "${WORK:?}" "${RS_BIN:?}"
MODE=${MODE:-original}
C="$WORK/corpus"
if [ ! -d "$C" ]; then
  mkdir -p "$C"
  ff() { out=$1; shift; ffmpeg -hide_banner -loglevel error -y "$@" "$C/$out"; }
  src="testsrc2=size=640x360:rate=30:duration=3"
  tone="sine=frequency=440:duration=3"
  ff h264-audio.mp4 -f lavfi -i "$src" -f lavfi -i "$tone" -c:v libx264 -pix_fmt yuv420p -c:a aac
  ff h264-silent.mp4 -f lavfi -i "$src" -c:v libx264 -pix_fmt yuv420p
  ff h264-opus.mkv -f lavfi -i "$src" -f lavfi -i "$tone" -c:v libx264 -pix_fmt yuv420p -c:a libopus
  ff vp9-silent.webm -f lavfi -i "$src" -c:v libvpx-vp9 -b:v 300k
  ff vp9-opus.webm -f lavfi -i "$src" -f lavfi -i "$tone" -c:v libvpx-vp9 -b:v 300k -c:a libopus
  ff av1-audio.mp4 -f lavfi -i "$src" -f lavfi -i "$tone" -c:v libsvtav1 -preset 10 -c:a aac
  ff hevc.mov -f lavfi -i "$src" -c:v libx265 -tag:v hvc1 -pix_fmt yuv420p
  ff h264-mp3.mp4 -f lavfi -i "$src" -f lavfi -i "$tone" -c:v libx264 -pix_fmt yuv420p -c:a libmp3lame
  ff h264-hi10.mp4 -f lavfi -i "$src" -c:v libx264 -pix_fmt yuv420p10le
  ff odd-321x181.mp4 -f lavfi -i "testsrc2=size=321x181:rate=30:duration=2" -c:v libx264 -pix_fmt yuv420p
  ff portrait.mp4 -f lavfi -i "testsrc2=size=360x640:rate=30:duration=2" -c:v libx264 -pix_fmt yuv420p
  ffmpeg -hide_banner -loglevel error -y -f lavfi -i "$src" -c:v libx264 -pix_fmt yuv420p "$WORK/plain.mp4"
  ffmpeg -hide_banner -loglevel error -y -display_rotation 90 -i "$WORK/plain.mp4" -c copy "$C/rotated90.mp4"
  ff short-0.5s.mp4 -f lavfi -i "testsrc2=size=640x360:rate=30:duration=0.5" -c:v libx264 -pix_fmt yuv420p
  ff one-frame.mp4 -f lavfi -i "$src" -frames:v 1 -c:v libx264 -pix_fmt yuv420p
  ff huge-8k.mp4 -f lavfi -i "testsrc2=size=7680x4320:rate=24:duration=1" -c:v libx264 -preset ultrafast -pix_fmt yuv420p
  ff long-10min.mp4 -f lavfi -i "testsrc2=size=160x90:rate=5:duration=600" -f lavfi -i "sine=frequency=330:duration=600" -c:v libx264 -preset veryfast -crf 35 -pix_fmt yuv420p -c:a aac -b:a 32k
  ff not-allowed.avi -f lavfi -i "$src" -c:v mpeg4
  ff not-allowed.flv -f lavfi -i "$src" -c:v flv1
  ff audio-only.m4a -f lavfi -i "$tone" -c:a aac
  head -c 20000 "$C/h264-audio.mp4" > "$C/truncated-20k.mp4"
  head -c 3000 "$C/h264-audio.mp4" > "$C/truncated-3k.mp4"
  head -c 5000 /dev/urandom > "$C/garbage.mp4"
  : > "$C/empty.mp4"
fi
for side in ts rs; do "$NODE" "$H/parity.cjs" setup "$C" "$WORK/data-$side" "$MODE"; done
common="env -i PATH=/opt/homebrew/bin:/usr/bin:/bin HOME=$HOME IMAGE_WORKER_CONCURRENCY=2 IMAGE_WORKER_POLL_MS=500 IMAGE_WORKER_BACKFILL_MS=3600000 IMAGE_WORKER_BACKFILL_BATCH=5"
(cd "$TS_WORKER" && exec $common DATA_DIR="$WORK/data-ts" HEALTH_PORT=5460 NODE_PATH="$NODE_MODULES" "$NODE" -r ts-node/register/transpile-only src/index.ts > "$WORK/ts-$MODE.log" 2>&1) &
TS=$!
$common DATA_DIR="$WORK/data-rs" HEALTH_PORT=5461 "$RS_BIN" > "$WORK/rs-$MODE.log" 2>&1 &
RS=$!
"$NODE" "$H/parity.cjs" wait "$WORK/data-ts/gryt.db"
"$NODE" "$H/parity.cjs" wait "$WORK/data-rs/gryt.db"
sleep 1
for p in 5460 5461; do curl -s "127.0.0.1:$p/health"; echo; done
kill $TS $RS
NODE_PATH="$NODE_MODULES" "$NODE" "$H/parity.cjs" diff "$WORK/data-ts" "$WORK/data-rs" > "$WORK/diff-$MODE.jsonl"
grep -v '^{' "$WORK/diff-$MODE.jsonl"
