#!/bin/sh
# The Go SFU and the Rust one side by side, sfu-virtual.cjs driving both, then the diff.
# Needs NODE_MODULES (with ws), WORK (scratch), GO_SFU and RS_SFU (binaries); uses ports BASE_PORT..BASE_PORT+9 (default 5320).
set -eu
H=$(cd "$(dirname "$0")" && pwd)
: "${NODE_MODULES:?}" "${WORK:?}" "${GO_SFU:?}" "${RS_SFU:?}"
P=${BASE_PORT:-5320}
base="ICE_ADVERTISE_IP=127.0.0.1 MAX_PEERS=5 DEBUG=false SFU_METRICS_PORT=0 SFU_CONTROL_HOST=127.0.0.1"
sfu() { cd "$WORK" && exec env $base PORT=$2 SFU_CONTROL_PORT=$(($2 + 1)) AUDIO_UDP_PORT=$(($2 + 2)) AUDIO_TRANSPORT_PORT=$(($2 + 3)) ICE_UDP_MUX_PORT=$(($2 + 4)) "$1" > "$WORK/$3.log" 2>&1; }
sfu "$GO_SFU" $P gosfu & G=$!
sfu "$RS_SFU" $((P + 5)) rsfu & R=$!
sleep 2
NODE_MODULES="$NODE_MODULES" node "$H/sfu-virtual.cjs" $P:$((P + 1)) $((P + 5)):$((P + 6)) | tee "$WORK/sfu.out" | grep -E '^(DIFF|TOTAL)' || true
kill $G $R 2>/dev/null || true
