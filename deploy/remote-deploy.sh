#!/usr/bin/env bash
# Installed on the server as /opt/ferrochat/deploy.sh and run as the forced
# command of the CI deploy key (see deploy/README.md). It reads a gzipped
# ferrochat-server binary from stdin, swaps it in, restarts the service, checks
# health and rolls back if the new binary does not come up.
set -euo pipefail

DIR=/opt/ferrochat
BIN=$DIR/ferrochat-server
SERVICE=ferrochat-server
URL=http://127.0.0.1:7878/

tmp=$(mktemp "$DIR/.upload.XXXXXX")
trap 'rm -f "$tmp"' EXIT

gunzip -c > "$tmp"
size=$(stat -c %s "$tmp")
if [ "$size" -lt 1000000 ]; then
  echo "upload too small ($size bytes), aborting" >&2
  exit 1
fi
chmod 755 "$tmp"
head -c 4 "$tmp" | grep -q $'\x7fELF' || { echo "not an ELF binary" >&2; exit 1; }

[ -f "$BIN" ] && cp -p "$BIN" "$BIN.prev"
mv "$tmp" "$BIN"
sudo systemctl restart "$SERVICE"

for _ in $(seq 1 20); do
  if curl -fsS -m 2 "$URL" >/dev/null 2>&1; then
    echo "deployed: $(sha256sum "$BIN" | cut -c1-12) — $(curl -fsS -m 2 "$URL")"
    exit 0
  fi
  sleep 1
done

echo "health check failed, rolling back" >&2
sudo journalctl -u "$SERVICE" -n 30 --no-pager >&2 || true
if [ -f "$BIN.prev" ]; then
  mv "$BIN.prev" "$BIN"
  sudo systemctl restart "$SERVICE"
fi
exit 1
