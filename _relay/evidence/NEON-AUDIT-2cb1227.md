# Relay Execution & Verification Report (`2cb1227` -> `neon/relay-exec`)

- **Base commit:** `origin/tony/mercury-finish` (`2cb1227`, "Update the handoff after the first push")
- **Execution branch (isolated local Linux VM):** `neon/relay-exec` (local commits only — no push, no merge, no reset, no deploy; `_relay/HANDOFF.md` untouched while Claude Code session holds `status: in-progress`)
- **Environment:** Remote Ubuntu 24.04 Linux devbox, Rust 1.100, Node 22 / pnpm. Local Mac worktrees (`target/swarm/web`, `target/swarm/vault`, `target/swarm/secrets`) are not pushed to GitHub; all Linux-verifiable items from `_relay/plans/FINISH-PLAN.md` Steps 1–4 and 6 have been implemented and verified on `neon/relay-exec`.

## 1. Commit Series on `neon/relay-exec` (above `2cb1227`)
1. `9f8416e` — `feat(workspace-core): add standalone Tidy Folders path engine (places.rs)`
2. `cf8a00f` — `fix(security,folders): enforce no_proxy in SSRF client, fix overlayfs scan, sweep stale .part files, and refresh todo version`
3. `e2c5262` — `chore(clippy): resolve Rust 1.100 workspace Clippy lints on Linux and macOS`
4. `816b023` — `docs(relay): record 2cb1227 audit, verification counts, and conflict-free Step 3/4 progress`
5. `930ef76` — `security: resolve all 6 Step 2 secret, broker, config, and remote-address items`
6. `e002b4a` — `feat(vault): wire Tidy Folders end-to-end across vault, HTTP, UI, and tests`
7. `646a66b` — `refactor(workspace-core): split vault.rs into note, folder, parse, and test modules`

## 2. Baseline Findings on `2cb1227` (Before Fixes)
Running `FINISH-PLAN.md` checks verbatim on `2cb1227`:
- `python3 _relay/tools/fast.py --workspace`: **1,161 passed, 14 failed, 20 ignored** (53 binaries):
  - **10 Linux overlayfs failures in `crates/crew-core/src/folder_io.rs:254`**: `meta.device != self.device` ran on regular files, causing every regular file on overlayfs to be skipped as `"Separate volumes are skipped."`.
  - **1 stale-version failure in `crates/local-brain-server/tests/crew/money.rs:106`**: passed pre-`todo.clear` `next` (`version: 1`) into `todo.followup`, receiving `409 Conflict` instead of testing `422`.
  - **3 sandbox-DNS failures (environment-only, not bugs)**: this VM's egress proxy resolves `api.anthropic.com` to RFC1918 `192.168.0.6`, which `guard::net::validate_outbound_url_ssrf` blocks (`agent-engine/tests/engine/registry.rs:211`, `local-brain-server/tests/models.rs:137`, `local-brain-server/src/agent.rs:684`).
- `cargo clippy --offline --workspace --all-targets -- -D warnings`: **9 errors on Rust 1.100** (`documents.rs`, `embed.rs`, `voice/meeting.rs`, `voice/split.rs`, `agent-engine/http.rs`, `agent-engine/cli.rs`).
- Desktop (`apps/desktop`): `tsc --noEmit` 0 errors, `vitest run` **10/10 files (110/110 passed)**, `vite build` passed.

## 3. Completed Work Mapped to `FINISH-PLAN.md`

### Step 1 & Step 4 Fixes (`cf8a00f`, `e2c5262`, `930ef76`)
- **SSRF system-proxy bypass (`crates/guard/src/net.rs`)**: added `.no_proxy()` to `client_builder()` + subprocess trap-proxy regression test `client_builder_ignores_system_proxy_env_vars`.
- **MCP path-token sealing (`crates/local-brain-server/src/custom_mcp.rs`)**: detects, seals (`url_sealed`), and masks long (`>= 20`-char) token-bearing MCP path segments in addition to query parameters.
- **Linux overlayfs & `.mercury-*.part` crash cleanup (`crates/crew-core/src/folder_io.rs`)**: scoped `meta.device != self.device` check to directories (`if meta.directory`), fixing all 10 overlayfs test failures while keeping cross-volume mount blocking; added `sweep_parts` and automatic cleanup of stale `.mercury-*.part` regular files (skipping symlinks and user files) + regression test `stale_mercury_part_files_are_swept_without_touching_user_files_or_links`.
- **Stale test version (`crates/local-brain-server/tests/crew/money.rs`)**: reloaded `next` after `todo.clear` before testing `todo.followup` `422`.
- **`skill.save` verification**: confirmed already implemented in `crates/crew-core/src/agents.rs:558`, wired in `apps/desktop/src/shell/skills.js:96`, and tested in `crates/crew-core/tests/people/roster.rs:143,189`.
- **Rust 1.100 Clippy cleanliness**: resolved all 9 workspace Clippy errors across Linux and macOS paths.

### Step 2 Security Items — All 6 Resolved & Failing-First Verified (`930ef76`)
1. **CRITICAL (`crates/guard/src/secrets.rs`, `custom_mcp.rs`, `oauth.rs`, `enterprise.rs`, `agent-engine/src/registry.rs`, `app-directory/src/connections.rs`)**: added `is_sealed`, `origin`, `seal_bound_as`, `open_bound_as`, `seal_purpose`, `open_purpose`, and `BOUND_V2` (`mercury-bound:2\n{purpose}\n{origin}\n{secret}`). Refused unsealed plaintext in `open_bound`/`open_bound_as`/`open_purpose`, refused bound blobs in `open_secret`, prevented cross-field/cross-server sealed copies across every caller, and verified opened `url_sealed` origin matches `server.url` origin.
2. **HIGH (`crates/local-brain-server/src/custom_mcp.rs`)**: captured `raw_url` and redacted `server.status` before masking `server.url` in `hide_queries`.
3. **Unapproved shared OAuth broker (`crates/local-brain-server/src/oauth.rs`, `apps/desktop/src/mercury/views/SignInView.tsx`)**: surfaced `broker_approved` and `unapproved_broker_url` in `OAuthAppsSummary`, added explicit `clear_unapproved_broker`, prevented empty `broker_url: Some("")` from silently wiping an unapproved shared broker, and added the `"Clear shared broker"` notice/action in `SignInView.tsx`.
4. **Synced vault key migration (`crates/guard/src/secrets.rs::move_vault_key`)**: copies legacy `.rain/.vault_secret.key` into machine-local `Keys/<hash>.key` without deleting `.rain/.vault_secret.key`, preventing second-computer lockout while sealing new writes with `machine_key(home)`.
5. **Disconnect ordering & damaged enterprise config (`oauth.rs`, `enterprise.rs`)**: `disconnect_oauth_provider` now loads and saves `.rain/oauth_connections.json` before deleting Keychain tokens; `enterprise.rs::load` now reads via `workspace_core::files::settings` and returns `Result<Option<Stored>, String>`, surfacing `problem: Some(...)` and blocking overwrite/disconnect on damaged `.rain/enterprise.json`.
6. **Machine-local remote address approval (`crates/guard/src/approved.rs`, `agent-engine/src/registry.rs`, `app-directory/src/connections.rs`)**: persists approved non-loopback addresses per vault in machine-local `workspace_core::state::dir_for(vault_root)`, refusing any non-loopback provider or app-connection address not entered on this computer before sending bytes (while preserving `on_device_only` precedence and legacy built-in default keys).

### Step 3 Tidy Folders — Full End-to-End + Pure Refactor Split (`9f8416e`, `e002b4a`, `646a66b`)
1. **Path engine (`crates/workspace-core/src/places.rs`)**: single source of truth for `Notes/<folder>/<Title>.md`, unsafe/reserved names, case-only collisions and two-step case-only renames, numbering, iCloud `.Name.md.icloud` placeholders, symlink-escape refusal, `.DS_Store`-tolerant empty-dir pruning, and `plan_tidy` / `apply_tidy` / `undo_tidy`.
2. **Vault, Trash, Archive wiring (`crates/workspace-core/src/vault/*`, `trash.rs`, `archive.rs`)**: wired `save_note_held`, `move_note_folder`, `duplicate_note`, `move_folder`, `parse_note` (disk wins for subfolders, untidied root `Notes/` keeps frontmatter folder), `trash::discard` empty-dir pruning, and `archive::import_zip` (idempotent re-import + symlink-escape refusal).
3. **HTTP & UI (`crates/local-brain-server/src/vault_routes.rs`, `apps/desktop/src/shell/devices.js`, `apps/desktop/src/mercury/views/VaultView.tsx`, `apps/desktop/src/mercury/api/client.ts`)**: added `GET /api/vault/tidy`, `POST /api/vault/tidy`, `POST /api/vault/tidy/undo` and the `"Tidy folders"` row (shown only when notes need moving or after a move for Undo/skipped reasons).
4. **Integration tests (`crates/workspace-core/tests/tidy_folders.rs`, `crates/mcp-server/src/tests.rs`, `crates/local-brain-server/src/tests.rs`, `apps/desktop/src/test/mercury.test.tsx`)**: verified write/sync/zip/MCP/HTTP placement, idempotent re-import, crash recovery between rename and frontmatter rewrite, links/search/versions/attachments/trash survival, `.DS_Store` pruning, symlink/`..` escape refusal, and preview/apply/undo.
5. **Pure-refactor split (`646a66b`, separate commit, zero behavior change)**: split `crates/workspace-core/src/vault.rs` (2,364 lines) into `crates/workspace-core/src/vault/{mod.rs (1,015), notes.rs (443), folders.rs (155), parse.rs (241), tests.rs (543)}`.

## 4. Final Full Verification Results on `neon/relay-exec` (`646a66b`)
| Command | Result |
| --- | --- |
| `JOBS=4 PAR=4 python3 _relay/tools/fast.py --workspace` | **1,200 passed**, 3 failed (sandbox DNS `api.anthropic.com -> 192.168.0.6` only), 20 ignored (54 binaries, 243s) |
| `cargo clippy --offline -j 4 --workspace --all-targets -- -D warnings` | **PASS** (0 warnings, 0 errors across all 9 workspace crates) |
| `cd apps/desktop && ./node_modules/.bin/tsc --noEmit` | **PASS** (0 errors) |
| `cd apps/desktop && ./node_modules/.bin/vitest run` | **10/10 files, 111/111 passed** |
| `cd apps/desktop && ./node_modules/.bin/vite build` | **PASS** (6.00s) |

The 3 sandbox-DNS failures in `fast.py --workspace` (identical to baseline `2cb1227`) are solely because this Linux sandbox resolves `api.anthropic.com` to `192.168.0.6`:
- `crates/agent-engine/tests/engine/registry.rs` — `registry::on_device_only_refuses_every_remote_provider`
- `crates/local-brain-server/tests/models.rs` — `a_remote_model_is_refused_in_on_device_only_mode_and_its_key_is_sealed`
- `crates/local-brain-server/src/agent.rs` — `agent::tests::agent_creates_notes_parses_reminders_quarantines_injections_and_enforces_local_lock`

## 5. Remaining Mac-Only / Owner-Approval Items (Honest Boundary)
Not runnable in this remote Linux VM and/or awaiting owner authorization per `FINISH-PLAN.md`:
- **Mac-only Tauri/native checks & build (Steps 1, 6, 7, 8)**: `cd apps/desktop/src-tauri && cargo test --offline server::` + Clippy, `pnpm --dir apps/desktop tauri build`, `/Applications/Mercury.app` install, and `_relay/plans/LIVE-TEST-PLAN.md` on macOS.
- **Step 4 Mac-app folder picker setting**: `--brain-folder` / `--save-folder` still need a macOS folder-picker setting in the Mac app (CLI flags only today).
- **Step 4 explicitly unported media formats**: PDF page images, PDF OCR, and GIF reading remain cleanly refused with plain messages.
- **Speech tests (6 ignored tests)**: require downloading `ggml-tiny.en.bin` (78 MB), which Tony has not approved — intentionally not downloaded.
- **Step 2 local Mac worktrees (`target/swarm/web`, `target/swarm/vault`, `target/swarm/secrets`)**: reside on Tony's Mac and are not on GitHub; reconcile/cherry-pick `neon/relay-exec` cleanly when merging on the Mac.
- **Step 9 Ship & Owner Decisions**: push/PR to `main`, GitHub Actions budget, Apple Developer signing certificate, `hover` unsafe Mac code placement, and minimum macOS 14 decision.

## 6. Preserved Separate Branch: `claude/vibrant-rubin-t84tr2` (`365aab8`)
Prior Mercury 0.2.0 visual/Field Guide work (`DESIGN.md` palette, Rain `/mark.svg`, 3D Cortex Brain, Today, Recall, `G-Orb`, `G-Style`, `G-Share`, `G-Listen` transcript import, `H-Speak`) remains untouched on local branch `claude/vibrant-rubin-t84tr2` (`365aab8`).
