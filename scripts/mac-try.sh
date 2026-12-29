#!/usr/bin/env bash
# Starts a built Mercury.app as a test copy, with a notes folder and a state folder of its own.
#
#   ./scripts/mac-try.sh [folder]
#
# folder   Where the test notes and state live. Give the same one again to find them again. Left out, a new one is made.
# APP      The app to start. Default /Applications/Mercury.app
#
# Ctrl-C, or closing this terminal, stops the copy this script started and nothing else.

set -euo pipefail

APP="${APP:-/Applications/Mercury.app}"
BIN="$APP/Contents/MacOS/mercury-desktop"
fail() { echo "mac-try: $*" >&2; exit 1; }

[ -x "$BIN" ] || fail "no app at $APP. Build and install it with ./scripts/mac-open.sh, or set APP."
# An older build does not know 'paths' and would open the app instead.
grep -qa 'mercury-paths-v1' "$BIN" || fail "$APP is too old for this script. Build it again."

if [ $# -gt 0 ]; then
  mkdir -p "$1"
  ROOT="$(cd "$1" && pwd -P)"
else
  ROOT="$(mktemp -d "${TMPDIR:-/tmp}/mercury-try.XXXXXX")"
  ROOT="$(cd "$ROOT" && pwd -P)"
fi

export MERCURY_VAULT="$ROOT/vault"
export MERCURY_STATE_DIR="$ROOT/state"
unset RAIN_LOCAL_BRAIN_VAULT MERCURY_DEV_URL

PATHS="$("$BIN" paths)"
value() { printf '%s\n' "$PATHS" | sed -n "s/^$1=//p"; }
echo "$PATHS"

usual="$HOME/Library/Application Support/dev.rain.mercury"
[ "$(value copy)" = test ] || fail "this would be your everyday Mercury. Nothing was started."
[ -z "$(value refused)" ] || fail "the app refuses these folders. Nothing was started."
[ "$(value vault)" = "$MERCURY_VAULT" ] || fail "the app would not use the test notes folder. Nothing was started."
[ "$(value state)" = "$MERCURY_STATE_DIR" ] || fail "the app would not use the test state folder. Nothing was started."
[ "$(value identifier)" != dev.rain.mercury ] || fail "the test copy has the everyday identifier. Nothing was started."
[ "$(value settings)" != "$usual" ] || fail "the test copy has the everyday settings folder. Nothing was started."
[ "$(value web_store)" != default ] || fail "the test copy has the everyday web storage. Nothing was started."
[ "$(value ports)" != 47200-47209 ] || fail "the test copy has the everyday ports. Nothing was started."
case "$ROOT/" in
  "$HOME/Mercury/"* | "$HOME/RainLocalBrain/"* | "$usual/"*) fail "the test folder lies in your everyday one. Nothing was started." ;;
esac

mkdir -p "$MERCURY_VAULT" "$MERCURY_STATE_DIR"
echo
echo "Log: $ROOT/mercury.log"
echo "Do not save or remove keys or accounts here unless the Keychain service of a test copy is its own."

"$BIN" >>"$ROOT/mercury.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
trap 'exit 130' INT TERM HUP
echo "Started process $pid. Press Ctrl-C to stop it. The folders stay in $ROOT."
status=0
wait "$pid" || status=$?
trap - EXIT
echo "Mercury ended with status $status."
if [ "$status" = 0 ]; then
  echo "If it ended at once, a copy with this same folder is already running."
fi
exit "$status"
