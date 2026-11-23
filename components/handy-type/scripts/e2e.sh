#!/bin/sh
# Runs the end-to-end tests. Each test starts its own headless sway with a
# Ghostty window, so nothing appears on your screen.
# Needs: sway, ghostty, wl-copy, wl-paste.
set -eu
cd "$(dirname "$0")/.."
for tool in sway ghostty wl-copy wl-paste; do
    command -v "$tool" >/dev/null || { echo "missing: $tool" >&2; exit 1; }
done
exec cargo test --release --test e2e -- --ignored --test-threads=1 --nocapture "$@"
