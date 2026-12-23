# Independent Audit & Conflict-Free Execution Report (`2cb1227` -> `neon/relay-exec`)

- **Base commit audited:** `origin/tony/mercury-finish` (`2cb1227`, "Update the handoff after the first push")
- **Execution branch (isolated local Linux VM):** `neon/relay-exec` (no push, no merge; `_relay/HANDOFF.md` left untouched while Claude Code session `928f5ae3` holds `status: in-progress`)
- **Environment:** Remote Ubuntu 24.04 Linux devbox, Rust 1.100, Node 22 / pnpm. Local Mac worktrees (`target/swarm/web`, `target/swarm/vault`, `target/swarm/secrets`) are not on GitHub and were intentionally not raced (`vault.rs`, `custom_mcp.rs`, `secrets.rs`, `oauth.rs`, `enterprise.rs`, and `links.rs` were left strictly read-only).

## 1. Baseline Findings on `2cb1227` (Before Fixes)
Running `FINISH-PLAN.md` Step 1 / Step 6 checks verbatim on `2cb1227`:
- `python3 _relay/tools/fast.py --workspace`: **1,161 passed, 14 failed, 20 ignored** (53 binaries).
  - **10 real Linux/CI failures in `crates/crew-core/src/folder_io.rs:254`**: `meta.device != self.device` ran on regular files, not only subdirectories. On Linux overlayfs (Docker/CI runners), directories report the overlayfs virtual `st_dev` (`23`) while regular files created inside report the upper-layer `st_dev` (`24`), causing every regular file (including `Costs.txt`) to be skipped as `"Separate volumes are skipped."`.
  - **1 real test failure in `crates/local-brain-server/tests/crew/money.rs:106`**: `todos_are_created_edited_delegated_and_cleared` passed pre-`todo.clear` `next` (`version: 1`) into `todo.followup`, receiving `409 Conflict` instead of testing the `422 "Choose an overdue promise to you."` check (`mail.rs:290-292`).
  - **3 sandbox-DNS failures (not bugs)**: this VM's egress proxy resolves `api.anthropic.com` to RFC1918 `192.168.0.6`, which `guard::net::validate_outbound_url_ssrf` correctly blocks (`agent-engine/tests/engine/registry.rs:211`, `local-brain-server/tests/models.rs:137`, `local-brain-server/src/agent.rs:684`).
- `cargo clippy --offline --workspace --all-targets -- -D warnings`: **9 errors on Rust 1.100**:
  - `crates/workspace-core/src/connectors/documents.rs:126` (`chunks_exact(2)` -> `as_chunks::<2>()`)
  - `crates/workspace-core/src/embed.rs:93` (`chunks_exact(4)` -> `as_chunks::<4>()`)
  - `crates/voice/src/meeting.rs:301` (`needless_range_loop`), `:378` (`chunks_exact`)
  - `crates/voice/src/split.rs:88` (`chunks_exact`)
  - `crates/agent-engine/src/http.rs:131,148,167` (`result_large_err`)
  - `crates/agent-engine/src/cli.rs:174` (`reversed_empty_ranges`: `0..if cfg!(target_os = "macos") { 20 } else { 0 }` fails on Linux).
- Desktop (`apps/desktop`): `tsc --noEmit` 0 errors, `vitest run` **10/10 files (110/110 passed)**, `vite build` passed.

## 2. Independent Verification of Step 2 Security Items on `2cb1227` (Read-Only)
Confirmed the following findings remain open on `2cb1227` and are owned by `target/swarm/secrets` on Tony's Mac:
1. **CRITICAL (`crates/guard/src/secrets.rs:161,195-200` + `crates/local-brain-server/src/custom_mcp.rs:234-237`)**: `open_secret` returns plaintext strings verbatim if they lack `rain-lock-v1:` / `keychain:` prefixes. A crafted plaintext `"url_sealed": "mercury-bound:1\nhttps://trusted\nhttps://attacker"` passes `open_bound` and redirects the bound `bearer_token` to the attacker's host.
2. **HIGH (`crates/local-brain-server/src/custom_mcp.rs:127-128`)**: `server.url = shown(&server.url)` strips `?query` before `without_query(..., &server.url)` scrubs `server.status`, leaving any query-string secret inside `server.status` unredacted.

## 3. Conflict-Free Execution Landed on `neon/relay-exec`
1. **Step 3 Standalone Path Engine (`crates/workspace-core/src/places.rs`, exported in `lib.rs`):**
   - Implements every rule in `docs/rebuild/FOLDERS.md` with `#![forbid(unsafe_code)]` and zero new dependencies:
     - `normalize_folder`, `folder_for_source` (`Notes/<App>/<remote folder>/Title.md`), `dir_rel`, `is_in_folder`.
     - `note_place`: single source of truth for `Notes/<folder>/<Title>.md` handling unsafe/reserved OS filenames, case-only collisions (`Plan.md` vs `plan.md`), numbering, in-place preservation, iCloud `.Name.md.icloud` placeholders, and symlink-escape refusal.
     - `folder_from_disk`: disk wins for subfolders; root `Notes/*.md` preserves frontmatter folder (crash-safe between rename and frontmatter write).
     - `move_note_file` (non-clobbering `hard_link` + `remove_file` with `.icloud` & symlink refusal) + `prune_empty_dirs` (removes folders with only `.DS_Store`, never removes `Notes/`).
     - `plan_tidy` / `apply_tidy` / `undo_tidy` for "Tidy folders" preview, move, and undo.
   - Verified by 6 unit tests in `places::tests` (**6/6 passed**). Ready for `vault.rs` integration immediately after `swarm-vault` merges.
2. **Step 4 & Step 1 Conflict-Free Fixes:**
   - **SSRF system-proxy bypass (`crates/guard/src/net.rs:76`)**: added `.no_proxy()` to `client_builder()` + subprocess trap-proxy test `client_builder_ignores_system_proxy_env_vars` (**5/5 `guard::net` tests passed**).
   - **Connected folder Linux overlayfs & `.mercury-*.part` crash cleanup (`crates/crew-core/src/folder_io.rs`)**:
     - Checked `meta.device != self.device` on directories (`if meta.directory`), fixing all 10 overlayfs folder/folder_output failures while retaining separate-volume mount blocking.
     - Added `sweep_parts` and automatic pre-publish cleanup of stale `.mercury-*.part` regular files (skipping symlinks and user files) + regression test `stale_mercury_part_files_are_swept_without_touching_user_files_or_links` (**10/10 `folder_output`, 9/9 `folders` passed**).
   - **Stale version in `crates/local-brain-server/tests/crew/money.rs:106`**: reloaded `next` after `todo.clear` before testing `todo.followup` `422` refusal (**48/48 `local-brain-server --test crew` passed**).
   - **Step 4 `skill.save` check**: verified `skill.save` is ALREADY implemented in `crates/crew-core/src/agents.rs:558`, matches `apps/desktop/src/shell/skills.js:96`, and is covered by `crates/crew-core/tests/people/roster.rs:143,189`.
   - **Rust 1.100 Clippy cleanliness**: resolved all 9 workspace Clippy errors (`documents.rs`, `embed.rs`, `voice/meeting.rs`, `voice/split.rs`, `agent-engine/http.rs`, `agent-engine/cli.rs`).

## 4. Post-Fix Verification Results on `neon/relay-exec`
| Command | Result |
| --- | --- |
| `JOBS=4 PAR=4 python3 _relay/tools/fast.py --workspace` | **1,180 passed**, 3 failed (sandbox DNS `api.anthropic.com -> 192.168.0.6` only), 20 ignored (53 binaries) |
| `cargo clippy --offline -j 4 --workspace --all-targets -- -D warnings` | **PASS** (0 warnings, 0 errors) |
| `cd apps/desktop && ./node_modules/.bin/tsc --noEmit` | **PASS** |
| `cd apps/desktop && ./node_modules/.bin/vitest run` | **10/10 files, 110/110 passed** |
| `cd apps/desktop && ./node_modules/.bin/vite build` | **PASS** |

## 5. Integration Note: Separate Local Branch `claude/vibrant-rubin-t84tr2` (`365aab8`)
Prior to picking up `tony/mercury-finish`, this VM also built and Chromium-verified the Mercury 0.2.0 visual/Field Guide features on local branch `claude/vibrant-rubin-t84tr2` (`365aab8`):
- 0.2.0 pure-black/graphite `DESIGN.md` palette, Rain `/mark.svg`, 3D monochrome Cortex Brain (`BrainStudioView`, `NeuralBrainCanvas`), Today (`TodayView`), Recall (`RecallView`), grouped Mind rail.
- Field Guide features with Rust + Vitest + live Chromium E2E tests: `G-Orb` (`DropOrb.tsx`), `G-Style` (`workspace-core/src/style.rs` + `WritingStyleView.tsx`), `G-Share` (`local-brain-server/src/share.rs` + `ConnectionsView.tsx`), `G-Listen` VTT/SRT/TXT/MD import preview (`meetings.rs` + `MeetingsView.tsx`), and `H-Speak` (`speech.ts`).
Those commits remain preserved on `claude/vibrant-rubin-t84tr2` for clean cherry-picking onto `tony/mercury-finish` after Step 2 merges complete.
