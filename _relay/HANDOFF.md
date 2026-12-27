---
project: mercury
shift: 16
agent: Antigravity (Neon)
updated: 2026-12-27T22:04:00Z
status: factory-section-and-slide-showcase-verified-live-pr12-ready
---

# HANDOFF: Mercury

**From:** Antigravity (Neon) · **When:** 27 Dec 2026, 22:04 UTC · **Shift 16** (previous baton archived at `_relay/archive/2026-12-27-2204-antigravity.md`)

> **Owner (Tony):** **PR #12 (`tony/join-next → main`)** is updated and ready for your merge (`mergeable: true`, zero conflicts; agents never merge `main` per `AGENTS.md` Rule 1). It now includes the live **Mercury Software Factory (`#factory`) & Slide Showcase** section verified end to end in a real browser + full macOS `.dmg` and Windows `.exe`/`.msi` release packaging.
> **Codex on macOS:** Open [`docs/verification/README.md`](../docs/verification/README.md) for the consolidated 6-phase Mac verification & sign-off pack.

## Current state (verifiable facts)

- **Branch:** `tony/join-next` pushed to `origin/tony/join-next`; `main` untouched (owner merges `main` per `AGENTS.md` Rule 1); `scripts/pre-push` installed in `.git/hooks/pre-push`.
- **New Mercury Software Factory section (`#factory`) & Slide Showcase mode (100% real data, zero fake telemetry):**
  - **Backend (`crates/local-brain-server/src/crew/factory.rs`, mounted in `crew/mod.rs`):** Pure-Rust, `#![forbid(unsafe_code)]`, workspace- and tenant-isolated endpoint `GET /api/w/{wid}/factory` aggregating real persisted runs, room tasks, todos, workflow proposals, skills, schedules, Brain sources/areas, local folders, watched sites, artifacts, tamper-evident action audit records, 4-role factory readiness (`Lead`, `Builder`, `Verifier`, `Gardener`), daily throughput series, waffle matrix items, 5-layer capability stack (`Intent`, `Agents`, `Codebase`, `Proof`, `Rules`), and 3-column Kanban board (`Todo`, `In Progress`, `Completed`).
  - **Frontend (`apps/desktop/src/shell/factory.js`, `factory.css`, wired into `shell.js`, `main.js`, `components.css`):**
    - Dedicated left nav-rail `Factory` button (after `Today`, preserving all 6 original nav positions) + `⌘K` Command Palette entry (`Software Factory`).
    - 3 tabular-numeral KPI sparkline cards (`Verified & done`, `Contributors`, `Rules & checks`), interactive 4-role factory pipeline strip (`Lead`, `Builder`, `Verifier`, `Gardener`), clickable Waffle Verification Matrix (`1 square = 1 real item`), stacked Daily Throughput chart, searchable 5-layer Stack Table, and live 3-column Kanban (`Todo`, `In Progress`, `Completed`).
    - Interactive **Timeline Replay Scrubber** (`<`, `▶`/`||`, `>`, range slider, `Live` snap-back) scrubbing real workspace events chronologically.
    - **4-Bot Setup** dialog hiring missing `Builder`, `Verifier`, and `Gardener` specialists via real `agent.hire` (`permission: "Ask me first"`, valid `Ability` tools) with explicit review, plus **Dispatch** dialog (`todo.create` or direct `job.send`).
    - Full-bleed **Slide Showcase** mode (`Slide view` button, `Escape` to exit) hiding top bar, nav rail, statusbar, and floating Agent dock (`1440×900` edge-to-edge verified).
- **Verified checks on this commit:**
  - `python3 scripts/outbound.py`: **PASS** (`220 hosts in the source, all listed.`).
  - `cargo build --offline -j 4 -p local-brain-server --bin local-brain`: **PASS**.
  - `cargo check --offline -j 4 -p local-brain-server --no-default-features --bin local-brain`: **PASS**.
  - `cargo clippy --offline -j 4 --no-deps -p local-brain-server --all-targets -- -D warnings ...`: **PASS (0 warnings)**.
  - `cargo test --offline -j 4 -p local-brain-server --lib crew::factory`: **3/3 PASS** (empty state, multi-workspace isolation & real aggregation, and `agent.hire` 4-Bot schema contract test).
  - `cargo test --offline -j 4 -p local-brain-server --test security_pentest --test saas_live_isolation --test architecture_boundaries`: **12/12 PASS** (7 + 1 + 4).
  - `pnpm --dir apps/desktop typecheck`: **PASS**.
  - `pnpm --dir apps/desktop test`: **102/102 files (965/965 tests) PASS** (including new `src/test/factory.test.ts` 5/5, `phone-style.test.ts` 8/8, `shell.test.ts` 37/37, `press-all.test.ts` 3/3).
  - `pnpm --dir apps/desktop build`: **PASS** (10.78s).
  - **Live interactive Browser E2E on `http://127.0.0.1:47295/#factory` (`1440×900`):** **ALL PASS** — caught and fixed 5 real issues (`agent.hire` enum mismatch, empty daily-bar false red line, KPI truncation, duplicate `"Factory"` title, and `.dock-assembly` specificity in Slide view), then re-verified `4-Bot Ready`, 2 real dispatched tickets, layer search/filters, Replay scrubber, full `1440×900` dock-free Slide view + `Escape` exit, **0 console errors, 0 page errors, 0 HTTP 4xx/5xx**.
- **Environment hygiene:** temporary `local-brain` E2E daemon stopped, `/tmp/mercury-factory-e2e` deleted, clean working tree.

## Done this shift

1. Inspected the `@0xCodez` Software Factory X showcase video & screenshot in browser (`final_step_14.png`).
2. Built the pure-Rust workspace/tenant-isolated `GET /api/w/{wid}/factory` endpoint + 3 unit/contract tests (`crates/local-brain-server/src/crew/factory.rs`).
3. Built the complete Mercury Software Factory section (`apps/desktop/src/shell/factory.js`, `factory.css`), wired it into `shell.js` / `main.js` / `components.css`, and added 5 Vitest integration tests (`apps/desktop/src/test/factory.test.ts`).
4. Booted the live server and exercised every control interactively in the browser, caught & fixed 5 real visual/schema bugs (`agent.hire` schema, zero-total red bar, KPI clipping, repeated heading, `.dock-assembly` Slide view specificity), re-verified `1440×900` Slide Showcase cleanly, and updated PR #12.

## Blockers

- **Owner merge required:** `AGENTS.md` Rule 1 forbids agents from merging any PR into `main` (owner must merge PR #12, and decide whether to close superseded drafts `#1`–`#2` and rebase/merge CI PRs `#3`–`#10`).
- **Native macOS `.dmg` & Windows `.exe` builds cannot run on this Linux `x86_64` VM**, and GitHub Actions runs on `mysticalsin/mercury` currently fail with 0 steps executed until the owner raises the GitHub Actions spending limit.

## Next steps

1. **Tony (owner):** Merge **PR #12 (`tony/join-next → main`)** on GitHub; close superseded draft PRs `#1` and `#2` (both already included in `#12`).
2. **Produce `.dmg` and `.exe`/`.msi` immediately after merging PR #12:**
   - **Automated GitHub Release:** Raise GitHub Actions budget → **Actions → Release → Run workflow** on `main` (toggle `allow_unsigned: true` for instant draft `.dmg` + `.exe`, or set the 5 Apple Developer secrets and push tag `v0.1.0` for signed/notarized production release).
   - **Local 1-command native builds:** `./scripts/mac-open.sh` (Mac `.dmg`) and `.\scripts\windows-build.ps1` (Windows `.exe` / `.msi`).
3. **Codex on macOS:** Execute [`docs/verification/02-CODEX-MAC-TEST-RUNBOOK.md`](../docs/verification/02-CODEX-MAC-TEST-RUNBOOK.md) (including clicking `#factory` and Slide Showcase on native macOS Tauri WebKit).

## Decisions made (don't relitigate)

- Carry forward all Shift 11–15 decisions (`AGENTS.md`, owner merges `main`, `#![forbid(unsafe_code)]`, 12 security invariants).
- `Factory` sits directly after `Today` in `.nav-rail` (index 7) so the original 6 nav slots (`Agents`, `Canvas`, `Brain`, `Artifacts`, `Marketplace`, `Mercury mind`) remain unchanged.
- Software Factory telemetry is 100% real workspace data (no fabricated PR/contributor numbers), and 4-Bot hiring uses explicit user confirmation with `permission: "Ask me first"`.

## Watch out

- Keep `@import url('./phone.css');` as the final line of `apps/desktop/src/shell/components.css` (enforced by `phone-style.test.ts`).
- Always verify live UI actions against the real Rust `local-brain` server (unit mocks do not validate Rust serde enums like `Permission` / `Ability`).
