# One case per line: name|setup run in the fixture folder|arguments.
profile() { # id name host port [extra json]
  mkdir -p "servers/$1"
  cat >"servers/$1/profile.json" <<JSON
{
  "id": "$1",
  "name": "$2",
  "host": "$3",
  "port": $4,
  "security": "balanced",
  "dataDir": "/data",
  "voiceMaxUsers": 0,
  "trustedProxyHops": 0,
  "storageBackend": "filesystem",
  ${5:-}
  "createdAt": "2026-11-01T10:00:00.5Z",
  "updatedAt": "2026-11-01T10:00:00.5Z"
}
JSON
}
full='"jwtSecret": "j", "adminToken": "t", "adminPort": 5279,'
CASES=(
  "version|-|version"
  "version-flag|-|--version"
  "version-short|-|-v"
  "help|-|help"
  "help-flag|-|--help"
  "help-short|-|-h"
  "unknown|-|frobnicate"
  "unknown-quoted|-|'a b\"c'"
  "list-empty|-|list"
  "list-two|profile b Bravo 0.0.0.0 5270 '$full'; profile a 'alpha <&>' 127.0.0.1 5271 '$full'|list"
  "list-ipv6|profile v6 V6 ::1 5272 '$full'|list"
  "list-long|profile a-very-long-server-id-here 'Long' 0.0.0.0 5273 '$full'|list"
  "list-migrates|profile old Old 0.0.0.0 5274; profile old2 Old2 0.0.0.0 5275 '\"extraEnv\": {\"Z\": \"1\", \"A\": \"x&y\"},'|list"
  "list-invalid-migrates|profile bad Bad not-an-ip 5276|list"
  "channel-default|-|channel"
  "channel-beta|-|channel beta"
  "channel-stable|echo '{\"channel\":\"beta\"}' >preferences.json|channel stable"
  "channel-bad|-|channel nightly"
  "channel-garbage|echo 'nope' >preferences.json|channel"
  "channel-unknown|echo '{\"channel\":\"nightly\"}' >preferences.json|channel"
  "channel-read-beta|echo '{\"channel\":\"beta\"}' >preferences.json|channel"
)
