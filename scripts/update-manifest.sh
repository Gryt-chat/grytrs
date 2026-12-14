#!/bin/sh
# Writes latest-<mac|win>-rs.yml and its .sig beside a GrytRS zip, signed with a key the app trusts.
# Usage: scripts/update-manifest.sh <zip> <version> <mac|win> <key file> <out dir>
set -eu
exec cargo run -q -p gryt-core --example update_release -- manifest "$@"
