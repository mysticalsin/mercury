import assert from "node:assert/strict";
import test from "node:test";
import { decideGates } from "./ci-changes.mjs";

test("docs and relay changes skip all heavy lanes", () => {
  assert.deepEqual(
    decideGates(["README.md", "docs/ci-runner-evaluation.md", "_relay/HANDOFF.md"]),
    { rust: false, desktop_ui: false, desktop_app: false, mac: false, desktop_dist: false },
  );
});

test("desktop UI-only changes skip Rust workspace and macOS runners", () => {
  assert.deepEqual(
    decideGates(["apps/desktop/src/App.tsx", "apps/desktop/src/styles.css"]),
    { rust: false, desktop_ui: true, desktop_app: true, mac: false, desktop_dist: true },
  );
});

test("Rust crate changes run rust, desktop_app, mac, and vite-only dist build", () => {
  assert.deepEqual(
    decideGates(["crates/crew-core/src/lib.rs"]),
    { rust: true, desktop_ui: false, desktop_app: true, mac: true, desktop_dist: true },
  );
});

test("Tauri Rust changes skip root workspace rust tests and UI typecheck/vitest", () => {
  assert.deepEqual(
    decideGates(["apps/desktop/src-tauri/src/windows.rs"]),
    { rust: false, desktop_ui: false, desktop_app: true, mac: true, desktop_dist: true },
  );
});

test("CI workflow edits, unknown root files, and --full fail open", () => {
  const all = { rust: true, desktop_ui: true, desktop_app: true, mac: true, desktop_dist: true };
  assert.deepEqual(decideGates([".github/workflows/ci.yml"]), all);
  assert.deepEqual(decideGates(["unknown-root-script.sh"]), all);
  assert.deepEqual(decideGates(["README.md"], { full: true }), all);
  assert.deepEqual(decideGates([]), all);
});

test("desktop-test.sh only triggers desktop_app and dist", () => {
  assert.deepEqual(
    decideGates(["scripts/desktop-test.sh"]),
    { rust: false, desktop_ui: false, desktop_app: true, mac: false, desktop_dist: true },
  );
});
