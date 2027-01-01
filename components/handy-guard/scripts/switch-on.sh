#!/usr/bin/env bash
# Turn the guard on for Handy:
#   1. start the handy-guard user service (port 11436 -> S1-mini on 11435),
#   2. with Handy stopped: empty Handy's loose custom-word list, and point the "custom"
#      cleanup provider at http://127.0.0.1:11436/v1,
#   3. start Handy again (hidden, as the sway config does).
# Undo everything with switch-off.sh. Do not run it while you dictate: Handy restarts (~2 s).
set -euo pipefail
S="$HOME/.local/share/com.pais.handy/settings_store.json"
systemctl --user daemon-reload
systemctl --user enable --now handy-guard.service
systemctl --user is-active --quiet handy-guard.service || { echo "handy-guard did not start"; exit 1; }

pkill -x handy || true
sleep 1
cp "$S" "$S.bak-handy-guard"
jq '.settings.custom_words = []
    | .settings.post_process_providers |= map(if .id == "custom" then .base_url = "http://127.0.0.1:11436/v1" else . end)' \
  "$S" > "$S.tmp" && jq -e . "$S.tmp" >/dev/null && mv "$S.tmp" "$S"
setsid -f "$HOME/.local/bin/handy" --start-hidden >/dev/null 2>&1 9>&-
echo "on: Handy uses handy-guard. Backup: $S.bak-handy-guard"
