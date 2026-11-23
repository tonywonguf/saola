#!/bin/bash
# Makes a demo video of handy-live in a private headless sway.
#
# usage: live/demo/make-demo.sh WAV OUT.mp4
#
# The script plays WAV into handy-live as the microphone, takes frames with
# grim at 30 frames per second, and joins them with the audio into OUT.mp4.
# The camera zooms in when the first words appear, and zooms out after the
# cleanup. The zoom times come from the timing log of handy-live.
#
# Needs: sway, grim, ffmpeg, and an installed handy-live.
set -eu
WAV=$(realpath "$1")
OUT=$(realpath -m "$2")
W=1280 H=720 FPS=30
D=$(mktemp -d)
trap 'kill "${SWAY:-0}" 2>/dev/null; rm -rf "$D"' EXIT

# 1. A private headless sway with a plain background.
printf 'exec printenv WAYLAND_DISPLAY > %s/wd\noutput * bg #2e4a5f solid_color mode %dx%d\n' "$D" "$W" "$H" >"$D/config"
env -u WAYLAND_DISPLAY -u SWAYSOCK -u I3SOCK WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 \
  WLR_RENDERER=pixman sway -c "$D/config" >"$D/sway.log" 2>&1 &
SWAY=$!
for _ in $(seq 1 50); do
  [ -s "$D/wd" ] && break
  sleep 0.1
done
WD=$(cat "$D/wd")
if [ -z "$WD" ] || [ "$WD" = "${WAYLAND_DISPLAY:-wayland-1}" ]; then
  echo "refusing to record: no private test display" >&2
  exit 1
fi
RT=$D/run
mkdir -m 700 "$RT"
ln -s "$XDG_RUNTIME_DIR/$WD" "$RT/$WD"
STATE=$D/state

# 2. Start handy-live and take frames until it closes.
mkdir "$D/frames"
T0=$(date +%s.%N)
# With a WAV file, the end of the audio starts the cleanup. No stop press
# is necessary: a press after that point closes the window.
WAYLAND_DISPLAY=$WD XDG_RUNTIME_DIR=$RT XDG_STATE_HOME=$STATE HANDY_LIVE_HOLD=3 \
  "$HOME/.local/bin/handy-live" --wav "$WAV" &
APP=$!
n=0
: >"$D/frames.txt"
while kill -0 "$APP" 2>/dev/null; do
  now=$(date +%s.%N)
  n=$((n + 1))
  f=$D/frames/$(printf '%06d' "$n").ppm
  WAYLAND_DISPLAY=$WD grim -t ppm "$f" 2>/dev/null && echo "$f $now" >>"$D/frames.txt"
  sleep "$(python3 -c "print(max(0, $now + 1/$FPS - $(date +%s.%N)))")"
done

# 3. Times of the events, in seconds after T0.
ev() { awk -v n="$1" -v t0="$T0" '$0 ~ n {print $1 - t0; exit}' "$STATE/handy-live/timing.log"; }
AUDIO=$(ev "audio started")
SPEECH=$(ev "first partial")
SHOWN=$(ev "cleanup shown")
END=$(awk -v t0="$T0" 'END {print $2 - t0}' "$D/frames.txt")
echo "events: audio $AUDIO s, first words $SPEECH s, cleanup $SHOWN s, end $END s"

# 4. Frames with their real durations, then a constant frame rate.
python3 - "$D/frames.txt" "$D/concat.txt" <<'EOF'
import sys
rows = [l.split() for l in open(sys.argv[1])]
with open(sys.argv[2], "w") as out:
    for (f, t), (_, t2) in zip(rows, rows[1:] + [rows[-1]]):
        out.write(f"file '{f}'\nduration {max(float(t2) - float(t), 1 / 30):.4f}\n")
    out.write(f"file '{rows[-1][0]}'\n")
EOF
# Zoom: 1.0 before the first words, an ease to Z over 0.8 s, hold, and an
# ease back to 1.0 over 0.8 s, 4 s after the cleanup shows.
Z=1.32
IN=$SPEECH
OUTT=$(python3 -c "print($SHOWN + 4)")
ZE="if(lt(it,$IN),1,if(lt(it,$IN+0.8),1+($Z-1)*(1-cos(PI*(it-$IN)/0.8))/2,if(lt(it,$OUTT),$Z,if(lt(it,$OUTT+0.8),$Z-($Z-1)*(1-cos(PI*(it-$OUTT)/0.8))/2,1))))"
ffmpeg -hide_banner -loglevel error -y \
  -f concat -safe 0 -i "$D/concat.txt" \
  -i "$WAV" \
  -filter_complex "[0:v]fps=$FPS,scale=$((W * 2)):$((H * 2)):flags=lanczos,zoompan=z='$ZE':x='iw/2-iw/zoom/2':y='ih/2-ih/zoom/2':d=1:s=${W}x${H}:fps=$FPS,format=yuv420p[v];[1:a]adelay=$(python3 -c "print(int($AUDIO * 1000))"):all=1,apad[a]" \
  -map "[v]" -map "[a]" -shortest -c:v libx264 -preset slow -crf 18 -c:a aac -b:a 128k -movflags +faststart "$OUT"
echo "wrote $OUT ($(ffprobe -v error -show_entries format=duration -of csv=p=0 "$OUT") s)"
