# 05 — Codex Mac Verification & Sign-Off Report (Template)

Copy or fill this report directly after executing [`02-CODEX-MAC-TEST-RUNBOOK.md`](02-CODEX-MAC-TEST-RUNBOOK.md) on macOS, then commit the completed evidence under `_relay/evidence/` (or update this sheet) and link it in `_relay/HANDOFF.md`.

---

## 1. Build & Environment Metadata

| Field | Value |
| :--- | :--- |
| **Verifier / Tool** | Codex (`<model/version>`) |
| **Date (UTC)** | `YYYY-MM-DD HH:MM UTC` |
| **Git Branch & Commit SHA** | `tony/join-next` @ `<commit-sha>` |
| **macOS Version & Hardware** | e.g. `macOS 15.x · Apple M3 Max · Built-in Notch + External 4K` |
| **Test Copy Vault / State Dir** | `$HOME/Mercury-Test` (confirmed isolated from `~/Mercury`) |
| **Local Model Tested (if any)** | e.g. `Ollama · qwen3.5:4b` or `BLOCKED (no model installed)` |

---

## 2. Phase 0 — Automated Workspace & Native Mac Gates

| Command | Status (`PASS`/`FAIL`) | Counts / Exact Notes |
| :--- | :--- | :--- |
| `cargo build -p local-brain-server --bin local-brain` | | |
| `cargo test --workspace` | | Passed / Failed / Ignored (confirm 3 public-DNS SSRF + `crew::folders` APFS passed) |
| `cargo clippy --workspace --all-targets -- -D warnings` | | Warnings count |
| `cargo check -p local-brain-server --no-default-features --bin local-brain` | | |
| `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml` | | |
| `cargo clippy --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings` | | |
| `cargo test -p macos-bridge && cargo clippy -p macos-bridge --all-targets -- -D warnings` | | |
| `TZ=Pacific/Kiritimati` & `TZ=Pacific/Pago_Pago` schedule tests | | |
| `pnpm --dir apps/desktop typecheck && test && build` | | Files / Tests passed |

---

## 3. Phases 1–5 — Live macOS Verification Matrix

| Phase / Row | Check | Status (`PASS`/`FAIL`/`BLOCKED`) | Evidence (Screenshot / Log / Command Output) |
| :--- | :--- | :--- | :--- |
| **P1 — Build & Test Copy** | `tauri build --bundles app` + `./scripts/mac-try.sh` isolation + single instance (`S5`) | | |
| **P2 — Window & Menu Bar** | `MAC-CHECK` steps 1–8 (title bar, drag/zoom, bounds, menu bar icon, quit confirm) | | |
| **P2 — Dock & Notch** | `MAC-CHECK` steps 9–16 (floating dock, full-screen, hover, notch, `Opt+Space`, `Cmd+Shift+Space`, 2nd display) | | |
| **P2 — Permissions & Audio** | `MAC-CHECK` steps 17–23 (Mic, Screen, Accessibility, FDA, Notifications, `pmset`, App Nap `pri > 20`, Login Items, Touch ID + 5 s audio check) | | |
| **P2 — Links & MCP** | `MAC-CHECK` steps 24–26 (external URL, Show in Finder, Claude Desktop MCP if authorized) | | |
| **P3A — New Fixes Live** | Editable approval cards (`save_page`/note/task/memory), `ask_user` choice buttons, non-blocking `Sending, N of M`, Outlook/Salesforce/LinkedIn/Teams setup, Obsidian properties, `.md.md`, folder `Select all`, Enterprise non-interruption | | |
| **P3B — Start & Storage** | `S1`–`S4` (vault switch, renamed folder dialog, damaged `device.json`, read-only state dir) | | |
| **P3B — Files & Office** | `B1`, `B2`, `B4`, `B5`, `B7`, `B10` (imports, connected folder watch, QuickLook exports, Tidy folders) | | |
| **P3B — Privacy & Resilience** | `B8` (`on_device_only` 0 outbound), `B9` (crash/restart), `A6` (10-min schedule closed window) | | |
| **P3B — MCP Server & Client** | `C1`–`C6` (stdio MCP, HTTP MCP, MCP client, URL tamper `C4`, stdio tool cleanup `C5`) | | |
| **P4A — Hover Mac Gate** | `N03`–`N08`, `N11` (approval card, 0.7 s delay, multi-step, pause/Escape×2 stop, protected app/bank refusal, pointer overlay) | | |
| **P4B — Mac Suspicions** | `MS-1` through `MS-9` audited | | |
| **P5 — Local Model & Docker DR** | Live Ollama (`B13`) + `docker compose` restore (`docs/hosting/what-to-do.md`) + `audit-verify` | | |

---

## 4. Defects Found & Fixed During Mac Verification

| # | Severity | Symptom & Repro Steps | Root Cause (`file:line`) | Fix Commit SHA | Regression Test Added |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 1 | | | | | |

---

## 5. Final Sign-Off Verdict

- **Automated Gates:** `[ ] ALL PASS` / `[ ] ISSUES REMAIN`
- **Native macOS Gates:** `[ ] ALL PASS` / `[ ] BLOCKED ITEMS DOCUMENTED`
- **Recommended Action:** `[ ] Ready for Owner merge of tony/join-next → main` / `[ ] Hold — see defects above`
- **Remaining Blocked Items (Honest List):**
  - *(List any check requiring Tony's live vendor credentials, Apple signing cert D7, or model download D5)*
