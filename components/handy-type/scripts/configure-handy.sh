#!/bin/sh
# Sets Handy to type with handy-type.
#
# Handy writes its settings file while it runs, so this script stops Handy,
# makes a backup of the settings, changes them, and starts Handy again.
set -eu
settings="$HOME/.local/share/com.pais.handy/settings_store.json"
binary="$HOME/.local/bin/handy-type"
handy="${HANDY_BIN:-$(command -v handy || echo "$HOME/.local/bin/handy")}"

[ -f "$settings" ] || { echo "No Handy settings at $settings" >&2; exit 1; }
[ -x "$binary" ] || { echo "Install handy-type first: scripts/install.sh" >&2; exit 1; }

pkill -x handy || true
for _ in 1 2 3 4 5 6 7 8 9 10; do pgrep -x handy >/dev/null || break; sleep 0.5; done

backup="$settings.bak-handy-type-$(date +%Y%m%d-%H%M%S)"
cp "$settings" "$backup"
python3 -I - "$settings" "$binary" <<'EOF'
import json, sys
path, binary = sys.argv[1], sys.argv[2]
with open(path) as f:
    data = json.load(f)
s = data["settings"]
s["paste_method"] = "external_script"
s["external_script_path"] = binary
with open(path, "w") as f:
    json.dump(data, f, indent=2)
EOF

(cd "$HOME" && setsid -f "$handy" --start-hidden >/dev/null 2>&1)
echo "Handy now types with $binary. Backup: $backup"
