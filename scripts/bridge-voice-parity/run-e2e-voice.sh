#!/bin/sh
# The TS server and then the Rust one, each with the Rust SFU, fake-discord-voice.cjs and a Gryt voice
# member (gryt-connect + gryt-voice-tone at 440 Hz) in the bridged room. Discord's member 77 says 660 Hz,
# in 20 ms frames, or the 2.5 ms ones Gryt's engine can play with TONE_FRAME=120.
# Needs NODE_MODULES, GRYT_SERVER (a TS server checkout), GRYT_CLIENT (a client checkout, for socket.io-client),
# WORK, RS_SERVER, RS_SFU, GRYT_CONNECT and VOICE_TONE; uses ports BASE_PORT..BASE_PORT+8 (default 5320).
set -eu
H=$(cd "$(dirname "$0")" && pwd)
: "${NODE_MODULES:?}" "${GRYT_SERVER:?}" "${GRYT_CLIENT:?}" "${WORK:?}" "${RS_SERVER:?}" "${RS_SFU:?}" "${GRYT_CONNECT:?}" "${VOICE_TONE:?}"
P=${BASE_PORT:-5320}
export NODE_MODULES GRYT_SERVER GRYT_CLIENT WORK
[ -f "$WORK/cert.pem" ] || openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 30 -subj /CN=127.0.0.1 \
  -keyout "$WORK/key.pem" -out "$WORK/cert.pem" 2>/dev/null
SRV=$((P + 5)) FAKE=$((P + 6))
base="JWT_SECRET=bridge-voice-e2e-secret-0123456789abcdef HOST=127.0.0.1 GRYT_IDENTITY_TIERS=local,account STORAGE_BACKEND=filesystem METRICS_PORT=0 GRYT_DISABLE_RATE_LIMITS=true SFU_WS_HOST=ws://127.0.0.1:$((P + 1)) SFU_PUBLIC_HOST=ws://127.0.0.1:$P PORT=$SRV"
for side in ${SIDES:-ts rs}; do
  D="$WORK/$side"; rm -rf "$D"; mkdir -p "$D/data"
  (cd "$D" && exec env ICE_ADVERTISE_IP=127.0.0.1 DEBUG=false SFU_METRICS_PORT=0 PORT=$P SFU_CONTROL_PORT=$((P + 1)) SFU_CONTROL_HOST=127.0.0.1 AUDIO_UDP_PORT=$((P + 2)) AUDIO_TRANSPORT_PORT=$((P + 3)) ICE_UDP_MUX_PORT=$((P + 4)) "$RS_SFU" > "$D/sfu.log" 2>&1) & SFU=$!
  tls=0; [ $side = ts ] && tls=1
  NODE_TLS_REJECT_UNAUTHORIZED=0 node "$H/fake-discord-voice.cjs" $FAKE $tls > "$D/fake.log" 2>&1 & F=$!
  if [ $side = ts ]; then
    (cd "$GRYT_SERVER" && exec env $base NODE_TLS_REJECT_UNAUTHORIZED=0 FAKE_DISCORD_API=http://127.0.0.1:$FAKE/api DATA_DIR="$D/data" NODE_PATH="$NODE_MODULES" node -r ts-node/register/transpile-only src/index.ts > "$D/server.log" 2>&1) & S=$!
  else
    env $base DISCORD_API_BASE=http://127.0.0.1:$FAKE/api/v10 DATA_DIR="$D/data" "$RS_SERVER" > "$D/server.log" 2>&1 & S=$!
  fi
  for i in $(seq 1 60); do curl -s 127.0.0.1:$SRV/health > /dev/null && break; sleep 1; done
  VOICE=$(node "$H/e2e-voice.cjs" http://127.0.0.1:$SRV "$D/data/gryt.db")
  "$GRYT_CONNECT" 127.0.0.1:$SRV --nickname Tone --voice-channel "$VOICE" --stay > "$D/connect.log" 2>&1 & C=$!
  for i in $(seq 1 30); do grep -q '^  start ' "$D/connect.log" && break; sleep 1; done
  line=$(grep '^  start ' "$D/connect.log" | head -1 | sed 's/^  start  //')
  (echo "$line"; sleep 30) | GV_TONE=440 "$VOICE_TONE" > /dev/null 2> "$D/tone.log" & T=$!
  # The Gryt member stops after 12 s, so what the bot sends once nobody talks shows up too.
  sleep 12; kill $T 2>/dev/null || true; sleep 3
  curl -s 127.0.0.1:$FAKE/_voice > "$D/voice-early.json"; sleep 5
  curl -s 127.0.0.1:$FAKE/_voice > "$D/voice.json"
  kill $T $C $S $F $SFU 2>/dev/null || true
  [ $side = ts ] && lsof -nP -iTCP:$SRV -sTCP:LISTEN -t | xargs kill 2>/dev/null || true
  sleep 1
done
python3 - "$WORK" "${SIDES:-ts rs}" <<'PY'
import json, re, sys
w = sys.argv[1]
def side(s):
    v = json.load(open(f"{w}/{s}/voice.json"))
    peaks = [float(m) for m in re.findall(r"heard peak ([0-9.]+)", open(f"{w}/{s}/tone.log").read())]
    return {"into Discord": {k: v[k] for k in ("dave", "clear", "opusSeconds", "rmsDb", "peak", "hz")}, "silence frames": v["silence"], "silence after stop": v["silence"] - json.load(open(f"{w}/{s}/voice-early.json"))["silence"],
            "op 4": [e[2] for e in v["log"] if e[1] == "op 4"], "heard in Gryt": {"seconds with sound": len([p for p in peaks if p > 0.05]), "loudest": max(peaks, default=0)}}
for s in sys.argv[2].split():
    print(s, json.dumps(side(s)))
PY
