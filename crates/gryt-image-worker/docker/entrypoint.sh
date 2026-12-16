#!/bin/sh
set -eu

# The Node worker's entrypoint, with this worker's binary in the image jail instead of node.
if [ "$(id -u)" = 0 ]; then
  socket="${FFJAIL_SOCKET:-/run/gryt-ff/ffjail.sock}"
  if ! env -i /usr/local/bin/ffjail serve "$socket" /opt/gryt-ff/jail /ffmpeg 1002 1002 1001; then
    echo "The ffmpeg jail did not start, so videos get no poster" >&2
  fi
  image_socket="${IMAGEJAIL_SOCKET:-/run/gryt-ff/imagejail.sock}"
  if ! env -i /usr/local/bin/ffjail serve "$image_socket" /opt/gryt-image/jail /gryt-image-worker 1002 1002 1001; then
    echo "The image jail did not start, so the server refuses picture uploads" >&2
  fi
  exec setpriv --reuid=gryt --regid=gryt --clear-groups --no-new-privs -- "$@"
fi

echo "Not started as root, so the jails are off: the server refuses picture uploads and videos get no poster" >&2
exec "$@"
