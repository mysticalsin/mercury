#!/usr/bin/env bash
# One-command macOS builder, installer, and launcher for Mercury (by Rain).
# Usage:
#   ./scripts/mac-open.sh          # Builds native macOS Mercury.app & .dmg, installs to /Applications, and opens it
#   ./scripts/mac-open.sh --quick  # Runs local Rust server + UI immediately and opens in your default Mac browser

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MODE="${1:-native}"

if ! command -v cargo >/dev/null 2>&1; then
  echo "Rust toolchain not found. Install it in one line:"
  echo "  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
  exit 1
fi

if ! command -v cmake >/dev/null 2>&1; then
  echo "CMake not found. The speech engine is built with it. Install it with: brew install cmake"
  exit 1
fi

if ! command -v pnpm >/dev/null 2>&1; then
  if command -v corepack >/dev/null 2>&1; then
    corepack enable pnpm || true
  else
    echo "pnpm not found. Install it with: brew install pnpm  (or npm install -g pnpm)"
    exit 1
  fi
fi

echo "==> Installing Mercury desktop UI dependencies..."
pnpm --dir "$ROOT_DIR/apps/desktop" install

echo "==> Building Mercury UI bundle..."
pnpm --dir "$ROOT_DIR/apps/desktop" build

if [ "$MODE" = "--quick" ]; then
  echo "==> Launching Mercury Rust server on http://127.0.0.1:47200..."
  MERCURY_LAUNCH_TOKEN="$(uuidgen)"
  export MERCURY_LAUNCH_TOKEN
  (until curl -s -o /dev/null http://127.0.0.1:47200/; do sleep 1; done; open "http://127.0.0.1:47200/?k=$MERCURY_LAUNCH_TOKEN") &
  exec cargo run --manifest-path "$ROOT_DIR/Cargo.toml" --release --bin local-brain -- serve --ui-dir "$ROOT_DIR/apps/desktop/dist"
fi

echo "==> Building native macOS Mercury.app & .dmg via Tauri v2..."
pnpm --dir "$ROOT_DIR/apps/desktop" tauri build

APP_BUNDLE="$ROOT_DIR/apps/desktop/src-tauri/target/release/bundle/macos/Mercury.app"
DMG_DIR="$ROOT_DIR/apps/desktop/src-tauri/target/release/bundle/dmg"

if [ -d "$APP_BUNDLE" ]; then
  # The open copy lives on in the menu bar and would come forward instead of the new one.
  if pgrep -xq mercury-desktop; then
    echo "==> Mercury is running. Choose Quit Mercury in the menu bar to continue..."
    while pgrep -xq mercury-desktop; do sleep 1; done
  fi
  echo "==> Installing Mercury.app to /Applications..."
  rm -rf "/Applications/Mercury.app"
  cp -R "$APP_BUNDLE" "/Applications/Mercury.app"
  xattr -dr com.apple.quarantine "/Applications/Mercury.app" 2>/dev/null || true
  echo "==> Opening Mercury..."
  open "/Applications/Mercury.app"
  if [ -d "$DMG_DIR" ]; then
    echo "Installer .dmg saved in: $DMG_DIR"
  fi
else
  echo "Could not find built .app at $APP_BUNDLE"
  exit 1
fi
