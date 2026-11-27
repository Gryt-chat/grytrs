#!/bin/sh
# Builds <out>/ts-plugins (JS) and <out>/rs-plugins (wasm from build.sh) with the same folders and manifests.
# Usage: dirs.sh <out> <TS server checkout>
set -u
OUT=$1 TS_DIR=$2 HERE=$(cd "$(dirname "$0")" && pwd)
rm -rf "$OUT/ts-plugins" "$OUT/rs-plugins"
mk() { # folder, manifest json with MAIN where the entry point goes
  for side in ts rs; do
    d=$OUT/$side-plugins/$1; mkdir -p "$d"
    if [ $side = ts ]; then main=index.mjs; cp "$HERE/testplug.mjs" "$d/index.mjs"; else main=plugin.wasm; cp "$OUT/testplug.wasm" "$d/plugin.wasm"; fi
    [ -n "$2" ] && echo "$2" | sed "s/MAIN/$main/" > "$d/manifest.json"
  done
}
LONG=$(printf 'd%.0s' $(seq 1 250))
mk hello "{\"id\":\"hello\",\"name\":\" Hello \",\"version\":\"1.0.0\",\"main\":\"MAIN\",\"author\":\"Gryt\",\"description\":\"$LONG\",\"homepage\":\"javascript:alert(1)\",\"capabilities\":[\"members:read\",\"bogus\",\"members:read\"]}"
mk badcap '{"id":"badcap","name":"B","version":"1","main":"MAIN","capabilities":["members:read"]}'
mk noevent '{"id":"noevent","name":"N","version":"1","main":"MAIN","capabilities":["messages:read","members:read","moderation","messaging"]}'
mk throws '{"id":"throws","name":"T","version":"1","main":"MAIN"}'
mk zdup '{"id":"hello","name":"Dup","version":"1","main":"MAIN"}'
mk nomanifest ""
mk badid '{"id":"Bad","name":"X","version":"1","main":"MAIN"}'
mk watcher '{"id":"watcher","name":"W","version":"1","main":"MAIN","capabilities":["messages:read","members:read"]}'
mk mod '{"id":"mod","name":"M","version":"1","main":"MAIN","capabilities":["messages:read","members:read","moderation"]}'
mk flaky '{"id":"flaky","name":"F","version":"1","main":"MAIN","capabilities":["messages:read","messaging"]}'
mk msg '{"id":"msg","name":"Msg","version":"1","main":"MAIN","capabilities":["messaging"]}'
mkdir -p "$OUT/ts-plugins/presence" "$OUT/rs-plugins/presence"
cp "$TS_DIR/examples/presence/index.mjs" "$TS_DIR/examples/presence/manifest.json" "$OUT/ts-plugins/presence/"
cp "$OUT/presence.wasm" "$HERE/../../crates/gryt-plugin/examples/presence/manifest.json" "$OUT/rs-plugins/presence/"
mk quiet '{"id":"quiet","name":"Quiet","version":"2.0","main":"MAIN","homepage":"https://Example.com/x","capabilities":["messaging","moderation"]}'
