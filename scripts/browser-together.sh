#!/usr/bin/env bash
# Runs the server's image with the shared browser on, and two members using it. Wants the images gryt-server:try and gryt-sfu:try.
set -euo pipefail
cd "$(dirname "$0")/.."
bash crates/gryt-server/docker/browser/seccomp.sh
docker network create try >/dev/null
gateway=$(docker network inspect try --format '{{(index .IPAM.Config 0).Gateway}}')
secret=$(openssl rand -hex 16)
trap 'docker logs try-server 2>&1 | grep -v third_party/crashpad | tail -n 400; docker logs try-sfu 2>&1 | tail -n 30; docker rm -f try-server try-sfu >/dev/null; docker volume rm try-data >/dev/null; docker network rm try >/dev/null' EXIT
docker run -d --name try-sfu --network try -p 5005:5005 -p 5006:5006/udp -p 4433:4433/udp \
  -e ICE_ADVERTISE_IP="$gateway" -e AUDIO_UDP_PORT=5006 -e VIDEO_TRANSPORT=true gryt-sfu:try
docker run -d --name try-server --network try --init --shm-size 1g --memory "${MEMORY:-2g}" --memory-swap "${MEMORY:-2g}" --add-host site.test:"$gateway" -p 5000:5000 \
  --security-opt no-new-privileges:true --security-opt seccomp=crates/gryt-server/docker/browser/seccomp.json ${EXTRA_DOCKER_ARGS:-} \
  -v try-data:/data -e DATA_DIR=/data -e HOST=0.0.0.0 -e JWT_SECRET="$secret$secret" -e SERVER_PASSWORD="$secret" \
  -e SFU_WS_HOST=ws://try-sfu:9092 -e SFU_PUBLIC_HOST="ws://$gateway:5005" -e GRYT_IDENTITY_TIERS=account,local \
  -e GRYT_BROWSER=on -e GRYT_BROWSER_LOG=1 -e GRYT_BROWSER_LINGER_SECONDS=3 -e GRYT_BROWSER_ALLOW=site.test:8099 gryt-server:try
for _ in $(seq 60); do curl -fsS http://127.0.0.1:5000/health >/dev/null 2>&1 && break; sleep 0.5; done
# The site's name is in what the browser keeps, so the disk must never show it while memory does. A public one's tabs are the exception.
# Alpine's grep can't leave a folder out, so find does.
readable='find "$d" -name channels -prune -o -type f -exec grep -qaF site.test {} \; -print 2>/dev/null | grep -q .'
docker exec try-server sh -c 'while [ ! -e /tmp/enough ]; do for d in /data/browser /dev/shm; do '"$readable"' && touch "/tmp/seen$(basename "$d")"; done; sleep 0.2; done' &
watch=$!
# Whoever has this code becomes the owner of a new server.
# The server prints it just after it starts listening, so /health can answer first.
for _ in $(seq 40); do
  code=$(docker logs try-server 2>&1 | sed -n 's/.*or join with \([^ ]*\) as the invite code.*/\1/p' | head -n 1)
  [[ -n $code ]] && break
  sleep 0.25
done
[[ -n $code ]] || { echo "FAILED: the server never printed its setup code"; exit 1; }
cargo run -q -p gryt-browser --example together -- 127.0.0.1:5000 "$code"
docker exec try-server touch /tmp/enough
wait "$watch"
docker exec try-server test -e /tmp/seenshm || { echo "FAILED: the watch saw no browser in memory either, so it proves nothing"; exit 1; }
if docker exec try-server test -e /tmp/seenbrowser; then echo "FAILED: a browser's data was on disk unencrypted"; exit 1; fi
echo "ok  nothing readable on disk while browsers were open"
if docker logs try-server 2>&1 | grep 'Uncaught SyntaxError'; then echo "FAILED: a script put into pages doesn't parse"; exit 1; fi
docker exec try-server sh -c 'echo "memory peak $(($(cat /sys/fs/cgroup/memory.peak) / 1048576)) MB"; grep oom_kill /sys/fs/cgroup/memory.events'
if docker exec try-server chromium --headless --disable-gpu --user-data-dir=/tmp/peek --dump-dom file:///etc/passwd 2>/dev/null | grep -q root:; then
  echo "FAILED: a page can open the server's files"; exit 1
fi
echo "ok  the server's files stay closed"
docker stop -t 15 try-server >/dev/null
left=$(docker run --rm -v try-data:/data --entrypoint sh gryt-server:try -c 'ls /data/browser; ls /data/browser/people | grep -vc lock')
echo "$left"
if grep -qE '^(public|inbox)$' <<<"$left"; then echo "FAILED: a browser left its data"; exit 1; fi
if docker run --rm -v try-data:/data --entrypoint sh gryt-server:try -c "d=/data/browser; $readable"; then echo "FAILED: the saved browsers can be read"; exit 1; fi
docker run --rm -v try-data:/data --entrypoint grep gryt-server:try -rqaF site.test /data/browser/channels || { echo "FAILED: a public browser saved no tabs"; exit 1; }
[[ $(tail -n 1 <<<"$left") == 2 ]] || { echo "FAILED: expected two people's data"; exit 1; }
