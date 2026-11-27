#!/bin/sh
# The TS side of the numbers the Rust unit tests pin: the SFU client's frames, gain.ts and the WASM Opus packets.
# Needs NODE_MODULES (with ws, ts-node, @gryt/voice), GRYT_SERVER (a server checkout) and WORK; uses port BASE_PORT (default 5320).
set -eu
H=$(cd "$(dirname "$0")" && pwd)
: "${NODE_MODULES:?}" "${GRYT_SERVER:?}" "${WORK:?}"
P=${BASE_PORT:-5320}
export NODE_MODULES GRYT_SERVER WORK NODE_PATH="$NODE_MODULES" TS_NODE_PROJECT="$GRYT_SERVER/tsconfig.json"
ts() { (cd "$GRYT_SERVER" && node -r ts-node/register/transpile-only "$@"); }
node "$H/sfu-fake.cjs" $P 3000 > "$WORK/sfu-fake-ts.json" & F=$!; sleep 0.3
ts "$H/ts-sfuclient.ts" $P; wait $F; cat "$WORK/sfu-fake-ts.json"; echo
ts "$H/ts-gain.ts"
node "$H/opus-wasm.mjs"
