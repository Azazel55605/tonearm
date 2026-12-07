#!/bin/sh
# Runs tonearm-server as an unprivileged user.
#
# - Started as root (the default): creates a user with PUID/PGID, makes sure
#   /config is writable by it, then drops privileges with su-exec.
# - Started as a non-root user (`user:` in compose, `--user` on the CLI):
#   runs directly; /config must already be writable by that user.
set -eu

config_dir="${TONEARM_CONFIG_DIR:-/config}"

if [ "$(id -u)" != "0" ]; then
  exec "$@"
fi

PUID="${PUID:-1000}"
PGID="${PGID:-1000}"

case "$PUID$PGID" in
  *[!0-9]*) echo "PUID and PGID must be numbers (got PUID=$PUID PGID=$PGID)" >&2; exit 1 ;;
esac
if [ "$PUID" = "0" ]; then
  echo "Refusing to run as root (PUID=0). Set PUID to an unprivileged user id." >&2
  exit 1
fi

group="$(getent group "$PGID" | cut -d: -f1 || true)"
if [ -z "$group" ]; then
  group=tonearm
  addgroup -g "$PGID" "$group"
fi
user="$(getent passwd "$PUID" | cut -d: -f1 || true)"
if [ -z "$user" ]; then
  user=tonearm
  adduser -D -H -s /sbin/nologin -u "$PUID" -G "$group" "$user"
fi

mkdir -p "$config_dir"
# Only touch ownership when it is wrong, so large config dirs start fast.
if [ "$(stat -c %u:%g "$config_dir")" != "$PUID:$PGID" ]; then
  chown -R "$PUID:$PGID" "$config_dir"
fi

exec su-exec "$PUID:$PGID" "$@"
