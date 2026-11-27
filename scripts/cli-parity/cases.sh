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
CASES+=(
  "create-none|-|create"
  "create-help|-|create --help"
  "create-bogus|-|create --name a --bogus"
  "create-nan|-|create --name a --port abc"
  "create-missing-value|-|create --name a --port"
  "create-sscanf|-|create --name a --port ' 5270abc'"
  "create-preview|-|create --name 'My Server' --port 5270"
  "create-yes|-|create --name 'My Server' --port 5270 --yes"
  "create-all|-|create --name ' Full One ' --host 127.0.0.1 --port 5271 --security community --voice-seats 10 --proxy-hops 2 --domain 'wss://a.example, ,ws://b.example:5005' --domain wss://c.example -y"
  "create-default-port|-|create --name d --yes"
  "create-beta|echo '{\"channel\":\"beta\"}' >preferences.json|create --name b --port 5272 --yes"
  "create-lan|-|create --name l --port 5273 --lan"
  "create-bad-domain|-|create --name a --domain https://x"
  "create-exists|profile a A 0.0.0.0 5274 '$full'|create --name ' A ' --port 5275 --yes"
  "create-bad-security|-|create --name a --security open"
  "create-bad-host|-|create --name a --host example.com"
  "create-bad-port|-|create --name a --port 70000"
  "create-bad-seats|-|create --name a --voice-seats -1"
  "create-bad-hops|-|create --name a --proxy-hops 17"
  "create-bad-name|-|create --name '!!!'"
  "create-ipv6|-|create --name v6 --host ::1 --port 5276"
)
CASES+=(
  "start-usage|-|start"
  "start-flag|-|start --force"
  "start-two|-|start a b"
  "start-missing|-|start nope"
  "start-ok|profile a 'Alpha' 0.0.0.0 5270 '$full'|start a"
  "start-slug|profile my-srv 'My Srv' 127.0.0.1 5270 '$full'; echo '{\"channel\":\"beta\"}' >preferences.json|start 'My Srv'"
  "start-shared|profile sh Sh 0.0.0.0 5270 '$shared'|start sh"
  "start-settles|profile sh Sh 0.0.0.0 5270 '$shared \"extraEnv\": {\"S3_REGION\": \"x\", \"KEEP\": \"1\"},'; mkdir -p servers/sh/data/gryt; touch servers/sh/data/gryt/.migrated-from-minio|start sh"
  "start-settles-s3|profile s3 S3 0.0.0.0 5270 '$full \"storageBackend\": \"s3\", \"extraEnv\": {\"S3_BUCKET\": \"up\"},'; mkdir -p servers/s3/data/up; touch servers/s3/data/up/.migrated-from-minio|start s3"
  "start-no-docker|profile a A 0.0.0.0 5270 '$full'|start a|PATH=/usr/bin:/bin"
  "start-daemon-down|profile a A 0.0.0.0 5270 '$full'|start a|FAKE_DOCKER_DOWN=1"
  "start-shared-fails|profile a A 0.0.0.0 5270 '$full'|start a|FAKE_DOCKER_FAIL=shared"
  "start-server-fails|profile a A 0.0.0.0 5270 '$full'|start a|FAKE_DOCKER_FAIL=servers/a"
)
# Answers /health on three of the harness's ports: 200, a stranger's 404, and Gryt's own 503.
serve() {
  python3 -I -c '
import http.server, sys
code, body = int(sys.argv[2]), sys.argv[3].encode()
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(code); self.send_header("Content-Type", "application/json"); self.end_headers(); self.wfile.write(body)
    def log_message(self, *a): pass
http.server.HTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()' "$@" &
  SERVED+=($!)
}
SERVED=()
serve 5276 200 '{"status":"ok"}'
serve 5277 404 'nope'
serve 5278 503 '{"status":"unhealthy","service":"signaling-server","reason":"database is","detail":"read-only"}'
trap 'kill "${SERVED[@]}" 2>/dev/null' EXIT
sleep 0.5
CASES+=(
  "doctor-empty|-|doctor"
  "doctor-healthy|profile a A 127.0.0.1 5276 '$full'; profile b B 127.0.0.1 5279 '$full'|doctor"
  "doctor-dup|profile a A 127.0.0.1 5270 '$full'; profile b B 127.0.0.1 5270 '$full'|doctor"
  "doctor-squat|profile a A 127.0.0.1 5277 '$full'|doctor"
  "doctor-unhealthy|profile a A 127.0.0.1 5278 '$full'|doctor"
  "doctor-down|-|doctor|FAKE_DOCKER_DOWN=1"
  "doctor-no-docker|-|doctor|PATH=/usr/bin:/bin"
  "doctor-readonly|chmod 500 .|doctor"
)
CASES+=(
  "remove-usage|-|remove"
  "remove-flag|-|remove --force a"
  "remove-two|-|rm a b"
  "remove-missing|-|remove nope --yes"
  "remove-declined|profile a A 0.0.0.0 5270 '$full'|remove a"
  "remove-wrong-answer|profile a A 0.0.0.0 5270 '$full'|remove a|FAKE_STDIN='b\n'"
  "remove-typed|profile a A 0.0.0.0 5270 '$full'; touch servers/a/compose.yaml; mkdir -p shared servers/a/data/gryt; touch shared/compose.yaml servers/a/data/gryt/x|remove a|FAKE_STDIN='  a \n'"
  "remove-last-keeps-prefs|profile a A 0.0.0.0 5270 '$full'; echo '{\"channel\":\"beta\"}' >preferences.json|rm a -y"
  "remove-one-of-two|profile a A 0.0.0.0 5270 '$shared'; profile b B 0.0.0.0 5271 '$full'; touch servers/a/compose.yaml|remove a --yes"
  "remove-last-shared|profile a A 0.0.0.0 5270 '$shared'; mkdir shared; touch shared/compose.yaml|remove a --yes"
  "remove-image-ref|profile a A 0.0.0.0 5270 '$full'|remove a --yes|FAKE_DOCKER_ANSWERS='Config.Image=>ghcr.io/gryt-chat/server:1.2.3'"
  "remove-down-fails|profile a A 0.0.0.0 5270 '$full'; touch servers/a/compose.yaml|remove a --yes|FAKE_DOCKER_FAIL=down"
  "remove-shared-fails|profile a A 0.0.0.0 5270 '$full'; mkdir shared; touch shared/compose.yaml|remove a --yes|FAKE_DOCKER_FAIL=volumes"
  "remove-no-docker|profile a A 0.0.0.0 5270 '$full'|remove a --yes|PATH=/usr/bin:/bin"
)
CASES+=(
  "remove-as-root|profile a A 0.0.0.0 5270 '$full'; mkdir -p servers/a/data/x; touch servers/a/data/x/f; chmod 500 servers/a/data/x|remove a --yes"
)
up='Running}} gryt-a=>true'
sfu='Running}} gryt-sfu=>true'
ver() { echo "before:Config.Env}}{{println .}}{{end}} gryt-a=>SERVER_VERSION=$1\nPATH=/bin;;after:Config.Env}}{{println .}}{{end}} gryt-a=>SERVER_VERSION=$2"; }
ref='Config.Image}} gryt-a=>ghcr.io/gryt-chat/server:latest'
pa="profile a A 0.0.0.0 5270 '$full'"
CASES+=(
  "pull-none|-|pull"
  "pull-two|-|pull a b"
  "pull-shared-and-id|-|pull --shared a"
  "pull-flag|-|pull a -x"
  "pull-auto|-|pull a --auto on"
  "pull-missing|-|pull nope"
  "pull-not-running|$pa|pull a"
  "pull-force|$pa|pull a --force|FAKE_DOCKER_ANSWERS='$up;;$sfu;;$ref;;$(ver 1.2.0 1.3.0)'"
  "pull-force-same|$pa|pull -f a|FAKE_DOCKER_ANSWERS='$up;;$ref;;$(ver 1.2.0 1.2.0)'"
  "pull-off-channel|$pa; echo '{\"channel\":\"beta\"}' >preferences.json|pull a|FAKE_DOCKER_ANSWERS='$up;;$ref;;$(ver 1.2.0 1.3.0-beta.1)'"
  "pull-no-version|$pa|pull a|FAKE_DOCKER_ANSWERS='$up;;$ref'"
  "pull-newest|$pa|pull a|FAKE_DOCKER_ANSWERS='$up;;$ref;;$(ver 999.0.0 999.0.0)'"
  "pull-newest-beta|$pa; echo '{\"channel\":\"beta\"}' >preferences.json|pull a|FAKE_DOCKER_ANSWERS='$up;;Config.Image}} gryt-a=>ghcr.io/gryt-chat/server:latest-beta;;$(ver 999.0.0 999.0.0)'"
  "pull-behind|$pa|pull a|FAKE_DOCKER_ANSWERS='$up;;$ref;;$(ver 0.0.1 0.0.2)'"
  "pull-pull-fails|$pa|pull a -f|FAKE_DOCKER_FAIL='yaml pull' FAKE_DOCKER_ANSWERS='$up'"
  "pull-up-fails|$pa|pull a -f|FAKE_DOCKER_FAIL='up --detach' FAKE_DOCKER_ANSWERS='$up;;$(ver 1.0.0 1.0.0)'"
  "pull-settles|profile a A 0.0.0.0 5270 '$shared'; mkdir -p servers/a/data/gryt; touch servers/a/data/gryt/.migrated-from-minio|pull a -f|FAKE_DOCKER_ANSWERS='$up'"
  "pull-shared-down|-|pull --shared"
  "pull-shared|$pa|pull --shared|FAKE_DOCKER_ANSWERS='$sfu;;before:Image}} gryt-sfu=>sha256:aaaaaaaaaaaaaaaaaaaa;;after:Image}} gryt-sfu=>sha256:bbbbbbbbbbbbbbbbbbbb'"
  "pull-shared-same|-|pull --shared|FAKE_DOCKER_ANSWERS='$sfu;;Image}} gryt-sfu=>sha256:aaaa'"
  "pull-shared-fails|-|pull --shared|FAKE_DOCKER_FAIL='yaml pull' FAKE_DOCKER_ANSWERS='$sfu'"
)
CASES+=(
  "update-dev|-|update"
  "update-dev-check|-|update --check"
)
