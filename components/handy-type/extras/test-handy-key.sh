#!/bin/bash
# Tests extras/handy-key against a fake Handy in a temporary folder. It never
# touches the real Handy: the fake has its own data folder, state folder and
# a process name that does not exist.
set -u
here=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/data/logs" "$T/state"
touch "$T/data/logs/handy.log"
cat >"$T/fakehandy" <<'EOF'
#!/bin/bash
# A fake Handy: it writes the log lines that handy-key reads.
L=$HANDY_DATA/logs/handy.log
stamp() { echo "[$(date -u +%F)][$(date -u +%T)][fake][DEBUG]"; }
if [ "${1:-}" = "--start-hidden" ]; then
    sleep 0.5
    echo "$(stamp) Shortcuts initialized successfully" >>"$L"
    exit 0
fi
sleep "${FAKE_DELAY:-0}"
last=$(grep -E 'TranscribeAction::(start|stop) called' "$L" | tail -1)
if [[ $last == *start* ]]; then w=stop; else w=start; fi
echo "$(stamp) TranscribeAction::$w called for binding: fake" >>"$L"
EOF
chmod +x "$T/fakehandy"
export HANDY_BIN=$T/fakehandy HANDY_DATA=$T/data XDG_STATE_HOME=$T/state
export HANDY_PROC=nohandyproc HANDY_KEY_RESTORE_AFTER=1
S=$T/data/settings_store.json
KEY=$here/handy-key
failures=0

setup() { echo "{\"settings\":{\"overlay_style\":\"$1\",\"paste_method\":\"$2\",\"selected_model\":\"x\"}}" >"$S"; }
state() { python3 -I -c 'import json,sys; s=json.load(open(sys.argv[1]))["settings"]; print(s["overlay_style"], s["paste_method"])' "$S"; }
toggles() { grep -c 'TranscribeAction::' "$T/data/logs/handy.log"; }
check() {
  if [ "$2" = "$3" ]; then echo "ok   $1"; else
    echo "FAIL $1: expected '$3', got '$2'"
    failures=$((failures + 1))
  fi
}

echo "== demo from a mixed state applies the full demo setup"
setup live external_script
chmod 600 "$S"
"$KEY" demo
check "demo setup" "$(state)" "live none"
check "private settings stay private" "$(stat -c %a "$S")" "600"
check "daily paste method saved" "$(cat "$T/state/handy-key/daily-paste-method")" "external_script"
check "recording started" "$(toggles)" "1"

echo "== a second demo press stops, and the daily setup comes back"
sleep 0.3
"$KEY" demo
check "recording stopped" "$(toggles)" "2"
for _ in $(seq 1 30); do
  [ "$(state)" = "none external_script" ] && break
  sleep 1
done
check "daily setup restored" "$(state)" "none external_script"

echo "== Home in the daily setup starts at once"
sleep 0.3
"$KEY" daily
check "daily setup kept" "$(state)" "none external_script"
check "recording started" "$(toggles)" "3"
sleep 0.3
"$KEY" daily
check "recording stopped" "$(toggles)" "4"

echo "== a burst of three slow presses gives one toggle"
sleep 0.3
FAKE_DELAY=0.8
export FAKE_DELAY
for _ in 1 2 3; do
  "$KEY" daily &
  sleep 0.15
done
wait
check "one toggle" "$(toggles)" "5"
unset FAKE_DELAY

echo
[ "$failures" -eq 0 ] && echo "all tests passed" || echo "$failures test(s) failed"
exit "$failures"
