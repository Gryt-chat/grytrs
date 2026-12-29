#!/bin/sh
# Packs an app the way the updater unpacks it (crates/gryt-xz). Usage: scripts/tar-xz.sh <GrytRS.app> <out.tar.xz>
set -eu
app=${1:?the app}
out=${2:?the package}
# Without the Mac's extended attributes, which would come along as ._ files and break the signature.
COPYFILE_DISABLE=1 /usr/bin/tar --no-xattrs --no-mac-metadata -C "$(dirname "$app")" -cf - "$(basename "$app")" \
  | xz --check=crc32 --arm64 --lzma2=preset=9e,dict=64MiB -c > "$out"
echo "$out"
