#!/usr/bin/env bash
# Puts the old phone back, updates it to $UPDATE_TEST_DIR/GrytNew.app and checks the end results.
# Names of scenarios, or none for all. PHONE=account does it with the phone that was signed in.
source "$(dirname "$0")/lib.sh"
: "${OLD_APP:?the old app, a debug build for the simulator}"
: "${NEW_APP:=$UPDATE_TEST_DIR/GrytNew.app}"
hello="hallo fra ny enhet"
red=()
trap 'stop_all; shut' EXIT

put_back() {
  stop_all; shut; rm -rf "$run"; cp -R "$copy/run" "$run"; rm -f "$run"/*.pid "$run"/*.log
  xcrun simctl erase "$udid"; boot
  xcrun simctl install "$udid" "$OLD_APP"
  for d in Documents Library; do cp -R "$copy/data/$d" "$(data_dir)/"; done
  cp -R "$copy/group/." "$(group_dir)/"
  shut
  rm -rf "$device/Library/Keychains"; cp -R "$copy/keychains" "$device/Library/Keychains"
  boot
}
update() { xcrun simctl install "$udid" "$NEW_APP"; }
open_new() {
  since=$(date -u +%Y-%m-%dT%H:%M:%S.000Z)
  SIMCTL_CHILD_GRYT_DEV_SILENT=1 SIMCTL_CHILD_GRYT_DEV_PUSH_RELAY=http://127.0.0.1:9 \
    xcrun simctl launch --terminate-running-process "$udid" "$app" > /dev/null
  sleep "${1:-12}"
}
quit() { xcrun simctl terminate "$udid" "$app" 2> /dev/null || true; sleep 2; }
servers() { account_start; server_start 0; server_start 1; }
check() {
  echo "-- $1"
  SINCE=$since COPY=$copy RUN=$run DATA=$(data_dir) GROUP=$(group_dir) READER=$bin/examples/read_archives AFTER_MESSAGES="${2:-}" node "$here/check.mjs" || red+=("$scenario, $1")
}

expected() { node -p "const d = JSON.parse(require('fs').readFileSync('$copy/expected.json')); $1"; }

# The ordinary update, two restarts, then friends who were away come back.
plain() {
  put_back; servers; update
  open_new; quit; check "after the update"
  open_new; quit; check "after a restart"
  open_new; quit; check "after a second restart"
  peer_start Ida 0 ECHO_HELLO=1; peer_start Mina 1 ECHO_HELLO=1; sleep 5
  open_new 15; quit; check "friends who were offline write again" "Ida:$hello,Mina:$hello"
}

# Somebody writes after the old app was last open and before the new one is.
between() {
  put_back; servers
  peer_start Jonas 0 ECHO_HELLO=1; sleep 5; stop_pid "$run/Jonas.pid"
  update; open_new; quit; open_new; quit; check "a message sent in between" "Jonas:$hello"
}

# Killed the moment each file of the import is there, and a bit after the last one.
killed() {
  local at kind=guestServers
  [[ $PHONE == account ]] && kind="accountServers oldSignIn account"
  for at in start server-pins imported-identities $kind peer-pins gryt_friends .archive .archive/2 .archive/2+300 .archive/2+1500; do
    put_back; servers; update
    node "$here/kill-at.mjs" "$(SIMCTL_CHILD_GRYT_DEV_SILENT=1 xcrun simctl launch --wait-for-debugger "$udid" "$app" | awk '{ print $2 }')" "$(group_dir)/Gryt" "$at"
    open_new; quit; open_new; quit; check "killed at $at"
  done
}

twice() {
  put_back; servers; update; open_new; quit
  for key in gryt.oldAppTaken gryt.oldMessagesTaken; do xcrun simctl spawn "$udid" defaults delete "$(data_dir)/Library/Preferences/$app" $key; done
  [[ -z $(xcrun simctl spawn "$udid" defaults read "$(data_dir)/Library/Preferences/$app" | grep Taken) ]] || { echo "it still says it's done" >&2; exit 1; }
  open_new; quit; check "the import run a second time"
}

offline() {
  put_back; account_start; server_start 1; update
  open_new; quit
  server_start 0; open_new; quit; check "Harbour was down at the first launch"
  put_back; update
  open_new; quit
  servers; open_new; quit; check "every server was down at the first launch"
}

# The account service can't be reached at the first launch. Only with PHONE=account.
signed_out() {
  put_back; server_start 0; server_start 1; update
  open_new; quit
  account_start; open_new 20; quit; check "the account service was down at the first launch"
}

# Three starts within a minute, against a server with its ordinary limits.
hurried() {
  put_back; LIMITS_OFF=false servers; update
  for _ in 1 2 3; do open_new 8; quit; done
  check "the third start within a minute"
}

members() {
  local dir; dir=$(mktemp -d)
  cp "$1"/gryt.db* "$dir/"
  sqlite3 "$dir/gryt.db" "select server_user_id, gryt_user_id from users order by 1"
  rm -r "$dir"
}

# The old app over the new one again, after the new one has been used.
back() {
  put_back; servers; update; open_new; quit
  for name in Jonas Ida; do peer_start $name 0; done; peer_start Mina 1
  metro; xcrun simctl install "$udid" "$OLD_APP"; open_old
  echo "-- the old app put back"
  MOBILE_DIR=${MOBILE_DIR:?} METRO_PORT=$METRO_PORT node "$here/back.mjs" "$copy/expected.json" || red+=("back, the old app put back")
  for i in 0 1; do
    [[ $(members "$copy/run/server$i") == "$(members "$run/server$i")" ]] \
      && echo "green the same members on ${names[$i]}" || { echo "RED   somebody new on ${names[$i]}"; red+=("back, members"); }
  done
}

# A message waits in the new app for each of two friends: Jonas is online, Mina comes back later.
write() {
  put_back; servers; update; open_new; quit
  peer_start Jonas 0 ECHO_ADDS=1; sleep 3; open_new; quit
  for name in Jonas Mina; do GRYT_SEED=$(expected "d.seed") "$bin/examples/read_archives" "$(group_dir)/Gryt" "$(expected "d.chats.find((c) => c.name === '$name').conversation")" "written in the new app" > /dev/null; done
  open_new 20; quit; check "writing to a friend who's online" "Jonas:written in the new app,Jonas:echo: written in the new app,Mina:written in the new app"
  peer_start Mina 1 ECHO_ADDS=1; sleep 3; open_new 20; quit
  check "writing to a friend who's offline" "Jonas:written in the new app,Jonas:echo: written in the new app,Mina:written in the new app,Mina:echo: written in the new app"
}

# Jonas has a new phone app too, so neither of them has a device left that the other's knows, and he writes first.
both() {
  put_back; servers; update; open_new; quit
  rm "$run/Jonas.mls"
  (sleep 4; peer_start Jonas 0 ECHO_HELLO=1) &
  open_new 40; quit; check "a friend who updated too" "Jonas:$hello"
}

[[ $# -gt 0 ]] || { set -- plain between twice offline write both back hurried killed; [[ $PHONE == guest ]] || set -- "$@" signed_out; }
for scenario in "$@"; do echo "== $scenario"; "$scenario"; done
echo
[[ ${#red[@]} -eq 0 ]] && echo "all green" || { printf 'red: %s\n' "${red[@]}"; exit 1; }
