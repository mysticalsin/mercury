#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
umask 077
# In containers whose PID 1 never waits for orphaned Chromium or Xvfb children,
# use the installed Tini subreaper. No Docker service is involved.
for init in tini docker-init; do
  if command -v "$init" >/dev/null; then
    exec "$init" -s -- node scripts/journey/run.mjs "$@"
  fi
done
exec node scripts/journey/run.mjs "$@"
