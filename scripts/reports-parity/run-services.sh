#!/bin/sh
# TS and Rust reports services on fresh data dirs, each with its own fakes for Discord, Gryt, the model, the board, App Store Connect and mail.
# Usage: run-services.sh <mode> <reports checkout with node_modules> <gryt-reports binary> <scratch dir> <base port>
# Uses base+0..5: TS service, Rust service, TS fakes, Rust fakes, TS mail sink, Rust mail sink.
set -u
MODE=$1 TS_DIR=$2 BIN=$3 OUT=$4 BASE=$5
HERE=$(cd "$(dirname "$0")" && pwd)
TS_PORT=$BASE RS_PORT=$((BASE + 1)) TS_FAKE=$((BASE + 2)) RS_FAKE=$((BASE + 3))
rm -rf "$OUT/svc-ts-data" "$OUT/svc-rs-data"
[ "$MODE" = testflight ] && { openssl ecparam -genkey -name prime256v1 -noout 2>/dev/null | openssl pkcs8 -topk8 -nocrypt -out "$OUT/asc-key.p8"; openssl pkey -in "$OUT/asc-key.p8" -pubout -out "$OUT/asc-pub.pem"; export ASC_PUB="$OUT/asc-pub.pem"; }
node "$HERE/fake-services.mjs" $TS_FAKE $((BASE + 4)) & F1=$!
node "$HERE/fake-services.mjs" $RS_FAKE $((BASE + 5)) & F2=$!
# Sets the environment for one side: its own port and its own fakes.
env_for() {
  export REPORTS_APP_KEYS=mobile:k1,desktop:k2,web:k3,cli:k4,zeta:k5 TZ=${TZ:-UTC} REPORTS_ADMIN_TOKEN=admin-tok HOST=127.0.0.1 REPORTS_MIN_INTERVAL_SEC=0 REPORTS_PUBLIC_URL=http://127.0.0.1:$1 \
    REPORTS_DISCORD_WEBHOOK_URL=http://127.0.0.1:$2/discord REPORTS_GRYT_WEBHOOK_URL=http://127.0.0.1:$2/gryt
  case $MODE in
    notify) export REPORTS_NOTIFY_ON=receive ;;
    testflight) export REPORTS_NOTIFY_ON=receive REPORTS_ASC_KEY_ID=KEYID REPORTS_ASC_ISSUER_ID=ISSUER REPORTS_ASC_KEY_PATH="$OUT/asc-key.p8" REPORTS_ASC_APP_ID=123456 REPORTS_ASC_API_URL=http://127.0.0.1:$2/asc ASC_REDIRECT=http://127.0.0.1:$2 NODE_OPTIONS="--import $HERE/asc-redirect.mjs" ;;
    digest*|waitlist) export GRYT_SMTP_HOST=127.0.0.1 GRYT_SMTP_PORT=$(($2 + 2)) GRYT_SMTP_USER=mailuser GRYT_SMTP_PASS=mailpass GRYT_SMTP_FROM=reports@example.test "GRYT_SMTP_FROM_NAME=Gryt Rep" GRYT_SMTP_REPLY_TO=help@example.test ;;
    triage*|task*) export REPORTS_TRIAGE_POLL_MS=1000 REPORTS_NOTIFY_ON=triage ANTHROPIC_API_KEY=sk-test ANTHROPIC_BASE_URL=http://127.0.0.1:$2/anthropic ;;
  esac
  case $MODE in
    task|task-ollama) export REPORTS_VIKUNJA_URL=http://127.0.0.1:$2/vikunja REPORTS_VIKUNJA_TOKEN=vk-token ;;
  esac
  case $MODE in
    triage-ollama*|task-ollama*) export REPORTS_OLLAMA_URL=http://127.0.0.1:$2/ollama ;;
  esac
  [ "$MODE" = waitlist ] && export REPORTS_CORS_ORIGINS=https://gryt.example REPORTS_DIGEST_ENABLED=false
  [ "$MODE" = task-ollama ] && export REPORTS_TRIAGE_TIMEOUT_MS=5000
  [ "$MODE" = triage-ollama-think ] && export REPORTS_TRIAGE_THINK=true
}
sleep 1
(env_for $TS_PORT $TS_FAKE; cd "$TS_DIR" && DATA_DIR="$OUT/svc-ts-data" PORT=$TS_PORT exec node --experimental-strip-types src/index.ts) > "$OUT/svc-ts.log" 2>&1 &
TS=$!
(env_for $RS_PORT $RS_FAKE; DATA_DIR="$OUT/svc-rs-data" PORT=$RS_PORT exec "$BIN") > "$OUT/svc-rs.log" 2>&1 &
RS=$!
sleep 3
node "$HERE/drive-services.mjs" $MODE $TS_PORT "$OUT/svc-ts-data" $TS_FAKE > "$OUT/svc-ts.json"
node "$HERE/drive-services.mjs" $MODE $RS_PORT "$OUT/svc-rs-data" $RS_FAKE > "$OUT/svc-rs.json"
kill $TS $RS $F1 $F2
diff "$OUT/svc-ts.json" "$OUT/svc-rs.json" > "$OUT/svc-diff.txt"
echo "diff lines: $(grep -c '^[<>]' "$OUT/svc-diff.txt")"
