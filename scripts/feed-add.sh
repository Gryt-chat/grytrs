#!/bin/sh
# Adds a bundle's files to a static update feed laid out as GitHub serves releases, for testing.
# Usage: scripts/feed-add.sh <bundle dir> <tag> <feed dir>, then serve the feed dir and set GRYT_RS_UPDATE_FEED.
set -eu
from=${1:?bundle dir}
tag=${2:?tag}
feed=${3:?feed dir}
mkdir -p "$feed/releases/download/$tag"
cp "$from"/* "$feed/releases/download/$tag/"
{
  echo '<?xml version="1.0" encoding="UTF-8"?>'
  echo '<feed xmlns="http://www.w3.org/2005/Atom">'
  ls -t "$feed/releases/download" | while read -r t; do
    echo "  <entry><title>$t</title><link href=\"/releases/tag/$t\"/></entry>"
  done
  echo '</feed>'
} > "$feed/releases.atom"
echo "$feed: $(ls "$feed/releases/download" | wc -l | tr -d ' ') releases"
