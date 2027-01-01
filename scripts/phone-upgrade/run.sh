#!/usr/bin/env bash
# The device side of .github/workflows/phone-upgrade.yml. Needs OUT, a booted emulator with adbd as root, and test-server/ installed.
# Usage: run.sh server-new <a|b> <name> | server-start|server-stop <a|b> | old-app | before | upgrade <scenario> | round <n>
set -euo pipefail
cd "$(dirname "$0")/../.."
here=scripts/phone-upgrade
app=chat.gryt.mobile
data=/data/data/$app
servers="$RUNNER_TEMP/servers"
dbs=("$servers/a/gryt.db" "$servers/b/gryt.db")
port() { [ "$1" = a ] && echo 5077 || echo 5078; }

server_start() {
  local dir="$servers/$1" p
  p=$(port "$1")
  mkdir -p "$dir"
  [ -f "$dir/secret" ] || openssl rand -hex 32 > "$dir/secret"
  # Two servers advertising the same mDNS name makes the second one throw.
  (cd test-server && PORT=$p HOST=127.0.0.1 DATA_DIR="$dir" SERVER_NAME="$(cat "$dir/name")" SERVER_INSTANCE_ID="$1" DISABLE_S3=true GRYT_IDENTITY_TIERS=local,account JWT_SECRET=$(cat "$dir/secret") \
    nohup node -r ts-node/register src/index.ts >> "$OUT/server-$1.log" 2>&1 & echo $! > "$dir/pid")
  for _ in $(seq 1 60); do
    kill -0 "$(cat "$dir/pid")" 2> /dev/null || break
    curl -sf "http://127.0.0.1:$p/info" > /dev/null && return 0
    sleep 2
  done
  echo "::error::Server $1 didn't start."; return 1
}

server_stop() {
  local pid
  pid=$(cat "$servers/$1/pid")
  kill "$pid" 2> /dev/null || true
  for _ in $(seq 1 20); do kill -0 "$pid" 2> /dev/null || return 0; sleep 1; done
  kill -9 "$pid" 2> /dev/null || true
}

# A new server only takes invites, and no env var changes that. /info reads it at boot.
server_new() {
  mkdir -p "$servers/$1"
  echo "$2" > "$servers/$1/name"
  server_start "$1"
  sqlite3 "$servers/$1/gryt.db" "UPDATE server_config SET join_policy='open', display_name='$2', is_configured=1"
  server_stop "$1"
  server_start "$1"
  curl -s "http://127.0.0.1:$(port "$1")/info" | grep -q '"joinPolicy":"open"'
}

esc() { python3 -c 'import re, sys; print(re.escape(sys.argv[1]))' "$1"; }

launch() { adb shell monkey -p $app -c android.intent.category.LAUNCHER 1 > /dev/null; }

maestro_run() {
  local name=$1; shift
  mkdir -p "$OUT/maestro"
  maestro test "$@" && return 0
  adb exec-out screencap -p > "$OUT/maestro/$name.png"
  adb shell uiautomator dump /sdcard/ui.xml > /dev/null && adb pull /sdcard/ui.xml "$OUT/maestro/$name.xml" > /dev/null
  return 1
}

old_app() {
  adb install apks/old.apk
  # Somebody to write to: a first identity joins and takes DMs from anyone, then the app is cleared for the phone's own.
  maestro_run peer -e GRYT_TEST_SERVER=127.0.0.1:5077 -e SERVER_NAME="Upgrade test A" $here/old-app-join.yaml
  sleep 10
  local peer
  peer=$(sqlite3 "${dbs[0]}" "SELECT gryt_user_id FROM users LIMIT 1")
  sqlite3 "${dbs[0]}" "INSERT OR REPLACE INTO contact_prefs VALUES ('$peer', 'everyone', 'everyone', '2027-01-01T00:00:00.000Z')"
  local nick
  nick=$(sqlite3 "${dbs[0]}" "SELECT nickname FROM users LIMIT 1")
  echo "PEER=$nick" >> "$GITHUB_ENV"
  maestro_run phone -e GRYT_TEST_SERVER=127.0.0.1:5077 -e SERVER_NAME="Upgrade test A" $here/old-app-join.yaml
  [ "$(sqlite3 "${dbs[0]}" "SELECT COUNT(*) FROM users")" = 2 ] || { echo "::error::The second identity didn't join as a second member."; return 1; }
  echo "PHONE=$(sqlite3 "${dbs[0]}" "SELECT nickname FROM users ORDER BY created_at LIMIT 1 OFFSET 1")" >> "$GITHUB_ENV"
  maestro_run dm -e PEER="$(esc "$nick")" -e DM_TEXT="$DM_TEXT" $here/old-app-dm.yaml || true
  sleep 10
  local phone
  phone=$(sqlite3 "${dbs[0]}" "SELECT server_user_id FROM users ORDER BY created_at LIMIT 1 OFFSET 1")
  [ "$(sqlite3 "${dbs[0]}" "SELECT (SELECT COUNT(*) FROM mls_log WHERE sender_server_user_id = '$phone') + (SELECT COUNT(*) FROM messages WHERE sender_server_id = '$phone')")" -gt 0 ] \
    || echo "::error::The server got no DM from the React Native app."
  maestro_run add-b -e GRYT_TEST_SERVER=127.0.0.1:5078 -e FROM="Upgrade test A" -e SERVER_NAME="Upgrade test B" $here/old-app-add-server.yaml
  # Time for it to publish its keys and save what it has.
  sleep 15
  adb exec-out screencap -p > "$OUT/old-app.png"
}

pull_old() {
  rm -rf "$1"
  for f in databases/RKStorage shared_prefs/SecureStore.xml files/SQLite/gryt-archive.db; do
    mkdir -p "$1/$(dirname $f)"
    for part in "$f" "$f-wal" "$f-shm"; do adb pull "$data/$part" "$1/$part" > /dev/null 2>&1 || true; done
  done
}

before() {
  adb shell am force-stop $app
  pull_old "$OUT/old"
  echo "Rows in the old app's archive: $(sqlite3 "$OUT/old/files/SQLite/gryt-archive.db" "SELECT COUNT(*) FROM messages" 2>&1)"
  python3 $here/check.py before "$OUT/old" "$OUT/before.json" "${dbs[@]}"
}

now() { date -u +%Y-%m-%dT%H:%M:%S.000Z; }

upgrade() {
  adb shell ls -la $data/files/SQLite
  adb install -r apks/new.apk
  adb shell ls -la $data/files/SQLite
  adb shell dumpsys package $app | grep -m2 -E 'versionCode|versionName'
  now > "$OUT/since"
  case "$1" in
    plain) launch ;;
    killed)
      launch
      sleep 2
      adb shell "kill -9 \$(pidof $app)" || true
      sleep 1
      launch ;;
    offline)
      adb reverse --remove-all
      adb shell cmd connectivity airplane-mode enable
      launch
      sleep 30
      adb exec-out screencap -p > "$OUT/offline.png"
      adb shell cmd connectivity airplane-mode disable
      adb reverse tcp:5077 tcp:5077
      adb reverse tcp:5078 tcp:5078 ;;
    server-down)
      server_stop b
      launch
      sleep 30
      server_start b ;;
    *) echo "::error::No scenario $1"; return 1 ;;
  esac
}

round() {
  local n=$1 status=0
  if [ "$n" != 1 ]; then
    adb shell am force-stop $app
    now > "$OUT/since"
    launch
  fi
  python3 $here/check.py wait "$OUT/before.json" "$(cat "$OUT/since")" 180 "${dbs[@]}"
  sleep 5
  adb exec-out screencap -p > "$OUT/new-app-$n.png"
  maestro_run "no-ask-$n" $here/new-app-no-ask.yaml || { echo "::error::Round $n: the native app asks about notifications the old app already had an answer for."; status=1; }
  local phone sent
  phone=$(sqlite3 "${dbs[0]}" "SELECT server_user_id FROM users WHERE nickname = '${PHONE:-}'")
  sent() { sqlite3 "${dbs[0]}" "SELECT (SELECT COUNT(*) FROM mls_log WHERE sender_server_user_id = '$phone') + (SELECT COUNT(*) FROM messages WHERE sender_server_id = '$phone')"; }
  sent=$(sent)
  if maestro_run "dm-kept-$n" -e PEER="$(esc "${PEER:-}")" -e DM_TEXT="$DM_TEXT" $here/new-app-dm.yaml; then
    maestro_run "dm-new-$n" -e PEER="$(esc "${PEER:-}")" -e NEW_TEXT="written after start $n" $here/new-app-send.yaml || { echo "::error::Round $n: the native app couldn't write a new DM in the old conversation."; status=1; }
    sleep 5
    [ "$(sent)" -gt "$sent" ] || { echo "::error::Round $n: the server got no new DM from the phone."; status=1; }
  else
    echo "::error::Round $n: the old DM isn't in the native app exactly once, in its conversation, from the phone."
    status=1
  fi
  adb shell am force-stop $app
  pull_old "$OUT/old-$n"
  adb pull $data/shared_prefs/gryt.xml "$OUT/gryt-$n.xml" > /dev/null || echo "<map />" > "$OUT/gryt-$n.xml"
  python3 $here/check.py after "$OUT/before.json" "$(cat "$OUT/since")" "$n" "$OUT/old-$n" "$OUT/gryt-$n.xml" "${dbs[@]}" || status=1
  if grep -E "the old app's (data|messages) couldn't be read|of the old app's messages couldn't be opened" "$OUT/logcat.txt"; then
    echo "::error::Round $n: the native app couldn't read what the React Native app left."
    status=1
  fi
  if grep -A20 "FATAL EXCEPTION" "$OUT/logcat.txt" | grep -q chat.gryt; then
    echo "::error::Round $n: an app crashed; see logcat."
    status=1
  fi
  return $status
}

cmd=$1; shift
case "$cmd" in
  server-new) server_new "$@" ;;
  server-start) server_start "$@" ;;
  server-stop) server_stop "$@" ;;
  old-app) old_app ;;
  before) before ;;
  upgrade) upgrade "$@" ;;
  round) round "$@" ;;
  *) sed -n 3p "$0"; exit 1 ;;
esac
