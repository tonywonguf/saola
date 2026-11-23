#!/usr/bin/env bash
# Send two cleanup requests through a proxy on a test port (default 11437) and print the answers.
set -uo pipefail
port=${1:-11437}
ask() {
  jq -n --arg t "$1" '{model:"s1-mini", reasoning_effort:"none",
    messages:[{role:"user", content:("[Styling: semi-formal] [Structure: prose] [Context: general]\n" + $t)}]}' |
  curl -s -m 30 "http://127.0.0.1:$port/v1/chat/completions" -H 'Content-Type: application/json' -d @- |
  jq -r '.choices[0].message.content'
}
for _ in $(seq 1 20); do curl -s -m 1 "http://127.0.0.1:$port/v1/models" >/dev/null && break; sleep 0.5; done
echo "1: $(ask 'uh so make a task hive for this task and open the cloud agent view')"
echo "2: $(ask 'yeah I currently park it for now with my handy set up')"
tail -2 "$HOME/.local/state/handy-guard/requests.log"
