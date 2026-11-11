#!/usr/bin/env bash
# Rebuilds and restarts the window. GPUI has no hot reload wired here and a
# Rust rebuild relinks the exe, so the running one has to go first or the link
# step fails with "Access is denied".
#
#   scripts/restart.sh                      two local servers, voice, debug socket
#   GRYT_HOSTS="chat.example.com" scripts/restart.sh --secure
set -euo pipefail

cd "$(dirname "$0")/.."
export PATH="$PATH:$HOME/.cargo/bin"

HOSTS=${GRYT_HOSTS:-"127.0.0.1:5099 127.0.0.1:5098"}
PORT=${GRYT_DEBUG_PORT:-7777}
# One identity across restarts, so the server keeps seeing the same member.
# Without it every run is a new keypair and a server that is not open to join
# refuses the second one.
SECRET=${GRYT_SECRET:-}
if [ -z "$SECRET" ] && [ -f scripts/.secret ]; then
  SECRET=$(tr -d '
' < scripts/.secret)
fi
VOICE=${GRYT_VOICE:-"../voice-src/native/build/gryt-voice.exe"}
LOG=${GRYT_LOG:-"$PWD/target/gui.log"}

# dav1d for AVIF, from vcpkg on Windows. system-deps reads these instead of pkg-config;
# macOS and Linux use pkg-config and need none of it.
DAV1D_LIB="${VCPKG_ROOT:-$LOCALAPPDATA/vcpkg}/installed/x64-windows-static-md/lib"
if [ -f "$DAV1D_LIB/dav1d.lib" ]; then
  export SYSTEM_DEPS_DAV1D_NO_PKG_CONFIG=1 SYSTEM_DEPS_DAV1D_LIB=dav1d SYSTEM_DEPS_DAV1D_LINK=static
  export SYSTEM_DEPS_DAV1D_SEARCH_NATIVE="$DAV1D_LIB"
fi

taskkill //IM gryt-desktop.exe //F >/dev/null 2>&1 || true
cargo build -j "${JOBS:-4}"

args=($HOSTS --nickname "${GRYT_NICKNAME:-Sivert}" --debug-port "$PORT")
[ -n "$SECRET" ] && args+=(--secret "$SECRET")
[ -f "$VOICE" ] && args+=(--voice "$VOICE")
args+=("$@")

./target/debug/gryt-desktop.exe "${args[@]}" > "$LOG" 2>&1 &

for _ in $(seq 1 40); do
  if netstat -ano | grep -q "127.0.0.1:$PORT.*LISTENING"; then
    echo "up on $PORT, log at $LOG"
    exit 0
  fi
  sleep 0.5
done
echo "no debug socket on $PORT after 20s; see $LOG" >&2
tail -20 "$LOG" >&2 || true
exit 1
