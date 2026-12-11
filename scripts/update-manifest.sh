#!/bin/sh
# Writes latest-mac-rs.yml for a GrytRS zip, in electron-builder's shape, to go beside the zip on the
# Gryt-chat/grytrs release. Usage: scripts/update-manifest.sh <zip> <version> > latest-mac-rs.yml
set -eu
zip=${1:?zip}
version=${2:?version}
name=$(basename "$zip")
sha=$(shasum -a 512 "$zip" | cut -d' ' -f1 | xxd -r -p | base64)
size=$(stat -f %z "$zip")
printf 'version: %s\nfiles:\n  - url: %s\n    sha512: %s\n    size: %s\npath: %s\nsha512: %s\nreleaseDate: '"'"'%s'"'"'\n' \
  "$version" "$name" "$sha" "$size" "$name" "$sha" "$(date -u +%Y-%m-%dT%H:%M:%S.000Z)"
