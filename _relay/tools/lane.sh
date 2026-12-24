#!/bin/sh
# lane.sh <worktree> <command...>: runs one build command for one worktree, in a build folder of its own.
# The build folder lies outside the sources, so Cargo checks the dates of the right files.
# Three lanes may compile at a time, with four compilers each: this Mac has ten cores. "cargo test" compiles inside a slot and runs its tests outside it, two lanes at a time.
# Slots 1 and 2 go first to the lanes named in first.txt while one of them waits.
S=/private/tmp/claude-501/s/562919185423/scratchpad; R=/Users/tony/dev/mercury-wt/target
case "$1" in --held|--build|--run) mode=$1; shift ;; *) mode= ;; esac
if [ -z "$mode" ]; then
  while [ ! -f "$R/build/base.ready" ]; do sleep 5; done
  # Under 10 GB free only one lane compiles at a time, under 7 GB none. Waiting lanes go on by themselves.
  room() { df -g /System/Volumes/Data | tail -1 | awk '{print $4}'; }
  slots() { r=$(room); if [ "$r" -ge 10 ]; then echo 3 1 2; elif [ "$r" -ge 7 ]; then echo 1; fi; }
  [ "$(room)" -lt 10 ] && echo "Only $(room) GB of disk space free, so builds run one after the other. This is no fault of yours: let this wait (in the background if you like), do work that needs no build, and never report a lane as finished without its tests."
  mkdir -p "$S/queue"; mark="$S/queue/$1.$$"; trap 'rm -f "$mark"' EXIT; trap 'exit 130' INT TERM
  grep -qw -- "$1" "$S/first.txt" 2>/dev/null && first=1 || first=
  phase=--held; [ "$2" = cargo ] && [ "$3" = test ] && phase=--build
  waiting() { for w in $(cat "$S/first.txt" 2>/dev/null); do [ -n "$(find "$S/queue" -name "$w.*" -mtime -20s 2>/dev/null)" ] && return 0; done; return 1; }
  while :; do
    : > "$mark"
    for n in $(slots); do
      [ $n -le 2 ] && [ -z "$first" ] && waiting && continue
      /usr/bin/lockf -k -s -t 0 "$S/slot$n.lock" "$0" $phase "$@"; code=$?
      [ $code -ne 75 ] && break 2
    done
    sleep 3
  done
  rm -f "$mark"
  [ $phase = --held ] && exit $code
  [ $code -ne 0 ] && exit $code
  while :; do
    for n in 1 2; do
      /usr/bin/lockf -k -s -t 0 "$S/run$n.lock" "$0" --run "$@"; code=$?
      [ $code -ne 75 ] && exit $code
    done
    sleep 2
  done
fi
w=$1; shift
W=$R/swarm/$w; B=$R/build/$w
# Compiling for lanes that are not in first.txt gives way to those that are.
[ "$mode" != --run ] && ! grep -qw -- "$w" "$S/first.txt" 2>/dev/null && renice -n 12 -p $$ >/dev/null 2>&1
[ -d "$W" ] || { echo "no worktree $W"; exit 2; }
free=$(df -g /System/Volumes/Data | tail -1 | awk '{print $4}')
if [ "$free" -lt 5 ]; then echo "Not now: only $free GB free. Run the same command again, it waits for room. Do not report without tests."; exit 76; fi
if [ ! -d "$B" ]; then
  [ -f $R/build/base.ready ] || { echo "The base build is not ready yet. Try again in a few minutes."; exit 77; }
  /bin/cp -Rcp $R/build/base "$B.part" && mv "$B.part" "$B" || exit 2
fi
cd "$W" || exit 2
export CARGO_TARGET_DIR="$B" CARGO_HOME=$S/hover-cargo-home CARGO_INCREMENTAL=0 CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=4 RUST_TEST_THREADS=${RUST_TEST_THREADS:-4}
if [ "$mode" = --build ]; then
  # Everything before a lone "--" belongs to Cargo; what follows is for the test programs.
  n=$#; i=0; stop=
  while [ $i -lt $n ]; do a=$1; shift; i=$((i+1)); [ "$a" = "--" ] && stop=1; [ -z "$stop" ] && set -- "$@" "$a"; done
  "$@" --no-run; code=$?
else
  "$@"; code=$?
fi
[ $code -eq 75 ] && code=1
exit $code
