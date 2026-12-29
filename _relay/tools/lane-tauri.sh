#!/bin/sh
# lane-tauri.sh <worktree> <command...>: like lane.sh, inside apps/desktop/src-tauri.
S=/private/tmp/claude-501/s/562919185423/scratchpad; w=$1; shift
exec $S/lane.sh "$w" sh -c 'cd apps/desktop/src-tauri && CARGO_TARGET_DIR="$CARGO_TARGET_DIR/tauri" exec "$@"' sh "$@"
