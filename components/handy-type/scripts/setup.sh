#!/bin/bash
# Step 0: installs and sets up all of handy-type in one command.
#
# usage: scripts/setup.sh [--sway] [--no-handy] [--dry-run]
#
#   (no option)  Installs handy-type, handy-key and handy-live, downloads the
#                live caption model, and sets Handy to type with handy-type.
#   --sway       Also adds the key bindings to ~/.config/sway/config (after a
#                backup and a validation), and reloads sway.
#   --no-handy   Does not change the Handy settings and does not restart Handy.
#   --dry-run    Prints the steps and changes nothing.
#
# A step that is already done is skipped, so the script is safe to do again.
set -eu
cd "$(dirname "$0")/.."
SWAY=0 HANDY=1 DRY=0
for a in "$@"; do
  case "$a" in
    --sway) SWAY=1 ;;
    --no-handy) HANDY=0 ;;
    --dry-run) DRY=1 ;;
    -h | --help)
      sed -n '2,13p' "$0"
      exit 0
      ;;
    *)
      echo "unknown option $a" >&2
      exit 2
      ;;
  esac
done

MODEL=sherpa-onnx-nemo-streaming-fast-conformer-transducer-en-80ms-int8
MODELS=$HOME/.local/share/handy-live/models
URL=https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/$MODEL.tar.bz2
MODEL_SHA256=7bd33a914e93370a1ba9c2066d9e841bdcad8613fa2a00537c1ae15d851a14d8
SWAY_CFG=$HOME/.config/sway/config
BINDINGS='# handy-type: dictation keys
bindsym --no-repeat Home exec ~/.local/bin/handy-key daily
bindsym --no-repeat Shift+Home exec ~/.local/bin/handy-key daily --raw
bindsym --no-repeat Prior exec ~/.local/bin/handy-live'

step() { printf '\n== %s\n' "$1"; }
do_() { if [ "$DRY" = 1 ]; then echo "  would run: $*"; else "$@"; fi; }

step "1. Requirements"
missing=()
for tool in cargo sway wl-copy pw-record curl python3; do
  command -v "$tool" >/dev/null || missing+=("$tool")
done
command -v uv >/dev/null || [ -x "$HOME/.local/bin/uv" ] || missing+=(uv)
if [ ${#missing[@]} -gt 0 ]; then
  echo "  missing: ${missing[*]}. Install them, then do this script again." >&2
  exit 1
fi
echo "  all tools found"

step "2. handy-type (the Rust typer)"
do_ scripts/install.sh

step "3. handy-key (the Home and Shift+Home keys)"
do_ install -m 755 extras/handy-key "$HOME/.local/bin/handy-key"

step "4. The live caption model ($MODEL, 132 MB)"
if [ -d "$MODELS/$MODEL" ]; then
  echo "  already downloaded"
else
  do_ mkdir -p "$MODELS"
  if [ "$DRY" = 1 ]; then
    echo "  would download $URL"
  else
    # Download to a file first. Extract it only if the SHA-256 value is correct.
    part="$MODELS/.$MODEL.tar.bz2.part"
    curl -sSfL -o "$part" "$URL"
    if [ "$(sha256sum "$part" | cut -d' ' -f1)" != "$MODEL_SHA256" ]; then
      rm -f "$part"
      echo "  The SHA-256 value of the model is not correct. The file is erased." >&2
      exit 1
    fi
    tar xjf "$part" -C "$MODELS"
    rm -f "$part"
  fi
fi

step "5. handy-live (the Page Up caption demo)"
do_ live/install.sh

step "6. Handy settings"
if [ "$HANDY" = 0 ]; then
  echo "  skipped (--no-handy)"
elif [ ! -f "$HOME/.local/share/com.pais.handy/settings_store.json" ]; then
  echo "  Handy is not set up yet. Start Handy one time, then do: scripts/configure-handy.sh"
else
  do_ scripts/configure-handy.sh
fi

step "7. Sway keys"
if grep -q 'handy-key daily' "$SWAY_CFG" 2>/dev/null && grep -q 'handy-live' "$SWAY_CFG"; then
  echo "  already in $SWAY_CFG"
elif [ "$SWAY" = 0 ]; then
  echo "  add these lines to $SWAY_CFG (or do this script again with --sway):"
  while IFS= read -r line; do echo "    $line"; done <<<"$BINDINGS"
elif [ "$DRY" = 1 ]; then
  echo "  would back up $SWAY_CFG, add the key lines, validate, and reload sway"
else
  backup=$SWAY_CFG.bak-handy-type-$(date +%Y%m%d-%H%M%S)
  cp "$SWAY_CFG" "$backup"
  printf '\n%s\n' "$BINDINGS" >>"$SWAY_CFG"
  if sway -C -c "$SWAY_CFG" >/dev/null 2>&1; then
    swaymsg reload >/dev/null && echo "  added and reloaded (backup: $backup)"
  else
    cp "$backup" "$SWAY_CFG"
    echo "  the new configuration did not validate, so the old one is back" >&2
    exit 1
  fi
fi

step "Done"
echo "  Home: dictation. Shift+Home: dictation with no cleanup. Page Up: live caption demo."
echo "  The cleanup needs S1-mini in Ollama. See 'Models' in README.md."
