import assert from "node:assert/strict";
import test from "node:test";
import { decideGates } from "./ci-changes.mjs";

test("docs and relay changes skip both heavy suites", () => {
  assert.deepEqual(
    decideGates(["README.md", "docs/architecture.md", "_relay/HANDOFF.md"]),
    { rust: false, desktop_ui: false },
  );
});

test("desktop UI-only changes run desktop_ui and skip rust", () => {
  assert.deepEqual(
    decideGates(["apps/desktop/src/App.tsx", "apps/desktop/package.json"]),
    { rust: false, desktop_ui: true },
  );
});

test("Rust crate changes run rust and skip desktop_ui", () => {
  assert.deepEqual(
    decideGates(["crates/workspace-core/src/search.rs", "Cargo.lock"]),
    { rust: true, desktop_ui: false },
  );
});

test("Tauri Rust changes trigger rust", () => {
  assert.deepEqual(
    decideGates(["apps/desktop/src-tauri/src/lib.rs"]),
    { rust: true, desktop_ui: false },
  );
});

test("CI workflow edits and --full mode always fail open", () => {
  assert.deepEqual(
    decideGates([".github/workflows/ci.yml"]),
    { rust: true, desktop_ui: true },
  );
  assert.deepEqual(
    decideGates(["README.md"], { full: true }),
    { rust: true, desktop_ui: true },
  );
});

test("mixed changes run both suites", () => {
  assert.deepEqual(
    decideGates(["crates/guard/src/net.rs", "apps/desktop/src/main.tsx"]),
    { rust: true, desktop_ui: true },
  );
});
