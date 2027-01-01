#!/usr/bin/env bash
# Turn the guard on for Handy:
#   1. start the handy-guard user service (port 11436 -> S1-mini on 11435),
#   2. with Handy stopped: empty Handy's loose custom-word list, and point the "custom"
#      cleanup provider at http://127.0.0.1:11436/v1,
#   3. start Handy again (hidden, as the sway config does).
# A later run changes only the address and keeps the backup of the first run.
# Undo everything with switch-off.sh. Do not run it while you dictate: Handy restarts (~2 s).
set -euo pipefail
S="$HOME/.local/share/com.pais.handy/settings_store.json"
B="$S.bak-handy-guard"
jq -e '.settings.post_process_providers | any(.id == "custom")' "$S" >/dev/null ||
  { echo "nothing changed: jq is missing, or it finds no \"custom\" provider in $S"; exit 1; }
systemctl --user daemon-reload
systemctl --user enable --now handy-guard.service
systemctl --user is-active --quiet handy-guard.service || { echo "handy-guard did not start"; exit 1; }

pkill -x handy || true
sleep 1
on=$(jq '.settings.post_process_providers | any(.id == "custom" and (.base_url // "" | contains(":11436")))' "$S")
change='.settings.post_process_providers |= map(if .id == "custom" then .base_url = "http://127.0.0.1:11436/v1" else . end)'
# The settings can hold API keys. The backup and the new file get the mode of the old one.
rm -f "$B.tmp" "$S.tmp"
if [ ! -f "$B" ] || [ "$on" = false ]; then
  cp -p "$S" "$B.tmp"
  mv "$B.tmp" "$B"
  change=".settings.custom_words = [] | $change"
fi
cp -p "$S" "$S.tmp"
jq "$change" "$S" > "$S.tmp"
jq -e . "$S.tmp" >/dev/null
mv "$S.tmp" "$S"
setsid -f "$HOME/.local/bin/handy" --start-hidden >/dev/null 2>&1 9>&-
echo "on: Handy uses handy-guard. Backup: $B"
