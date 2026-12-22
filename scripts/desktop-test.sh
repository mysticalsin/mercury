#!/usr/bin/env bash
# Runs the real desktop app on a virtual display and drives its windows. Linux only.
# Needs: xvfb openbox dbus xdotool wmctrl x11-utils, and a built interface in apps/desktop/dist.
# Usage: scripts/desktop-test.sh [name of one test]
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../apps/desktop/src-tauri"
cargo test --no-run --test desktop
exec xvfb-run -a -s "-screen 0 1920x1200x24" dbus-run-session -- \
  cargo test --test desktop -- --ignored --test-threads=1 "$@"
