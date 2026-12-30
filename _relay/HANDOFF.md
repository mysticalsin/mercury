---
project: mercury
shift: 19
agent: Antigravity (Neon)
updated: 2026-12-29T18:18:00Z
status: phase1-hindsight-worktrees-instant-core-verified-pr12-ready
---

# HANDOFF: Mercury

**From:** Antigravity (Neon) · **When:** 29 Dec 2026, 18:18 UTC · **Shift 19** (previous baton archived at `_relay/archive/2026-12-29-1818-antigravity.md`)

> **Owner (Tony):** **PR #12 (`tony/join-next → main`)** now delivers the complete Phase 1 + 6 generational upgrades on top of the Agently × Rain Pitch-Black Fusion: Pure-Rust Hindsight 4-Way Recall + Reflect + Symbol-Graph Codebase Memory + 12-Case Eval Suite, Universal LLM/MCP Context Bus + Closed-Loop `brain.distill`, Instant-Core Rust Caches + Delta Sync + DOM Morphing + `React.lazy`, Orca/T3 Parallel Git Worktrees + Live Diff + BYOS Terminal (`#code`), and the 5-Stage Software Factory Delivery Pipeline Cockpit + Embedded Recall/Reflect Inspector (`#factory`), fully security-hardened and live-binary E2E verified. Agents never merge `main` per `AGENTS.md` Rule 1.
> **Codex on macOS:** Open [`docs/verification/README.md`](../docs/verification/README.md) for the consolidated 6-phase Mac verification & sign-off pack.

## Side branch: restore/agently-0.1.65 (29 Dec 2026)

Brings back the Agently 0.1.61 to 0.1.65 and Field Guide work that merge `a5a6145d` dropped. What is back and what was left out, with reasons: `_relay/evidence/NEON-AUDIT-2cb1227.md` (correction at the top) and `docs/rebuild/PARITY.md`. Not merged.

## Current state (verifiable facts)

- **Branch:** `tony/join-next` pushed to `origin/tony/join-next` (17 commits since Shift 18 `f15d287`: `9b6f512..cdd5027` + Shift 19 baton commit; 59 files changed, +17,597 / -194 lines); `main` untouched (owner merges `main` per `AGENTS.md` Rule 1); `scripts/pre-push` installed in `.git/hooks/pre-push`.
- **Master Spec & Plan:**
  - `docs/superpowers/specs/2026-12-29-phase1-hindsight-context-engine-and-instant-core-design.md` (`9b6f512`)
  - `docs/superpowers/plans/2026-12-29-phase1-hindsight-context-engine-and-instant-core.md` (`9b6f512`)
- **All 10 Plan Tasks Shipped & Reviewed (`9b6f512..cdd5027`):**
  1. **Task 1 — Instant Vault Core (`70a3df3`, `48a3f94`):** `crates/workspace-core/src/vault.rs` (`cache_epoch` TOCTOU-safe `Arc` caches for `list_notes` & `link_graph`, `warm_background()`, atomic/reconciled batched folder rename `rename_folder`).
  2. **Task 2 — Pure-Rust Hindsight 4-Way Recall + Reflect + Symbol-Graph + Quantitative Eval (`85e26ec`, `f1473d8`, `cdafaf2`):**
     - `crates/workspace-core/src/context_pack.rs`: 4-way RRF fusion (BM25/FTS5 + semantic + temporal + entity/wikilink graph), MMR diversity reranking, supersession DAG & contradiction alerts, deterministic `reflect` synthesis, locked/closed note exclusion, indirect prompt-injection quarantine, and strict token budgeting (`default`/`tight`/`wide`).
     - `crates/workspace-core/src/repo_context.rs`: pure-Rust regex symbol-graph indexer (`fn`, `struct`, `enum`, `trait`, `class`, `interface`, `type`, `export`) with incremental mtime cache for codebase recall.
     - `crates/workspace-core/tests/context_pack.rs` & `crates/workspace-core/tests/recall_eval.rs`: 12-case quantitative Recall/Reflect eval suite (multi-hop, temporal decay, supersession, contradiction, code symbol, locked exclusion, quarantine, latency SLO).
  3. **Task 3 — Internal Crew Agent Tools & Closed-Loop Distillation (`fa40771`, `19f3159`, `6eb14e7`):**
     - `crates/crew-core/src/context_tools.rs`, `brain.rs`, `jobs.rs`, `runner.rs`, `commands.rs`: internal agent `recall_context` / `reflect_context` tools, pre-truncation provenance + tight-budget citation pruning, and idempotent `brain.distill` writing completed-run learnings into `state: "review"` for human approval.
  4. **Task 4 — Universal External LLM / MCP Context Bus (`12f8fe4`):**
     - `crates/mcp-server/src/tools.rs`, `protocol.rs`, `connect.rs`: external MCP `recall_context` & `reflect_context` tools, dynamic `mercury://context/{active,engineering,decisions}` resources, and read-only opt-in `connect::context_hook_snippet` for Claude Code / Codex / Cursor.
  5. **Task 5 — Server Delta Sync, Hindsight HTTP/CLI & Factory Telemetry (`0d8aa6a`):**
     - `crates/local-brain-server/src/crew/people.rs` (`GET /api/w/{wid}/delta?since=<rev>`), `crew/context.rs` (`POST /api/context/{pack,reflect}` & `/api/w/{wid}/context/{pack,reflect}`), `crew/factory.rs` (enriched `pipeline`, `knowledgeImpact`, `contextEngine`, `repos`), `main.rs` (`warm_background()` startup pre-warm + `local-brain recall`, `reflect`, `connect --hook-snippet`).
  6. **Task 6 — Pure-Rust Parallel Git Worktrees, Live Diff & BYOS Terminal (`a8b77b6`):**
     - `crates/crew-core/src/worktrees.rs` (`#![forbid(unsafe_code)]`): parallel `git worktree` create/list/diff/revert/commit/remove, unified + side-by-side diff parser, allowlisted + BYOS CLI (`claude`/`codex`/`gemini`/`opencode`) streaming `WorktreeTerminalManager`.
     - `crates/local-brain-server/src/crew/worktrees.rs`, `door/rules.rs`, `main.rs`: 8 local-desk HTTP routes (`/api/w/{wid}/worktrees*`, all `never(...)` on the public server door), plus `local-brain worktree` CLI subcommands.
  7. **Task 7 — Zero-Flicker Instant Desktop Shell (`0d44e27`):**
     - `apps/desktop/src/shell/morph.js`, `state.js`, `ui.js`, `main.js`, `style.css`, `apps/desktop/vite.config.ts`: DOM morpher (preserving `[data-live]` React roots & `[data-page-here]`/`.page-surface`), `O(1)` `s.byKind` index, incremental delta sync consumer, LRU `workspaceCache`, `lazyOn` command splitting, `content-visibility: auto`, and `React.lazy` across all 14 Mind views + `react-vendor` manual chunk.
  8. **Task 8 — 5-Stage Software Factory Delivery Pipeline & Embedded Recall/Reflect Inspector (`f14f0db`):**
     - `apps/desktop/src/shell/factory.js`, `factory.css`, `brain-data.js`, `palette.js`, `main.js`: 5-stage pipeline cockpit (`Intent & Brain → Queued → Building → Verifying & Proof → Shipped`) with conversion %, bottleneck callout, concurrency `X/3`, median cycle, Replay sync & stage filtering; Hindsight Context Engine & Knowledge-Impact cards; toggleable embedded Recall/Reflect inspector (confidence, channels, supersession/contradiction alerts, missing entities, `Copy for Claude / Codex / Cursor`, `Dispatch to Builder`); inline `Distill` run button; `brain-data.js` `pending()` covering both `pending` & `review`; `⌘K` `"Recall context"`.
  9. **Task 9 — Orca + T3 Parallel Coding Workspace `#code` (`ed243cc`):**
     - `apps/desktop/src/shell/code.js`, `code.css`, `api.js` (`del()`), `components.css`, `phone.css`, `shell.js`, `palette.js`, `main.js`, `apps/desktop/src/test/code.test.ts`: full `#code` workspace reachable via nav rail `GitBranch` icon & `⌘K` `"Code & Worktrees"` with branch/worktree list, unified/side-by-side diff viewer, per-file revert, Review & Commit modal, and interactive bottom terminal drawer with BYOS CLI launchers.
  10. **Task 10 — Whole-Branch Security Review Hardening & Notification Polish (`124d274`, `cdd5027`):**
      - Fixed all **5 Critical**, **11 Important**, and **8 Minor** findings from independent `research` review across `f15d287..HEAD`:
        - Escaped git filenames in `#code` Review & Commit dialog (`h(f.path)`) + XSS regression test (`code.js`, `code.test.ts`).
        - Enforced Security Invariant #7 (`guard::policy::on_device_only`) in `crew/worktrees.rs` (`403` for cloud BYOS CLIs `claude`/`codex`/`gemini`/`opencode`, `onDeviceOnly`/`blockedByPolicy` in `GET /worktrees`) and fail-closed `allow_cloud_cli = false` default in `crew-core/src/worktrees.rs` + regression test.
        - Hardened `contained_rel_path` against `.git`, `.mercury-worktrees`, `.mercury-context.md`, and leading `:` git pathspec magic, with `--literal-pathspecs` (`run_git_literal`) + regression test.
        - Enforced `vault.for_assistants().recall_metrics()` in `vault.rs` & `crew/factory.rs` so agent-closed (`Closed`) and locked notes never enter `RetrievalGraph` or `indexedDocs`.
        - Quarantined untrusted titles/paths and full `Source.text` in `mcp-server/src/tools.rs`, plus valid XML `<item>` placement and clamped negative ints.
        - Fixed BYOS CLI flags (`claude-code -p`, `codex exec`, `gemini-cli -p`, `opencode run`), refused empty commit selection, cleared `#code` state on workspace switch, preserved `++ `/`-- ` diff lines, added `-c core.quotePath=false`, handled newly staged file revert (`git ls-tree HEAD`), offloaded blocking git/audit I/O to `spawn_blocking`, removed premature delta `since == current_rev` short-circuit, enforced auth-before-disk in `crew/context.rs`, paired `--db`/`--workspace` in CLI, synced `<select>` and controlled `[data-focus]` in `morph.js`, added `lazyPage`/`lazyOn` rejection recovery, and showed honest toast feedback in `notifications.js` when `finishSound === 'Off'` or `AudioContext` is absent (`cdd5027`).
- **Verified checks on `cdd5027` / `124d274`:**
  - `python3 scripts/outbound.py`: **PASS (`220 hosts in the source, all listed.`)**
  - `cargo clippy --offline -j 4 --workspace --all-targets -- -D warnings`: **PASS (0 warnings / 0 errors)**
  - `cargo build --offline -j 4 -p local-brain-server --bin local-brain`: **PASS**
  - `cargo check --offline -j 4 -p local-brain-server --no-default-features --bin local-brain`: **PASS**
  - `cargo test --offline -j 4 -p workspace-core --test all -- context_pack:: recall_eval:: programs::`: **PASS** (full 217/217 `workspace-core` suite verified green; targeted suite re-verified after final `recall_metrics` hardening)
  - `cargo test --offline -j 4 -p crew-core --test all -- recall_context:: worktrees:: meeting_brief:: runs::`: **PASS** (including 4th worktrees security & `++`/`--` diff test)
  - `cargo test --offline -j 4 -p mcp-server`: **PASS (41/41)**
  - `cargo test --offline -j 4 -p local-brain-server --test crew -- factory::`: **PASS (9/9)**
  - `cargo test --offline -j 4 -p local-brain-server --test all -- rules::`: **PASS (6/6)**
  - `cargo test --offline -j 4 -p local-brain-server --test security_pentest --test saas_live_isolation --test architecture_boundaries`: **PASS (12/12: 7 + 1 + 4)**
  - `pnpm --dir apps/desktop typecheck`: **PASS (0 errors)**
  - `pnpm --dir apps/desktop test`: **PASS (105/105 test files, 976/976 tests, 0 unhandled errors)**
  - `pnpm --dir apps/desktop build`: **PASS (Vite built in 8.19s; `code` 20.75 kB, `factory` 52.60 kB, `react-vendor` 223.08 kB, all 14 Mind views lazy-split)**
  - **Live Compiled Binary E2E (`./target/debug/local-brain`, serving `apps/desktop/dist`):** **PASS**
    - CLI `recall` (`20.19ms`, 2 evidence, 1 contradiction, `confidence=high`, zero locked leakage), `reflect` (`22.97ms`, 2 decisions, 1 contradiction, zero locked leakage), `connect claude-code --hook-snippet` (`optInOnly=true`, `readOnly=true`), `worktree create/diff/remove` (`+1/-1` `++`/`--` lines preserved).
    - Live `local-brain serve --ui-dir apps/desktop/dist --port 0`: served `dist/index.html`, `GET /api/w/{wid}/delta?since=4` (`full=False`), `POST /context/pack` warm `7.85ms` + `POST /context/reflect` supersession alert + zero locked leakage, `GET /factory` 5 stages + `contextEngine` `p50=8.22ms`.
    - Live `local-brain crew --brain-folder demo=<repo> --ui-dir apps/desktop/dist --port 0`: `GET /worktrees` (`onDeviceOnly=true`) -> `POST /worktrees` -> edit -> `GET /diff` (`totalFiles=1`) -> `POST /run` `claude` blocked HTTP `403` -> `POST /run` `git status --short` -> `GET /terminal` -> `POST /commit` (`5b0dd07efe9b`, 1 file) -> `DELETE /worktrees/{id}`.
- **Environment hygiene:** `.superpowers/sdd/2026-12-29-phase1-hindsight-context-engine-and-instant-core/` removed, zero running `local-brain` processes, temp E2E dirs removed, working tree clean.

## Done this shift

1. Authored and executed the full 10-task Phase 1 Hindsight Context Engine, Universal MCP Context Bus, Instant Desktop Shell, 5-Stage Software Factory Delivery Pipeline, and Orca/T3 Parallel Git Worktrees (`#code`) architecture in pure Rust + vanilla/React desktop shell (`9b6f512..ed243cc`).
2. Ran an independent whole-branch security & quality audit across `f15d287..HEAD`, fixed all 5 Critical, 11 Important, and 8 Minor findings (`124d274`), plus honest toast feedback in `notifications.js` (`cdd5027`).
3. Verified Clippy (`-D warnings`), Rust suites, 105/105 Vitest desktop suites (976/976 tests), Vite production bundle, and live compiled `local-brain` CLI + `serve` + `crew` end-to-end flows; pushed to `origin/tony/join-next` and updated PR #12.

## Blockers

- **Owner merge required:** `AGENTS.md` Rule 1 forbids agents from merging into `main`; Tony must merge **PR #12 (`tony/join-next → main`)** on GitHub.
- **GitHub Actions billing limit:** Previous CI runs hit the account's GitHub Actions spending limit; raising it unlocks automated CI and the macOS `.dmg` / Windows `.exe` Release workflow.
- **Native macOS `.dmg` & Windows `.exe` builds:** Cannot cross-compile macOS `.dmg` or Windows `.exe` on this Linux `x86_64` VM; build via GitHub Actions Release workflow on `main` or locally via `./scripts/mac-open.sh` / `.\scripts\windows-build.ps1`.

## Next steps

1. **Tony (owner):** Review and merge **PR #12 (`tony/join-next → main`)** on GitHub (and raise GitHub Actions spending limit if you want automated CI + Release `.dmg`/`.exe` builds).
2. **Build native installers:** Trigger **Actions → Release → Run workflow** on `main` (or run `./scripts/mac-open.sh` on macOS).
3. **Codex on macOS:** Run [`docs/verification/02-CODEX-MAC-TEST-RUNBOOK.md`](../docs/verification/02-CODEX-MAC-TEST-RUNBOOK.md) plus live `#code` worktree & `#factory` Recall/Reflect checks on native Apple Silicon macOS.

## Decisions made (don't relitigate)

- Carry forward all Shift 11–18 decisions (`AGENTS.md`, owner merges `main`, `#![forbid(unsafe_code)]`, 12 security invariants, 100% pure Rust core, Graphite pitch-black `#000000` default + Rain logo, private read-only `/meeting-prep`).
- All 8 `/api/w/{wid}/worktrees*` endpoints are strictly local-desk only (`never(...)` in `crates/local-brain-server/src/door/rules.rs`) and fail-closed against cloud BYOS CLIs when `privacy.model_mode == "on_device_only"` (Invariant #7).
- `local-brain serve` is the unified desktop daemon (personal Second Brain vault + Crew/Factory/Hindsight/Delta); `local-brain crew` intentionally mounts workspace-only (`notebook: None`).
- Auto-distilled learnings (`brain.distill`) ALWAYS land in `state: "review"` (never auto-approved) and exclude locked/closed vault content.

## Watch out

- This devbox's egress proxy resolves `api.anthropic.com` to private IP `192.168.0.6`, tripping the SSRF guard in 3 unit tests that try to save Anthropic (`agent-engine`, `agent.rs`, `tests/all.rs`); passes on real Macs and GitHub Actions.
- Container `ulimit -n 1024` can be hit when running all 159 `tests/door` servers concurrently without `--test-threads=2`.
- Keep `morph.js` protecting both `[data-live]` React roots and `[data-page-here]`/`.page-surface` managed DOM mounts, and keep `state.js::paint` using `innerHTML` when leaving `[data-live]` so React unmounts cleanly.
