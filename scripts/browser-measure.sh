#!/usr/bin/env bash
# What the shared browser costs on this machine. Wants the image gryt-server:try. GPU=1 adds /dev/dri.
set -euo pipefail
cd "$(dirname "$0")/.."
bash crates/gryt-server/docker/browser/seccomp.sh
lscpu | grep -E '^(Model name|CPU\(s\))'
gpu=()
[ -z "${GPU:-}" ] || gpu=(--device /dev/dri --group-add "$(stat -c %g /dev/dri/renderD128)")
sizes=(1280x720@30 1920x1080@30 1280x720@60 1920x1080@60)
[ -z "${GPU:-}" ] || sizes=(1920x1080@60 2560x1440@60 2560x1440@120)
for want in "${sizes[@]}"; do
  echo "== $want"
  docker run --rm --init --shm-size 1g --memory 2g --memory-swap 2g --security-opt no-new-privileges:true \
    --security-opt seccomp=crates/gryt-server/docker/browser/seccomp.json "${gpu[@]}" --entrypoint gryt-browser gryt-server:try \
    probe --uncapped yes --size "${want%@*}" --fps "${want#*@}" --kbps 12000 --seconds 8 || echo "did not finish"
done
