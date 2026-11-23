#!/bin/sh
# Installs handy-live to ~/.local/share/handy-live/app and the command
# ~/.local/bin/handy-live. The speech models must be in
# ~/.local/share/handy-live/models (see README.md).
set -eu
src=$(cd "$(dirname "$0")" && pwd)
dst=$HOME/.local/share/handy-live/app
mkdir -p "$dst" "$HOME/.local/bin"
cp -r "$src/handy_live" "$src/pyproject.toml" "$dst/"
(cd "$dst" && "${UV:-$HOME/.local/bin/uv}" sync -q --no-dev --python 3.12)
cat >"$HOME/.local/bin/handy-live" <<EOF
#!/bin/sh
# Starts the handy-live demo, or stops it if it runs.
mkdir -p "\$HOME/.local/state/handy-live"
# Optional settings, for example HANDY_LIVE_CLEANUP_URL or HANDY_LIVE_MODEL.
# One "export NAME=value" line for each setting.
cfg="\${XDG_CONFIG_HOME:-\$HOME/.config}/handy-live/env"
if [ -f "\$cfg" ]; then . "\$cfg"; fi
exec /usr/bin/python3 "$dst/handy_live/app.py" toggle "\$@" 2>>"\$HOME/.local/state/handy-live/app.log"
EOF
chmod +x "$HOME/.local/bin/handy-live"
echo "Installed $HOME/.local/bin/handy-live"
