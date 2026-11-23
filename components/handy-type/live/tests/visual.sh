#!/bin/bash
# Visual test for handy-live in a private headless sway (no screen, no
# input devices). It never uses the shared swaytest session, and it refuses
# to run on the display of the real desktop.
#
# usage: tests/visual.sh WAV STOP_AFTER_S [SHOT_S ...]
#   Plays WAV as the microphone, takes a screenshot at each SHOT_S (seconds
#   after the start), sends the stop press at STOP_AFTER_S, and prints the
#   screenshot paths. Shots after the stop show the cleanup.
set -u
WAV=$1
STOP=$2
shift 2
REAL=${WAYLAND_DISPLAY:-wayland-1}
D=$(mktemp -d)
OUT=${HANDY_LIVE_SHOTS:-$HOME/.cache/snap}
mkdir -p "$OUT"
printf 'exec printenv WAYLAND_DISPLAY > %s/wd\noutput * bg #3b6e8f solid_color\n' "$D" >"$D/config"
env -u WAYLAND_DISPLAY -u SWAYSOCK -u I3SOCK WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 \
  WLR_RENDERER=pixman sway -c "$D/config" >"$D/sway.log" 2>&1 &
SWAY=$!
cleanup() {
  kill "$SWAY" 2>/dev/null
  wait "$SWAY" 2>/dev/null
  rm -rf "$D"
}
trap cleanup EXIT
for _ in $(seq 1 50); do
  [ -s "$D/wd" ] && break
  sleep 0.1
done
WD=$(cat "$D/wd" 2>/dev/null)
if [ -z "$WD" ] || [ "$WD" = "$REAL" ] || [ ! -S "$XDG_RUNTIME_DIR/$WD" ]; then
  echo "refusing to run: test display '$WD' is missing or is the real display '$REAL'" >&2
  exit 1
fi
export WAYLAND_DISPLAY=$WD HANDY_LIVE_HOLD=${HANDY_LIVE_HOLD:-2}
# A private pid file, so that this test never signals a demo on the desktop.
RT=$D/run
mkdir -m 700 "$RT"
ln -s "$XDG_RUNTIME_DIR/$WD" "$RT/$WD"
export XDG_RUNTIME_DIR=$RT
t0=$(date +%s.%N)
at() { sleep "$(python3 -c "import sys; print(max(0, $t0 + float(sys.argv[1]) - $(date +%s.%N)))" "$1")"; }
"$HOME/.local/bin/handy-live" --wav "$WAV" &
APP=$!
events=$({
  for s in "$@"; do echo "$s shot"; done
  echo "$STOP stop"
} | sort -n)
while read -r t what; do
  at "$t"
  if [ "$what" = stop ]; then
    "$HOME/.local/bin/handy-live"
    echo "t=$t stop press"
  else
    f=$OUT/handy-live-$(date +%H%M%S)-$t.png
    grim "$f" && echo "t=$t $f"
  fi
done <<<"$events"
wait "$APP"
echo "app exited"
