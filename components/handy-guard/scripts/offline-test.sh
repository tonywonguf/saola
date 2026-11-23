#!/usr/bin/env bash
# Run the guard on the saved Handy recordings (decoded by transcribe.cpp research/full-all.sh).
# Usage: offline-test.sh [MIN_P] > report.txt
set -uo pipefail
here=$(dirname "$(realpath "$0")")
cargo run --offline -q --manifest-path "$here/../Cargo.toml" -- eval "$HOME/github/transcribe.cpp/research/out" "${1:-0.97}"
