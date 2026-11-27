#!/bin/sh
# @discordjs/voice with DAVE on and the Rust client against fake-dave.cjs, then the diff.
# Needs NODE_MODULES (with ws, @discordjs/voice, @snazzah/davey), WORK (scratch) and RS_TESTS
# (the gryt-server lib test binary); uses ports BASE_PORT..BASE_PORT+3 (default 5320).
set -eu
H=$(cd "$(dirname "$0")" && pwd)
: "${NODE_MODULES:?}" "${WORK:?}" "${RS_TESTS:?}"
P=${BASE_PORT:-5320}
export NODE_MODULES WORK
[ -f "$WORK/cert.pem" ] || openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 30 -subj /CN=127.0.0.1 \
  -keyout "$WORK/key.pem" -out "$WORK/cert.pem" 2>/dev/null
node "$H/fake-dave.cjs" $P $((P + 1)) 1 > "$WORK/fake-dave-ts.json" & F=$!; sleep 0.5
NODE_TLS_REJECT_UNAUTHORIZED=0 node "$H/ts-dave.cjs" 127.0.0.1:$P 2>/dev/null > "$WORK/ts-dave.json"; wait $F || true
node "$H/fake-dave.cjs" $((P + 2)) $((P + 3)) 0 > "$WORK/fake-dave-rs.json" & F=$!; sleep 0.5
GRYT_FAKE_VOICE=ws://127.0.0.1:$((P + 2)) "$RS_TESTS" --ignored --nocapture fake_dave 2>/dev/null | grep '^\[' > "$WORK/rs-dave.json"; wait $F || true
python3 - "$WORK" <<'PY'
import json, sys
w = sys.argv[1]
# The gateway and UDP race each other into the fake, so each is compared in its own order.
load = lambda f: json.load(open(f"{w}/{f}"))
ts, rs = load("fake-dave-ts.json"), load("fake-dave-rs.json")
pairs = [(k, [e for e in ts if e[0] == k], [e for e in rs if e[0] == k]) for k in ("ws", "udp")]
pairs.append(("client", load("ts-dave.json"), load("rs-dave.json")))
diffs = 0
for name, a, b in pairs:
    same = a == b
    diffs += not same
    print("same" if same else "DIFF", name, json.dumps(a)[:4000])
    if not same: print("     RS", json.dumps(b)[:4000])
print("TOTAL", diffs)
PY
