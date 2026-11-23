#!/usr/bin/env bash
# Undo switch-on.sh: restore Handy's settings from the backup, start Handy again, stop the
# handy-guard service.
set -euo pipefail
S="$HOME/.local/share/com.pais.handy/settings_store.json"
[ -f "$S.bak-handy-guard" ] || { echo "no backup at $S.bak-handy-guard"; exit 1; }
pkill -x handy || true
sleep 1
cp "$S.bak-handy-guard" "$S"
setsid -f "$HOME/.local/bin/handy" --start-hidden >/dev/null 2>&1 9>&-
systemctl --user disable --now handy-guard.service
echo "off: Handy settings restored (custom words back, cleanup goes straight to 11435)"
