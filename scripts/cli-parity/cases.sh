# One case per line: name|setup run in the fixture folder|arguments.
profile() { # id name host port [extra json fields, comma-terminated]
  mkdir -p "servers/$1"
  python3 -I -c '
import json, sys
id, name, host, port, extra = sys.argv[1:6]
p = {"id": id, "name": name, "host": host, "port": int(port), "security": "balanced", "dataDir": "/data",
     "voiceMaxUsers": 0, "trustedProxyHops": 0, "storageBackend": "filesystem"}
p.update(json.loads("{" + extra.strip().rstrip(",") + "}"))
p.setdefault("createdAt", "2026-11-01T10:00:00.5Z")
p.setdefault("updatedAt", "2026-11-01T10:00:00.5Z")
print(json.dumps(p, indent=2))' "$1" "$2" "$3" "$4" "${5:-}" >"servers/$1/profile.json"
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
shared='"jwtSecret": "j", "adminToken": "t", "adminPort": 5279, "storageBackend": "shared",'
CASES+=(
  "env-usage|-|env"
  "env-usage-extra|-|env a b"
  "env-missing|-|env nope"
  "env-plain|profile a 'Alpha' 0.0.0.0 5270 '$full'|env a"
  "env-slugged|profile my-srv 'My Srv' 0.0.0.0 5270 '$full'|env 'My Srv'"
  "env-strict|profile s S 0.0.0.0 5270 '$full \"security\": \"strict\", \"sfuWebSocketUrl\": \"wss://voice.example\",'|env s"
  "env-community-extra|profile c C 0.0.0.0 5270 '$full \"security\": \"community\", \"extraEnv\": {\"STUN_SERVERS\": \"stun:x\", \"S3_BUCKET\": \"b\", \"my_password\": \"p\", \"AWS_ACCESS_KEY\": \"k\", \"Z\": \"\"},'|env c"
  "env-shared-new|profile sh Sh 0.0.0.0 5270 '$shared'|env sh"
  "env-shared-kept|profile sh Sh 0.0.0.0 5270 '$shared'; mkdir -p shared; echo '{\"minioUser\":\"u\",\"minioPassword\":\"p\",\"bucket\":\"bk\"}' >shared/secrets.json|env sh"
  "env-s3|profile s3 S3 0.0.0.0 5270 '$full \"storageBackend\": \"s3\",'|env s3"
)
