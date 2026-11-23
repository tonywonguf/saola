#!/bin/sh
# Builds handy-type and installs the binary to ~/.local/bin/handy-type.
set -eu
cd "$(dirname "$0")/.."
cargo build --release
mkdir -p "$HOME/.local/bin"
# Copy to a temporary name first, so that a running Handy never calls a
# half-written file.
cp target/release/handy-type "$HOME/.local/bin/.handy-type.new"
mv "$HOME/.local/bin/.handy-type.new" "$HOME/.local/bin/handy-type"
echo "Installed $HOME/.local/bin/handy-type ($("$HOME/.local/bin/handy-type" --version))"
