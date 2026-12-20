#!/usr/bin/env bash
# Double-click in Finder on macOS to build, install, and launch Mercury.app
set -euo pipefail
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
exec "$ROOT_DIR/scripts/mac-open.sh" "$@"
