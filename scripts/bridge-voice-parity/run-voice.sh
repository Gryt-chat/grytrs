#!/bin/sh
# @discordjs/voice (DAVE off) and the Rust client against fake-voice.cjs, in each mode set, then the diff.
# Needs NODE_MODULES (with ws, @discordjs/voice, @noble/ciphers), WORK (scratch) and RS_TESTS
# (the gryt-server lib test binary); uses ports BASE_PORT..BASE_PORT+3 (default 5320).
set -eu
H=$(cd "$(dirname "$0")" && pwd)
: "${NODE_MODULES:?}" "${WORK:?}" "${RS_TESTS:?}"
P=${BASE_PORT:-5320}
export NODE_MODULES WORK
[ -f "$WORK/cert.pem" ] || openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 30 -subj /CN=127.0.0.1 \
  -keyout "$WORK/key.pem" -out "$WORK/cert.pem" 2>/dev/null
run() {
  node "$H/fake-voice.cjs" $P $((P + 1)) 1 "$1" > "$WORK/fake-ts$2.json" & F=$!; sleep 0.5
  NODE_TLS_REJECT_UNAUTHORIZED=0 node "$H/ts-voice.cjs" 127.0.0.1:$P 2>/dev/null > "$WORK/ts-client$2.json"; wait $F || true
  node "$H/fake-voice.cjs" $((P + 2)) $((P + 3)) 0 "$1" > "$WORK/fake-rs$2.json" & F=$!; sleep 0.5
  GRYT_FAKE_VOICE=ws://127.0.0.1:$((P + 2)) "$RS_TESTS" --ignored --nocapture fake_voice 2>/dev/null | grep '^\[' > "$WORK/rs-client$2.json"; wait $F || true
}
run aead_aes256_gcm_rtpsize,aead_xchacha20_poly1305_rtpsize ""
run aead_aes256_gcm_rtpsize -aes
run aead_xchacha20_poly1305_rtpsize -xchacha
python3 "$H/cmp-voice.py" "$WORK" "" -aes -xchacha
