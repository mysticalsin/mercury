#!/usr/bin/env node
// Decides which CI gates a commit/PR needs based on NUL-delimited changed paths.
// Inspired by pingdotgg/t3code's ci-changes gate: fails open on unknown/root/workflow changes.
import fs from "node:fs";
import process from "node:process";

const RUST_PATTERNS = [
  /^crates\//,
  /^apps\/desktop\/src-tauri\//,
  /^Cargo\.(toml|lock)$/,
  /^\.cargo\//,
  /^\.config\/nextest\.toml$/,
  /^rust-toolchain(\.toml)?$/,
];

const DESKTOP_UI_PATTERNS = [
  /^apps\/desktop\/(?!src-tauri\/)/,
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

export function decideGates(paths, { full = false } = {}) {
  if (full || !Array.isArray(paths) || paths.length === 0) {
    return { rust: true, desktop_ui: true };
  }

  let rust = false;
  let desktop_ui = false;

  for (const raw of paths) {
    const file = raw.trim();
    if (!file) continue;

    if (FULL_RUN_PATTERNS.some((re) => re.test(file))) {
      return { rust: true, desktop_ui: true };
    }
    if (DOC_ONLY_PATTERNS.some((re) => re.test(file))) {
      continue;
    }
    if (RUST_PATTERNS.some((re) => re.test(file))) {
      rust = true;
      continue;
    }
    if (DESKTOP_UI_PATTERNS.some((re) => re.test(file))) {
      desktop_ui = true;
      continue;
    }
    // Any other root script or config change fails open.
    return { rust: true, desktop_ui: true };
  }

  return { rust, desktop_ui };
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
  process.stdout.write(`rust=${gates.rust}\n`);
  process.stdout.write(`desktop_ui=${gates.desktop_ui}\n`);
}

if (import.meta.url === `file://${process.argv[1]}`) {
  main();
}
