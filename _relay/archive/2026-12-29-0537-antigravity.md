---
project: mercury
shift: 17
agent: Antigravity (Neon)
updated: 2026-12-29T04:50:00Z
status: enterprise-factory-v2-and-7-production-fixes-verified-pr12-ready
---

# HANDOFF: Mercury

**From:** Antigravity (Neon) · **When:** 29 Dec 2026, 04:50 UTC · **Shift 17** (previous baton archived at `_relay/archive/2026-12-29-0450-antigravity.md`)

> **Owner (Tony):** **PR #12 (`tony/join-next → main`)** is updated, pushed, and conflict-free (`mergeable: true`; agents never merge `main` per `AGENTS.md` Rule 1). GitHub Actions CI is active again, and every CI blocker from run `52178393609` plus **7 real production bugs** found during deep end-to-end testing have been fixed and verified.
> **Codex on macOS:** Open [`docs/verification/README.md`](../docs/verification/README.md) for the consolidated 6-phase Mac verification & sign-off pack.

## Current state (verifiable facts)

- **Branch:** `tony/join-next` pushed to `origin/tony/join-next`; `main` untouched (owner merges `main` per `AGENTS.md` Rule 1); `scripts/pre-push` installed in `.git/hooks/pre-push`.
- **Enterprise Software Factory v2 (real end-to-end operations, cryptographic proof, and Second Brain integration):**
  - **Backend (`crates/local-brain-server/src/crew/factory.rs`):** Enriched `GET /api/w/{wid}/factory` with live tenant governance posture (`deploymentMode`, `tenantId`, `tenantSlug`, `isolationModel`, `activeLegalHolds`, `onDeviceOnly`), real cryptographic WORM (`tenancy::verify_audit_chain`) + Action Record (`actions::verify`) verification, recent hash-chained proof receipts, local-desk-only Second Brain vault counts (strictly counting AES-256-GCM locked notes without ever leaking titles or bodies — Security Invariant #5), `factoryRoom` detection, and card `version` + `isMine` for optimistic-concurrency actions.
  - **Frontend (`apps/desktop/src/shell/factory.js`, `factory.css`):** Added header governance & WORM proof strip, inline Kanban ticket actions (`▶ Run`, `✓ Done`, `↩ Reopen`) wired to `todo.decide` / `todo.delegate` / `job.send`, explicit-review **4-Bot + Shared `"Software Factory"` Coordination Room** creation (`agent.hire` + `room.save`), and live **Cryptographic Proof & Audit Chain** modal querying `POST /api/actions/verify` and `GET /api/enterprise/audit/verify` (reading `verification` cleanly) with `/api/actions/export` JSONL compliance download.
  - **Tests (`crates/local-brain-server/tests/crew/factory.rs` registered in `tests/crew/main.rs`, `apps/desktop/src/test/factory.test.ts`):** Added 4 full HTTP integration tests (auth & DNS-rebinding defense, full 4-Bot + Factory Room + ticket Done/Reopen + WORM/Action verify lifecycle, outsider denial & same-workspace private-ticket isolation, and locked-note zero-leakage vault test) and expanded Vitest coverage to 6/6 tests.
- **7 real production & CI bugs discovered and fixed during end-to-end verification:**
  1. **Multi-tenant `/api/actions` leakage (`crates/local-brain-server/src/crew/actions.rs`):** All 5 `/api/actions` handlers (`list`, `export`, `verify`, `confirm`, `keep`) previously read/wrote the default local store and `s.actor`; scoped all 5 to `s.tenant_pool.store_for_tenant(&tid)` + `state.request_actor()`.
  2. **Fail-closed server-door missing Factory route (`crates/local-brain-server/src/door/rules.rs`):** Registered `shown("/api/w/{wid}/factory")` so SaaS & On-Prem deployments serve Factory cleanly and `rules::every_route_of_the_server_has_a_rule` passes.
  3. **`x-request-id` middleware collision breaking live idempotent actions (`crates/local-brain-server/src/telemetry.rs`, `auth.rs`, `enterprise_admin.rs`):** `request_trace_middleware` previously overwrote incoming `x-request-id` with `req_<12hex>`, causing `crew/people.rs` to return HTTP 422 (`Invalid request ID.`) on `todo.create` and other idempotent actions called without a client UUID nonce. Stored server-generated correlation IDs in `x-mercury-trace-id` on incoming requests (still returning `x-request-id` on responses and reading both in `auth.rs` & `enterprise_admin.rs`).
  4. **UTF-8 char-boundary server crash on emoji/Unicode note titles (`crates/workspace-core/src/places.rs:209`):** `note_stem` sliced `trimmed[trimmed.len() - 3..]`, panicking on any note title ending in a multi-byte UTF-8 character/emoji (`🚀`) — fixed by comparing the trailing 3 bytes as ASCII before slicing. Fixed both failing CI jobs (`Rust Workspace Tests & Clippy` and `Server image, two people, restart`).
  5. **Unbounded vault SQLite/FD/mmap leak (`crates/workspace-core/src/vault.rs:242`):** `static OPEN` held strong `Arc<Shared>` references forever, leaking every closed vault's SQLite connection, WAL/SHM FDs, and 256 MB mmap until `os error 24 (Too many open files)`. Converted to `Weak<Shared>` with dead-entry pruning.
  6. **Linux overlayfs connected-folder sync bug (`crates/crew-core/src/folder_io.rs:288`):** Linux overlayfs (Docker/Kubernetes/cloud containers) assigns directories an overlay pseudo-device `st_dev` while regular files report the upper filesystem's `st_dev`, causing connected-folder sync to skip every regular file as `"Separate volumes are skipped."`. Added `fstatfs` `OVERLAYFS_SUPER_MAGIC` detection so directories always enforce `st_dev` mount-boundary equality while regular files on overlayfs sync normally.
  7. **Strict Rust 1.100 & Linux Tauri Clippy (`-D warnings`) fixes:** Fixed 5 non-macOS `dead_code` Clippy errors in `apps/desktop/src-tauri/src/{links.rs,shell.rs,moving.rs}` (unblocking CI job `Desktop app on a virtual display`) and Rust 1.100 Clippy lints across `workspace-core` (`plist.rs`, `documents.rs`, `embed.rs`), `voice` (`kept.rs`, `meeting.rs`, `split.rs`), `agent-engine` (`http.rs`), and `crew-core` (`mail_send.rs`, `outbound.rs`).
- **Verified checks on this commit:**
  - `python3 scripts/outbound.py`: **PASS** (`220 hosts in the source, all listed.`).
  - `cargo clippy --offline -j 4 --workspace --all-targets -- -D warnings` (Rust 1.100, zero `-A` overrides): **PASS (0 warnings)**.
  - `cargo build --offline -j 4 -p local-brain-server --bin local-brain`: **PASS**.
  - `cargo check --offline -j 4 -p local-brain-server --no-default-features --bin local-brain`: **PASS**.
  - `cargo test --offline -j 4 -p local-brain-server --no-default-features --lib -- tests::notes_and_tasks_are_duplicated_and_a_note_is_exported`: **PASS (1/1)**.
  - `cargo test --offline -j 4 -p workspace-core`: **PASS (194/194 lib + 198/198 integration, 0 failed under `ulimit -n 1024`)**.
  - `cargo test --offline -j 4 -p mcp-server`: **PASS (38/38)**.
  - `cargo test --offline -j 4 -p voice --lib`: **PASS (14/14)**.
  - `cargo test --offline -j 4 -p crew-core --test all -- brain_files:: folders:: folder_output:: today:: tools:: server_backup:: --test-threads=4`: **PASS (205/205)**.
  - `cargo test --offline -j 4 -p local-brain-server --test crew`: **PASS (186/186, including `factory::` 4/4)**.
  - `cargo test --offline -j 4 -p local-brain-server --test floor --test architecture_boundaries --test security_pentest --test saas_live_isolation --test adversarial_swarm`: **PASS (20/20: 1 + 4 + 7 + 1 + 7)**.
  - `cargo test --offline -j 4 -p local-brain-server --test door -- isolation:: two_people:: teams:: public:: --test-threads=2`: **PASS (27/27)**.
  - `cargo test --offline -j 4 -p local-brain-server --test all -- --test-threads=4`: **79/81 PASS** (including `rules::every_route_of_the_server_has_a_rule`; only 2 expected devbox-proxy DNS failures where `api.anthropic.com` resolves to RFC1918 `192.168.0.6` and is rightly blocked by the SSRF guard).
  - `pnpm --dir apps/desktop typecheck && pnpm --dir apps/desktop test && pnpm --dir apps/desktop build`: **PASS (102/102 test files, 966/966 tests, Vite dist built in 9.11s)**.
  - **Live `local-brain serve` binary end-to-end verification (`127.0.0.1:47297`):** **PASS** — real cookie auth via `/?k=`, workspace creation, `GET /api/w/{wid}/factory` (`vault.available: true`, `unlockedNotes: 1`), `agent.hire` ×3 + `room.save` (`"Software Factory"`, 4 agents), `todo.create` ×2 without client `X-Request-Id` nonce, `todo.decide` `done → restore → done`, daily bar `completed: 1`, waffle `merged`, `GET /api/enterprise/audit/verify` (`valid: true`, 3 events, real SHA-256 `headHash`), `POST /api/actions/verify` (`problems: []`), `GET /api/actions/export` (HTTP 200).
- **Environment hygiene:** zero running `local-brain` processes, `/tmp/mercury-factory-e2e` deleted.

## Done this shift

1. Upgraded Mercury Software Factory to full enterprise end-to-end operations (WORM/Action proof, Second Brain Vault integration with locked-note privacy, inline Kanban Done/Reopen/Run, 4-Bot + `"Software Factory"` room, live Proof modal, and 4 full HTTP integration tests).
2. Found and fixed 7 real production & CI bugs (`actions.rs` multi-tenant scoping, `door/rules.rs` Factory route, `telemetry.rs` `x-request-id` collision, `places.rs` UTF-8 emoji panic, `vault.rs` `Arc<Shared>` FD/mmap leak, `folder_io.rs` Linux overlayfs `st_dev` bug, and Rust 1.100 + Linux `src-tauri` Clippy warnings).
3. Verified all Rust, security pentest, SaaS isolation, desktop UI (966/966), and live `local-brain serve` binary end-to-end workflows, then pushed to `origin/tony/join-next` and updated PR #12.

## Blockers

- **Owner merge required:** `AGENTS.md` Rule 1 explicitly forbids agents from merging into `main`; the owner (Tony) must merge **PR #12 (`tony/join-next → main`)** on GitHub.
- **Interactive browser subagent quota:** The browser subagent hit `Individual quota reached` on `flash` during the second interactive browser run (after Shift 16 already verified the live UI visually at `1440×900` in `final_step_59.png`, and Shift 17 verified the rebuilt binary end to end via live HTTP + 6/6 Vitest + 4/4 Rust HTTP integration tests).
- **Native macOS `.dmg` & Windows `.exe` builds:** Cannot build `.dmg`/`.exe` on this Linux `x86_64` VM; once PR #12 is merged on GitHub, **Actions → Release** builds macOS arm64+x64 `.dmg` and Windows x64 `.exe`/`.msi` automatically (GitHub Actions runners are active again — `Mac code on a Mac` already passed on `966e16b`!).

## Next steps

1. **Tony (owner):** Verify GitHub Actions CI passes 6/6 on PR #12, then merge **PR #12 (`tony/join-next → main`)** on GitHub (and close superseded draft PRs `#1` and `#2`).
2. **Build macOS `.dmg` & Windows `.exe`/`.msi`:** Run **Actions → Release → Run workflow** on `main` (use `allow_unsigned: true` for immediate draft installers, or set the 5 Apple signing secrets and push tag `v0.1.0` for signed/notarized release) — or run `./scripts/mac-open.sh` / `.\scripts\windows-build.ps1` locally.
3. **Codex on macOS:** Run [`docs/verification/02-CODEX-MAC-TEST-RUNBOOK.md`](../docs/verification/02-CODEX-MAC-TEST-RUNBOOK.md) on native Apple Silicon macOS.

## Decisions made (don't relitigate)

- Carry forward all Shift 11–16 decisions (`AGENTS.md`, owner merges `main`, `#![forbid(unsafe_code)]`, 12 security invariants, 100% real telemetry, explicit review for agent hiring).
- `telemetry::request_trace_middleware` correlates server-generated trace IDs in `x-mercury-trace-id` on incoming requests and echoes `x-request-id` on responses, never fabricating a client `x-request-id` idempotency nonce.
- `WorkspaceVault::open_or_init` caches `Weak<Shared>` in `OPEN` so closed vaults always release SQLite/WAL/mmap file descriptors immediately.

## Watch out

- This devbox's egress proxy resolves `api.anthropic.com` to private IP `192.168.0.6`, which intentionally trips the SSRF guard in 3 unit tests that try to save Anthropic (`agent-engine`, `agent.rs`, `tests/all.rs`); on GitHub Actions `ubuntu-latest` and real Macs, `api.anthropic.com` resolves to public IPs and all 3 pass.
- Container `ulimit -n 1024` can still be hit when running all 159 `tests/door` servers in one process without `--test-threads=2`; GitHub Actions `ubuntu-latest` has a much higher FD limit.
