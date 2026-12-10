#!/bin/sh
set -eu
read -r endpoint < fake-endpoint
printf '%s' "$OPENCODE_CONFIG_CONTENT" > "$TMPDIR/gateway.json"
printf '%s\n' "$HOME" > "$TMPDIR/store"
printf 'started\n' >> "$HOME/fixture-entry"
printf 'server listening on %s\n' "$endpoint"
exec /bin/sleep 60
