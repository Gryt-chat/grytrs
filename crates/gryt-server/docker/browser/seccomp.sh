#!/usr/bin/env bash
# Docker's own profile plus the calls Chromium's sandbox makes, so it never needs --no-sandbox or extra capabilities.
set -euo pipefail
cd "$(dirname "$0")"
curl -fsSL https://raw.githubusercontent.com/moby/moby/v28.0.0/profiles/seccomp/default.json \
  | jq '.syscalls += [{names: ["clone", "unshare", "setns", "chroot"], action: "SCMP_ACT_ALLOW"}]' > seccomp.json
