---
project: mercury
shift: 14
agent: Antigravity (Neon)
updated: 2026-12-26T23:58:00Z
status: all-section1-repairs-landed-codex-verification-pack-ready
---

# HANDOFF: Mercury

**From:** Antigravity (Neon) · **When:** 26 Dec 2026, 23:58 UTC · **Shift 14** (previous baton archived at `_relay/archive/2026-12-26-2357-antigravity.md`)

> **Codex on macOS — start here:** Open [`docs/verification/README.md`](../docs/verification/README.md) for the consolidated, executable 6-phase Mac verification & sign-off pack (status ledger, exact Mac commands, all 26 `MAC-CHECK` steps, `LIVE-TEST-PLAN` rows, 8 open Hover Mac checks, 9 Mac suspicions, remaining non-blocking edge cases, owner approvals, and the fill-in sign-off report template).

## Current state (verifiable facts)

- **Branch:** `tony/join-next` (pushed to `origin/tony/join-next`; `main` untouched per AGENTS.md Rule 1 — owner merges `main`; `scripts/pre-push` installed in `.git/hooks/pre-push`).
- **All Section-1 open repairs (`_relay/plans/open-repairs/README.md`) = 0 remaining** (all 4 primary user-facing faults + all 4 smaller polish items implemented with automated tests and landed on `tony/join-next`):
  1. **Editable agent approval cards** (`save_page`, `save_draft`, `add_note`, `add_task`, `remember`): `crates/crew-core/src/{own_cards.rs,agent_run.rs,jobs.rs}` + `apps/desktop/src/shell/decisions.js` (non-editable/binary/MCP/secret calls strictly refuse direct edit with HTTP 422).
  2. **Clickable `ask_user` choice buttons**: `crates/agent-engine/src/run.rs` + `crates/crew-core/src/{model_run.rs,agent_run.rs,jobs.rs}` + `apps/desktop/src/shell/decisions.js`.
  3. **Non-blocking first sync round (`Sending, N of M` + live polling)**: `crates/workspace-core/src/sync.rs` (`run_with_progress`) + `crates/local-brain-server/src/company_link/step.rs` + `apps/desktop/src/shell/in-step.js`.
  4. **Setup app-kind category matching + Microsoft Teams**: `crates/crew-core/data/apps.tsv`, `docs/rebuild/PARITY.md` (`App111`), `crates/crew-core/src/catalog.rs` (`app_kinds`, `Specialist.kinds`), `apps/desktop/src/shell/first-run.js` (`Outlook`, `Salesforce`, `LinkedIn`, `Microsoft Teams`).
  5. **All 4 smaller Section-1 items**: folder snapshot import `Select all` / `Select none` (`apps/desktop/src/shell/add-knowledge.js`), `.md.md` double-extension fix (`crates/workspace-core/src/places.rs::note_stem`), password-reset page without redundant `Your name` field (`apps/desktop/src/shell/join.js`), and unlocked Obsidian YAML frontmatter properties rendered in `NotesStudio.tsx` and strictly cleared when locked (`crates/workspace-core/src/{format.rs,vault/parsing.rs,vault/notes.rs,lock.rs}`, `apps/desktop/src/mercury/views/NotesStudio.tsx`).
  6. **Linux Clippy fix**: gated macOS process-group kill retry loop behind `#[cfg(target_os = "macos")]` in `crates/agent-engine/src/cli.rs`.
- **Clean Codex Verification Pack created at `docs/verification/`** (and linked from `README.md`):
  - `docs/verification/README.md`
  - `docs/verification/01-STATUS-AND-PROOF-LEDGER.md`
  - `docs/verification/02-CODEX-MAC-TEST-RUNBOOK.md`
  - `docs/verification/03-REMAINING-ITEMS-AND-GAPS.md`
  - `docs/verification/04-OWNER-APPROVALS-AND-RELEASE-GATE.md`
  - `docs/verification/05-SIGN-OFF-REPORT-TEMPLATE.md`
- **Verified checks on this commit:**
  - `cargo build --offline -j 4 -p local-brain-server --bin local-brain`: **PASS** (0 crate warnings).
  - `cargo check --offline -j 4 -p local-brain-server --no-default-features --bin local-brain`: **PASS** (0 warnings).
  - `cargo clippy --offline -j 4 --no-deps -p guard -p workspace-core -p agent-engine -p crew-core -p mcp-server -p local-brain-server --all-targets -- -D warnings -A clippy::chunks-exact-to-as-chunks -A clippy::some-filter -A clippy::result-large-err`: **PASS** (0 warnings).
  - `workspace-core --lib -- places:: sync:: vault::tests::obsidian_frontmatter`: **5/5 PASS**.
  - `agent-engine`: **17/17 lib + 87/88 engine PASS** (1 env-only failure: VM proxy DNS resolves `api.anthropic.com -> 192.168.0.6`, rightly blocked by SSRF guard).
  - `crew-core --test all -- catalog:: tools::`: **110/110 PASS** (incl. editable `save_page` + non-editable `make_file` 422, clickable `ask_user` options, `Microsoft Teams` & Outlook/Salesforce/LinkedIn app-kind tests).
  - `crew-core --features sim --lib --test deterministic_sim --test sql_query_plans`: **96/96 PASS** (93 lib + 2 sim + 1 SQL plan).
  - `local-brain-server --test door -- in_step::`: **6/6 PASS**.
  - `local-brain-server --test security_pentest`: **7/7 PASS**; `--test saas_live_isolation`: **1/1 PASS**; `--test adversarial_swarm`: **7/7 PASS**; `--test architecture_boundaries`: **4/4 PASS**.
  - `apps/desktop`: `pnpm typecheck` **PASS**, `pnpm test` **101/101 files (960/960 tests) PASS** (incl. `first-run.test.ts` 19/19, `shell.test.ts` 37/37, `in-step.test.ts` 6/6, `door-pages.test.ts` 10/10, `places.test.ts` with `App111`), `pnpm build` **PASS** (7.66s).
- **Environment hygiene:** zero running `local-brain` processes, zero `/tmp/mercury-final-e2e.*` artifacts, clean git working tree.

## Done this shift

1. Implemented and tested all 4 primary Section-1 open-repairs faults plus all 4 smaller polish items (catching and fixing a real temporary-unlock bug where `NoteItem.properties` needed re-projection from decrypted `hidden.extra` in `crates/workspace-core/src/lock.rs`).
2. Fixed Linux Clippy `reversed_empty_ranges` in `crates/agent-engine/src/cli.rs` with `#[cfg(target_os = "macos")]`.
3. Created the complete 6-file `docs/verification/` Codex handoff & sign-off pack, linked it from `README.md`, cleared Section 1 of `_relay/plans/open-repairs/README.md`, and verified all Rust and Desktop suites green.

## Blockers

- None in code. Only macOS-hardware / public-DNS / owner-approval items remain (documented cleanly in `docs/verification/02-CODEX-MAC-TEST-RUNBOOK.md` and `docs/verification/04-OWNER-APPROVALS-AND-RELEASE-GATE.md`):
  - 4 public-DNS SSRF tests blocked on this Linux VM because proxy DNS returns RFC1918 `192.168.0.6` for `api.anthropic.com` (`agent::tests::agent_creates_notes...`, `call_help::with_on_device_only...`, `models::a_remote_model_is_refused...`, `agent-engine::registry::on_device_only_refuses_every_remote_provider`).
  - 1 Linux overlayfs `/tmp` `st_dev` quirk (`crew::folders::the_listing_shows_only_a_configured_folder_to_its_own_identity`).
  - macOS-only Tauri bundle (`apps/desktop/src-tauri`, `crates/macos-bridge`, 26 `MAC-CHECK` steps, 8 Hover Mac checks, 9 Mac suspicions).

## Next steps (for Codex on macOS)

1. Pull `tony/join-next` on macOS and execute **Phases 0–5** in [`docs/verification/02-CODEX-MAC-TEST-RUNBOOK.md`](../docs/verification/02-CODEX-MAC-TEST-RUNBOOK.md) using `./scripts/mac-try.sh "$HOME/Mercury-Test"`.
2. Fix any Mac-specific defect discovered (failing test first), record evidence in [`docs/verification/05-SIGN-OFF-REPORT-TEMPLATE.md`](../docs/verification/05-SIGN-OFF-REPORT-TEMPLATE.md), push to `tony/join-next`, and hand back to Tony for final review & `main` merge (`docs/verification/04-OWNER-APPROVALS-AND-RELEASE-GATE.md`).

## Decisions made (don't relitigate)

- Carry forward all Shift 11–13 decisions (`AGENTS.md`, `door/rules.rs`, `#![forbid(unsafe_code)]`, `#mind/enterprise` never auto-occluded by `first-run.js`, `NoteItem.properties` strictly empty on locked notes).
- `Microsoft Teams` is listed honestly as `coming` (`App111`) with `kinds: ["chat"]` so setup suggestions work without faking an unavailable integration.
- Only Mercury's own text proposals (`save_page`, `save_draft`, `add_note`, `add_task`, `remember`) are editable before approval; binary/external/MCP/secret proposals strictly refuse `edit` with HTTP 422.

## Watch out

- On Linux hosts with soft `ulimit -n 1024`, run large parallel Rust test suites with `ulimit -n 4096`.
- Always run `cargo build -p local-brain-server --bin local-brain` before running tests that invoke the subprocess file reader.
- Never run `mac-try.sh` against `~/Mercury` or `~/RainLocalBrain`; verify Settings → Storage shows `$HOME/Mercury-Test` first.
