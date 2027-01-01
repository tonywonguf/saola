#!/bin/bash
# saola step 0: installs the full dictation system in one command.
#
# usage: ./install.sh [--dry-run] [--no-sway] [--no-handy] [--uninstall]
#
#   --dry-run    Prints each step and changes nothing.
#   --no-sway    Does not add the key bindings to the sway configuration.
#   --no-handy   Does not change the Handy settings.
#   --uninstall  Stops and removes the saola services, binaries and sway
#                lines. It keeps the models, the dictation archive and Handy.
#
# A step that is already done is skipped, so you can do this script again.
# Each changed configuration file gets a backup with the suffix .bak-saola-DATE.
set -euo pipefail
cd "$(dirname "$0")"
ROOT=$PWD
DRY=0 SWAY=1 HANDY=1 UNINSTALL=0
for a in "$@"; do
  case "$a" in
    --dry-run) DRY=1 ;;
    --no-sway) SWAY=0 ;;
    --no-handy) HANDY=0 ;;
    --uninstall) UNINSTALL=1 ;;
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

BIN=$HOME/.local/bin
UNITS=$HOME/.config/systemd/user
MODELS=${SAOLA_MODELS:-$HOME/.local/share/saola/models}
HANDY_SETTINGS=$HOME/.local/share/com.pais.handy/settings_store.json
SWAY_CFG=${SWAY_CONFIG:-$HOME/.config/sway/config}
SWAY_SNIPPET=$HOME/.config/sway/saola.conf
LIVE_ENV=${XDG_CONFIG_HOME:-$HOME/.config}/handy-live/env
LIVE_URL='export HANDY_LIVE_CLEANUP_URL=http://127.0.0.1:11436/v1/chat/completions'
STAMP=$(date +%Y%m%d-%H%M%S)
UNIT_FILES=(ollama-handy.service handy-guard.service s1-mini-keepwarm.service
  s1-mini-keepwarm.timer handy-sweep.service handy-sweep.path)
ENABLE=(ollama-handy.service handy-guard.service s1-mini-keepwarm.timer handy-sweep.path)
# The Hugging Face cache layout that Handy reads for its Parakeet model.
HF_DIR=$HOME/.cache/huggingface/hub/models--handy-computer--parakeet-tdt-0.6b-v2-gguf
HF_REV=07cee0616125a08ef619729bb47f40ef747e4bc4
PARAKEET=parakeet-tdt-0.6b-v2-Q8_0.gguf
STREAMING=sherpa-onnx-nemo-streaming-fast-conformer-transducer-en-80ms-int8
OLLAMA_PORT=127.0.0.1:11435

step() { printf '\n== %s\n' "$1"; }
do_() { if [ "$DRY" = 1 ]; then echo "  would run: $*"; else "$@"; fi; }
backup() { if [ -f "$1" ]; then do_ cp "$1" "$1.bak-saola-$STAMP"; fi; }
have_s1() { OLLAMA_HOST=$OLLAMA_PORT ollama list 2>/dev/null | grep -q '^s1-mini'; }

if [ "$UNINSTALL" = 1 ]; then
  step "Uninstall"
  do_ systemctl --user disable --now "${ENABLE[@]}" || true
  for u in "${UNIT_FILES[@]}"; do
    if [ -f "$UNITS/$u" ]; then do_ rm "$UNITS/$u"; fi
  done
  do_ systemctl --user daemon-reload
  for b in handy-type handy-key handy-live handy-guard handy-glow handy-sweep \
    s1-mini-keepwarm saola-configure-handy; do
    if [ -e "$BIN/$b" ]; then do_ rm "$BIN/$b"; fi
  done
  if grep -q 'include .*saola.conf' "$SWAY_CFG" 2>/dev/null; then
    backup "$SWAY_CFG"
    do_ sed -i '/# saola dictation/d;/include .*saola.conf/d' "$SWAY_CFG"
  fi
  if grep -qxF "$LIVE_URL" "$LIVE_ENV" 2>/dev/null; then
    backup "$LIVE_ENV"
    do_ sed -i --follow-symlinks "\\|^$LIVE_URL\$|d" "$LIVE_ENV"
  fi
  echo "  Kept: $MODELS, the dictation archive, Handy and the backups."
  exit 0
fi

step "1. Requirements"
missing=()
for tool in cargo python3 curl sha256sum ollama systemctl pw-record sway; do
  command -v "$tool" >/dev/null || missing+=("$tool")
done
command -v uv >/dev/null || [ -x "$BIN/uv" ] || missing+=(uv)
pkg-config --exists gtk-layer-shell-0 2>/dev/null || missing+=(gtk-layer-shell)
command -v handy >/dev/null || [ -x "$BIN/handy" ] || missing+=("Handy from https://handy.computer")
if [ ${#missing[@]} -gt 0 ]; then
  echo "  missing: ${missing[*]}"
  echo "  Install them, then do this script again."
  [ "$DRY" = 1 ] || exit 1
else
  echo "  all tools found"
fi

step "2. Models (about 1.3 GB)"
if [ "$DRY" = 1 ]; then scripts/fetch-models.sh --dry-run; else scripts/fetch-models.sh; fi

step "3. handy-guard and handy-glow (Rust)"
for c in handy-guard handy-glow; do
  if [ "$DRY" = 1 ]; then
    echo "  would build components/$c and install $BIN/$c"
  else
    (cd "components/$c" && cargo build --release --quiet)
    mkdir -p "$BIN"
    cp "components/$c/target/release/$c" "$BIN/.$c.new"
    mv "$BIN/.$c.new" "$BIN/$c"
    echo "  installed $BIN/$c"
  fi
done

step "4. handy-type, handy-key and handy-live"
LIVE_MODELS=$HOME/.local/share/handy-live/models
if [ ! -e "$LIVE_MODELS/$STREAMING" ]; then
  do_ mkdir -p "$LIVE_MODELS"
  do_ ln -s "$MODELS/$STREAMING" "$LIVE_MODELS/$STREAMING"
fi
if [ "$DRY" = 1 ]; then
  components/handy-type/scripts/setup.sh --no-handy --dry-run | sed 's/^/  /' || true
else
  components/handy-type/scripts/setup.sh --no-handy
fi
# handy-live asks port 11434 by default. saola has no server there, so another
# user of the computer could take that port. Use handy-guard.
if [ -n "${HANDY_LIVE_CLEANUP_URL:-}${HANDY_LIVE_CLEANUP_MODEL:-}" ]; then
  echo "  this session already has a cleanup address or model for handy-live"
elif grep -qE '^[^#]*HANDY_LIVE_CLEANUP_(URL|MODEL)=' "$LIVE_ENV" 2>/dev/null; then
  echo "  $LIVE_ENV already has a cleanup address or model"
elif [ "$DRY" = 1 ]; then
  echo "  would set the cleanup address of handy-live in $LIVE_ENV"
else
  mkdir -p "$(dirname "$LIVE_ENV")"
  backup "$LIVE_ENV"
  # A last line with no line end must not run into the new line.
  if [ -n "$(tail -c1 "$LIVE_ENV" 2>/dev/null)" ]; then echo >>"$LIVE_ENV"; fi
  printf '%s\n' "$LIVE_URL" >>"$LIVE_ENV"
  echo "  handy-live uses handy-guard for the cleanup ($LIVE_ENV)"
fi

step "5. handy-sweep and the helper scripts"
do_ mkdir -p "$BIN"
do_ ln -sf "$ROOT/components/handy-sweep/handy-sweep" "$BIN/handy-sweep"
do_ install -m 755 system/bin/s1-mini-keepwarm system/bin/saola-configure-handy "$BIN/"

step "6. User services"
OLLAMA_BIN=$(command -v ollama || echo /usr/bin/ollama)
for u in "${UNIT_FILES[@]}"; do
  if [ "$DRY" = 1 ]; then
    echo "  would install $UNITS/$u"
    continue
  fi
  mkdir -p "$UNITS"
  new=$(sed "s|%h/.local/bin/ollama|$OLLAMA_BIN|" "system/systemd/$u")
  if [ -f "$UNITS/$u" ] && [ "$new" = "$(cat "$UNITS/$u")" ]; then continue; fi
  backup "$UNITS/$u"
  printf '%s\n' "$new" >"$UNITS/$u"
  echo "  installed $UNITS/$u"
done
do_ systemctl --user daemon-reload
do_ systemctl --user enable --now "${ENABLE[@]}"

step "7. S1-mini in the Ollama server on port 11435"
if have_s1; then
  echo "  already there"
elif [ "$DRY" = 1 ]; then
  echo "  would make the s1-mini model from $MODELS/s1-mini-q4_k_m.gguf"
else
  mf=$(mktemp)
  sed "s|^FROM .*|FROM $MODELS/s1-mini-q4_k_m.gguf|" system/ollama/Modelfile.s1-mini >"$mf"
  for _ in $(seq 20); do
    curl -sf -o /dev/null "http://$OLLAMA_PORT/" && break
    sleep 0.5
  done
  OLLAMA_HOST=$OLLAMA_PORT ollama create s1-mini -f "$mf"
  rm -f "$mf"
fi

step "8. Parakeet model for Handy"
SNAP=$HF_DIR/snapshots/$HF_REV
if [ -e "$SNAP/$PARAKEET" ]; then
  echo "  already in the Hugging Face cache"
else
  do_ mkdir -p "$SNAP" "$HF_DIR/refs"
  do_ ln -s "$MODELS/$PARAKEET" "$SNAP/$PARAKEET"
  if [ "$DRY" = 0 ]; then echo "$HF_REV" >"$HF_DIR/refs/main"; fi
fi

step "9. Handy settings"
if [ "$HANDY" = 0 ]; then
  echo "  skipped (--no-handy)"
elif [ ! -f "$HANDY_SETTINGS" ]; then
  echo "  Handy has no settings yet. Start Handy one time, then do this script again."
elif system/bin/saola-configure-handy "$HANDY_SETTINGS" "$BIN/handy-type" --dry-run |
  grep -q 'already correct'; then
  echo "  already correct"
elif [ "$DRY" = 1 ]; then
  echo "  would stop Handy, back up its settings, change them and start Handy"
else
  pkill -x handy || true
  for _ in $(seq 10); do
    pgrep -x handy >/dev/null || break
    sleep 0.5
  done
  backup "$HANDY_SETTINGS"
  system/bin/saola-configure-handy "$HANDY_SETTINGS" "$BIN/handy-type"
  (cd "$HOME" && setsid -f "$(command -v handy || echo "$BIN/handy")" --start-hidden >/dev/null 2>&1)
fi

step "10. Sway keys"
if [ "$SWAY" = 0 ]; then
  echo "  skipped (--no-sway). The lines are in system/sway/saola.conf."
elif grep -q 'handy-key daily' "$SWAY_CFG" 2>/dev/null; then
  echo "  $SWAY_CFG already has the dictation keys"
elif [ "$DRY" = 1 ]; then
  echo "  would copy system/sway/saola.conf to $SWAY_SNIPPET, include it, validate and reload sway"
else
  cp system/sway/saola.conf "$SWAY_SNIPPET"
  backup "$SWAY_CFG"
  printf '\n# saola dictation\ninclude %s\n' "$SWAY_SNIPPET" >>"$SWAY_CFG"
  if sway -C -c "$SWAY_CFG" >/dev/null 2>&1; then
    swaymsg reload >/dev/null && echo "  added and reloaded"
  else
    cp "$SWAY_CFG.bak-saola-$STAMP" "$SWAY_CFG"
    echo "  the new sway configuration did not validate, so the old one is back" >&2
    exit 1
  fi
fi

step "Done"
echo "  Home: dictation with cleanup. Shift+Home: raw dictation. Page Up: live caption demo."
echo "  handy-sweep makes a report at 10, 50, 100, 200, 400 ... dictations. See: handy-sweep status"
