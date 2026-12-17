#!/bin/sh
# Adds one platform's files to the release, and makes the release if this platform finished first.
set -eu
dir=${1:?usage: publish-release.sh <dir>, with TAG, VERSION, PRERELEASE and GH_TOKEN set}
if ! gh release view "$TAG" >/dev/null 2>&1; then
  latest=--latest
  [ "$PRERELEASE" = true ] && latest=--prerelease
  # Another platform may make it at the same moment; then theirs is the one to add to.
  gh release create "$TAG" --verify-tag "$latest" --title "GrytRS $VERSION" \
    --notes "GrytRS $VERSION. Windows: GrytRS-$VERSION-win-x64-setup.exe. macOS: GrytRS-$VERSION-mac-arm64.zip. Linux: GrytRS-$VERSION-linux-x86_64.AppImage." \
    || gh release view "$TAG" >/dev/null
fi
# Manifest last: the updater skips a release without one, but rejects one whose .sig is missing.
set --
for f in "$dir"/*; do case $f in */latest-*-rs.yml) ;; *) set -- "$@" "$f" ;; esac; done
gh release upload "$TAG" --clobber "$@"
gh release upload "$TAG" --clobber "$dir"/latest-*-rs.yml
