#!/bin/sh
# `local-brain` inside the image. A new disk belongs to root on some hosts, so a start as root first
# gives /data to the ordinary user and then gives up root for good.
set -eu
program=/usr/local/lib/mercury/local-brain
if [ "$(id -u)" = 0 ]; then
  if [ -d /data ] && [ "$(stat -c %u /data)" != 10001 ]; then
    chown -R 10001:10001 /data
  fi
  exec setpriv --reuid=10001 --regid=10001 --clear-groups "$program" "$@"
fi
exec "$program" "$@"
