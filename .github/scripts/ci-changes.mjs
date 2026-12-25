#!/usr/bin/env node
// Decides which Mercury CI gates a commit/PR needs based on NUL-delimited changed paths.
// Inspired by pingdotgg/t3code's ci-changes gate: fails open on unknown/root/workflow changes.
import fs from "node:fs";
import process from "node:process";

const RUST_WORKSPACE_PATTERNS = [
  /^crates\//,
  /^Cargo\.(toml|lock)$/,
  /^\.cargo\//,
  /^\.config\/nextest\.toml$/,
  /^rust-toolchain(\.toml)?$/,
];

const TAURI_RUST_PATTERNS = [
  /^apps\/desktop\/src-tauri\//,
];

const DESKTOP_UI_PATTERNS = [
  /^apps\/desktop\/(?!src-tauri\/)/,
];

const DESKTOP_APP_SCRIPT_PATTERNS = [
  /^scripts\/desktop-test\.sh$/,
];

const MAC_SCRIPT_PATTERNS = [
  /^scripts\/apple-secrets\.sh$/,
];

const FULL_RUN_PATTERNS = [
  /^\.github\/workflows\/ci\.yml$/,
  /^\.github\/actions\/ci-changes\//,
  /^\.github\/scripts\/ci-changes\.mjs$/,
];

const DOC_ONLY_PATTERNS = [
  /^docs\//,
  /^_relay\//,
  /^[^/]+\.md$/i,
  /^LICENSE$/i,
];

function allEnabled() {
  return {
    rust: true,
    desktop_ui: true,
    desktop_app: true,
    mac: true,
    desktop_dist: true,
  };
}

export function decideGates(paths, { full = false } = {}) {
  if (full || !Array.isArray(paths) || paths.length === 0) {
    return allEnabled();
  }

  let rust = false;
  let desktop_ui = false;
  let desktop_app = false;
  let mac = false;

  for (const raw of paths) {
    const file = raw.trim();
    if (!file) continue;

    if (FULL_RUN_PATTERNS.some((re) => re.test(file))) {
      return allEnabled();
    }
    if (DOC_ONLY_PATTERNS.some((re) => re.test(file))) {
      continue;
    }
    if (RUST_WORKSPACE_PATTERNS.some((re) => re.test(file))) {
      rust = true;
      desktop_app = true;
      mac = true;
      continue;
    }
    if (TAURI_RUST_PATTERNS.some((re) => re.test(file))) {
      desktop_app = true;
      mac = true;
      continue;
    }
    if (DESKTOP_UI_PATTERNS.some((re) => re.test(file))) {
      desktop_ui = true;
      desktop_app = true;
      continue;
    }
    if (DESKTOP_APP_SCRIPT_PATTERNS.some((re) => re.test(file))) {
      desktop_app = true;
      continue;
    }
    if (MAC_SCRIPT_PATTERNS.some((re) => re.test(file))) {
      mac = true;
      continue;
    }
    // Any other root script or config change fails open.
    return allEnabled();
  }

  const desktop_dist = desktop_ui || desktop_app || mac;
  return { rust, desktop_ui, desktop_app, mac, desktop_dist };
}

function main() {
  const args = process.argv.slice(2);
  let pathsFile = null;
  let full = false;

  for (let i = 0; i < args.length; i += 1) {
    if (args[i] === "--full") full = true;
    else if (args[i] === "--paths" && args[i + 1]) {
      pathsFile = args[i + 1];
      i += 1;
    }
  }

  let paths = [];
  if (pathsFile) {
    const buf = fs.readFileSync(pathsFile, "utf8");
    paths = buf.split("\0").filter(Boolean);
  }

  const gates = decideGates(paths, { full });
  for (const [key, value] of Object.entries(gates)) {
    process.stdout.write(`${key}=${value}\n`);
  }
}

if (import.meta.url === `file://${process.argv[1]}`) {
  main();
}
