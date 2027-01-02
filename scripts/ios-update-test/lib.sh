# Sourced by the other scripts. Everything it writes goes under $UPDATE_TEST_DIR, outside the repo.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/../.." && pwd)
: "${UPDATE_TEST_DIR:=/tmp/update-test}" "${SIM_NAME:=Gryt upgrade test 2}" "${METRO_PORT:=8097}"
: "${CARGO_TARGET_DIR:=$repo/target}"
bin=$CARGO_TARGET_DIR/debug
copy=$UPDATE_TEST_DIR/${PHONE:=guest} run=$UPDATE_TEST_DIR/run
app=chat.gryt.app group=group.chat.gryt.app
ports=(5821 5822) account_port=5823 names=("Harbour" "Lighthouse")
mkdir -p "$copy" "$run"

[[ $SIM_NAME == Gryt* ]] || { echo "only a simulator named Gryt ..." >&2; exit 1; }
udid=$(xcrun simctl list devices -j | node -e 'const d=Object.values(JSON.parse(require("fs").readFileSync(0)).devices).flat().filter((d)=>d.isAvailable&&d.name===process.argv[1]);if(d.length!==1)process.exit(1);console.log(d[0].udid)' "$SIM_NAME") || { echo "no single simulator named $SIM_NAME" >&2; exit 1; }
device=$HOME/Library/Developer/CoreSimulator/Devices/$udid/data

db() { echo "$run/server$1/gryt.db"; }

server_start() {
  local i=$1 dir="$run/server$1"
  mkdir -p "$dir"
  GRYT_DISABLE_RATE_LIMITS=${LIMITS_OFF:-true} PORT=${ports[$i]} HOST=127.0.0.1 DATA_DIR=$dir GRYT_MDNS=false METRICS_PORT=0 JWT_SECRET=update-test-only-update-test-only-update-test-only \
    SERVER_NAME="${names[$i]}" GRYT_IDENTITY_TIERS=account,local GRYT_TRUSTED_CERT_ISSUERS=http://127.0.0.1:$account_port GRYT_ALLOW_UNJAILED_IMAGES=1 "$bin/gryt-server" >> "$run/server$i.log" 2>&1 &
  echo $! > "$run/server$i.pid"
  for _ in $(seq 50); do curl -sf "http://127.0.0.1:${ports[$i]}/info" > /dev/null && return; sleep 0.2; done
  echo "server $i didn't start" >&2; return 1
}

account_start() {
  node "$here/fake-account.mjs" "$account_port" "$run/account.json" >> "$run/account.log" 2>&1 &
  echo $! > "$run/account.pid"
}

stop_pid() {
  [[ -f $1 ]] || return 0
  kill "$(cat "$1")" 2>/dev/null || true
  while kill -0 "$(cat "$1")" 2>/dev/null; do sleep 0.1; done
  rm -f "$1"
}

stop_all() { for f in "$run"/*.pid; do [[ -e $f ]] && stop_pid "$f"; done; true; }

# peer_start <name> <server> [VAR=value ...]: mls_echo_bot with its own account and device, kept between runs.
peer_start() {
  local name=$1 i=$2; shift 2
  env ECHO_NAME="$name" ECHO_STATE="$run/$name.account" ECHO_MLS="$run/$name.mls" "$@" "$bin/examples/mls_echo_bot" "127.0.0.1:${ports[$i]}" >> "$run/$name.log" 2>&1 &
  echo $! > "$run/$name.pid"
}

boot() { xcrun simctl bootstatus "$udid" -b > /dev/null; }
shut() { xcrun simctl shutdown "$udid" 2> /dev/null || true; }
data_dir() { xcrun simctl get_app_container "$udid" "$app" data; }
group_dir() { xcrun simctl get_app_container "$udid" "$app" groups | awk -v g="$group" '$1 == g { print $2 }'; }

open_old() { xcrun simctl launch --terminate-running-process "$udid" "$app" -expo.devlauncher.hasGrantedNetworkPermission YES --initialUrl "http://localhost:$METRO_PORT" > /dev/null; }
metro() {
  (cd "$MOBILE_DIR" && CI=1 EXPO_NO_TELEMETRY=1 exec npx expo start --dev-client --port "$METRO_PORT" --localhost) > "$run/metro.log" 2>&1 &
  echo $! > "$run/metro.pid"
  until curl -sf "localhost:$METRO_PORT/status" > /dev/null; do sleep 1; done
}
