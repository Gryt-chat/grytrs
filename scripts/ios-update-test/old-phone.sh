#!/usr/bin/env bash
# Makes "the old phone" with the real old app and saves everything it and the servers stored. PHONE=account signs in to a made-up account first.
source "$(dirname "$0")/lib.sh"
: "${OLD_APP:?the old app, a debug build for the simulator}" "${MOBILE_DIR:?a checkout of the old app, installed, at the same version}"
export MOBILE_DIR METRO_PORT
stop_all; rm -rf "$run" "$copy"; mkdir -p "$run" "$copy"
trap 'stop_all; shut' EXIT

shut; xcrun simctl erase "$udid"; boot
metro

account_start
[[ $PHONE == account ]] && export ACCOUNT=http://127.0.0.1:$account_port
for i in 0 1; do
  server_start $i; stop_pid "$run/server$i.pid"
  sqlite3 "$(db $i)" "update server_config set join_policy = 'open'"
  server_start $i
done
# Mina owns Lighthouse; Kari comes first to Harbour and owns that one.
peer_start Mina 1; sleep 2
xcrun simctl install "$udid" "$OLD_APP"
open_old
(sleep 1; until [[ $(sqlite3 -readonly "$(db 0)" 'select count(*) from users') -gt 0 ]]; do sleep 0.5; done; peer_start Jonas 0; peer_start Ida 0) &
node "$here/old-phone.mjs" "$copy/expected.json" "127.0.0.1:${ports[0]}/Jonas/${MESSAGES:-100}" "127.0.0.1:${ports[0]}/Ida/20" "127.0.0.1:${ports[1]}/Mina/20"

sleep 2
xcrun simctl terminate "$udid" "$app"
stop_all
cp -R "$(data_dir)" "$copy/data"
cp -R "$(group_dir)" "$copy/group"
shut
cp -R "$device/Library/Keychains" "$copy/keychains"
cp -R "$run" "$copy/run"
echo "saved to $copy"
