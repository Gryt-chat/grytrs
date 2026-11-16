#!/usr/bin/env bash
# Relaunches the port as the comparison Electron client's own member on server A.
# The key comes from Gryt's exportLocalIdentities, saved by the comparison setup.
set -euo pipefail
cd "$(dirname "$0")/.."
D=$(node -e "console.log(JSON.parse(require('fs').readFileSync(process.env.TEMP+'/druid.json','utf8'))[0].d)")
GRYT_SECRET="$D" GRYT_NICKNAME=Druid GRYT_HOSTS="127.0.0.1:5099" bash scripts/restart.sh
n=0; until node scripts/gq.mjs state 2>/dev/null | grep -q '"status": "joined"' || [ $n -ge 30 ]; do n=$((n+1)); node -e "setTimeout(()=>{},1000)"; done
