#!/usr/bin/env bash
# Start the handy-guard proxy as a user service (it does not change Handy's settings).
set -euo pipefail
systemctl --user daemon-reload
systemctl --user enable --now handy-guard.service
sleep 1
systemctl --user is-active handy-guard.service
