#!/bin/sh
# The same sign-in flows against the TS and Rust reports services, with a fake realm in front of both.
# Usage: run-oidc.sh <reports checkout with node_modules> <gryt-reports binary> <scratch dir> <realm port> <ts port> <rust port> [realm] [redirect uri]
set -u
TS_DIR=$1 BIN=$2 OUT=$3 REALM_PORT=$4 TS_PORT=$5 RS_PORT=$6 REALM=${7:-x} REDIRECT=${8:-}
HERE=$(cd "$(dirname "$0")" && pwd)
rm -rf "$OUT/oidc-ts-data" "$OUT/oidc-rs-data"
node "$HERE/fake-oidc.mjs" "$REALM_PORT" &
FAKE=$!
export REPORTS_APP_KEYS="mobile:k1" REPORTS_ADMIN_TOKEN="admin-tok" HOST=127.0.0.1 REPORTS_OIDC_ISSUER="http://127.0.0.1:$REALM_PORT/realms/$REALM" REPORTS_OIDC_CLIENT_ID=gryt-reports REPORTS_OIDC_CLIENT_SECRET=cs-secret REPORTS_SESSION_SECRET=sess-secret REPORTS_BOOTSTRAP_ADMIN=boot
sleep 1
(cd "$TS_DIR" && DATA_DIR="$OUT/oidc-ts-data" PORT=$TS_PORT REPORTS_PUBLIC_URL="http://127.0.0.1:$TS_PORT" REPORTS_OIDC_REDIRECT_URI=$REDIRECT exec node --experimental-strip-types src/index.ts) > "$OUT/oidc-ts.log" 2>&1 &
TS=$!
DATA_DIR="$OUT/oidc-rs-data" PORT=$RS_PORT REPORTS_PUBLIC_URL="http://127.0.0.1:$RS_PORT" REPORTS_OIDC_REDIRECT_URI=$REDIRECT "$BIN" > "$OUT/oidc-rs.log" 2>&1 &
RS=$!
sleep 3
node "$HERE/drive-oidc.mjs" "$TS_PORT" "$REALM_PORT" "$OUT/oidc-ts-data" "$REALM" > "$OUT/oidc-ts.json"
node "$HERE/drive-oidc.mjs" "$RS_PORT" "$REALM_PORT" "$OUT/oidc-rs-data" "$REALM" > "$OUT/oidc-rs.json"
kill $TS $RS $FAKE
diff "$OUT/oidc-ts.json" "$OUT/oidc-rs.json" > "$OUT/oidc-diff.txt"
echo "diff lines: $(grep -c '^[<>]' "$OUT/oidc-diff.txt")"
