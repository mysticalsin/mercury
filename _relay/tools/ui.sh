#!/bin/sh
# ui.sh <worktree> [test files]: type check and interface tests, three worktrees at a time.
S=/private/tmp/claude-501/s/562919185423/scratchpad
if [ "$1" != "--held" ]; then
  while :; do
    for n in 1 2 3; do
      /usr/bin/lockf -k -s -t 0 "$S/ui$n.lock" "$0" --held "$@"; code=$?
      [ $code -ne 75 ] && exit $code
    done
    sleep 2
  done
fi
shift; w=$1; shift
cd /Users/tony/dev/mercury-wt/target/swarm/$w/apps/desktop || exit 2
[ -e node_modules ] || ln -s /Users/tony/dev/mercury-wt/apps/desktop/node_modules node_modules
o=$(mktemp "${TMPDIR:-/tmp}/ui.XXXXXX") || o="$S/ui-$w-$$.log"; node_modules/.bin/tsc --noEmit > "$o" 2>&1; t=$?
/usr/bin/grep -v 'trust settings' "$o" | head -30; echo "types exit $t"
node_modules/.bin/vitest run --maxWorkers=3 "$@" > "$o" 2>&1; v=$?
/usr/bin/grep -vE 'trust settings|Not implemented: HTMLCanvas' "$o" | /usr/bin/grep -E '^ *(×|FAIL|❯)|Error:|expected|received|Test Files|^ +Tests' | head -60 | cut -c1-240
echo "interface tests exit $v (full output: $o)"
[ $t -eq 0 ] && [ $v -eq 0 ]
