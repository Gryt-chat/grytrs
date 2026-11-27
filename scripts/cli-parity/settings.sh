#!/usr/bin/env bash
# The settings screen against a live server: each manager opens it, changes two settings and
# leaves; the server's settings afterwards must be the same. Needs a server whose management
# API answers on ADMIN_PORT with ADMIN_TOKEN, and its main port on SERVER_PORT.
set -uo pipefail
OUT=${OUT:?}; RS_BIN=${RS_BIN:?}; ADMIN_PORT=${ADMIN_PORT:?}; ADMIN_TOKEN=${ADMIN_TOKEN:?}; SERVER_PORT=${SERVER_PORT:?}
HERE=$(cd "$(dirname "$0")" && pwd)
api() { curl -sf -X "$1" -H "Authorization: Bearer $ADMIN_TOKEN" -H 'Content-Type: application/json' ${2:+-d "$2"} "http://127.0.0.1:$ADMIN_PORT/management/settings"; }
keys='[(b"", 1.5), (b"c", 1.5), (b" ", 1.5), (b"j", 0.2), (b"j", 0.2), (b"j", 0.2), (b" ", 1.5), (b"\x1b", 0.5), (b"q", 1.0)]'
for impl in go rs; do
  bin=$OUT/parity/gryt-go; [ "$impl" = rs ] && bin=$RS_BIN
  api PATCH '{"joinPolicy":"invite","profanityMode":"censor"}' >/dev/null || { echo "server not answering"; exit 1; }
  cfg=$OUT/settings-$impl; rm -rf "$cfg"; mkdir -p "$cfg/servers/s"
  printf '{"id":"s","name":"S","host":"127.0.0.1","port":%s,"security":"balanced","dataDir":"/data","voiceMaxUsers":0,"trustedProxyHops":0,"storageBackend":"filesystem","jwtSecret":"j","adminToken":"%s","adminPort":%s}' \
    "$SERVER_PORT" "$ADMIN_TOKEN" "$ADMIN_PORT" >"$cfg/servers/s/profile.json"
  python3 -I "$HERE/tui-keys.py" "$bin" "$cfg" "$cfg.log" "$keys" || { echo "$impl manager exited non-zero"; exit 1; }
  api GET | python3 -I -c 'import json,sys; s=json.load(sys.stdin); print(s["joinPolicy"], s["profanityMode"], s["discoverable"], s["lanOpen"])' >"$cfg.after"
done
diff "$OUT/settings-go.after" "$OUT/settings-rs.after" && echo "server settings match: $(cat "$OUT/settings-rs.after")"
