# Mercury: detailed plan to finish

Goal: every remaining part of Mercury ported, reviewed, tested, built as a Mac app, installed in Applications and proven in the live app. Read `_relay/HANDOFF.md` first for what is already done. Each step lists files, work, proof.

Rules for every step: read `AGENTS.md`, `docs/rebuild/CONTRACTS.md` and `_relay/plans/AGENT-BRIEF.md`. Failing test first. No new dependencies, builds are offline. Never weaken a test. One writer per set of files. A person who did not write the change reviews it.

## Step 1. Merged code green
- Proof: the commands in "Checks" below, for `crew-core` and `local-brain-server`, plus `cd apps/desktop/src-tauri && cargo test --offline server::` and Clippy there.
- `cargo` changes `apps/desktop/src-tauri/Cargo.lock` because crates gained existing dependencies. Commit it.
- Commit: review fixes, fixed local port 47200 to 47209, CSP for the Mac bridge, release tag check, docs.

## Step 2. Merge the three open branches
Worktrees under `target/swarm/`. Their work is NOT committed. Commit it on its own branch first, then merge into `tony/mercury-finish`. `_relay/tools/union.py` solves conflicts that only add module lines. The order of `module::MODULES` matters: follow the comment above it.

| Worktree, branch | Work | Must be true before merging |
|---|---|---|
| `web`, `tony/swarm-web` | Website reading, site policy, browsing, updates, imports. Empties `crew-core/src/links.rs` | A test hung for 3 hours in `the_reader_checks_the_room_and_membership_before_and_after_a_load` (`tests/crew/web.rs:144`). Cause found and every wait has a time limit. `links.rs` is deleted |
| `vault`, `tony/swarm-vault` | Note locking, quarantine, exports, large archives | All its tests pass. Merge before Step 3, it edits `vault.rs` |
| `secrets`, `tony/swarm-secrets` | The six security items below | Each has a test that fails without the fix |

Security items:
1. CRITICAL. `local-brain-server/src/custom_mcp.rs` near 228 and `guard/src/secrets.rs`: hand-written `url_sealed` text in `.rain/custom_mcp.json` is trusted, so a vault editor can send a saved MCP token to their own server. Bound text is trusted only when it was really sealed, and the opened address must have the origin of `server.url`. Check every caller of `open_bound` and `open_secret`, and copying a sealed value between fields.
2. HIGH. `custom_mcp.rs` near 127: redact `status` before masking `url`, or an old error text keeps a token.
3. `oauth.rs`: an empty broker field must not clear a shared broker that is not approved on this computer. Show it as unapproved.
4. `secrets.rs` `move_vault_key`: moving the key out of a synced vault must not lock out a second computer.
5. `oauth.rs` disconnect loads the file before deleting tokens. `enterprise.rs` `load`: a damaged file is an error, never "signed out".
6. `.rain/providers.json` and `app-directory` connections: an address that is not on this computer must have been entered here before anything is sent to it.

## Step 3. Tidy folders
Specification: `docs/rebuild/FOLDERS.md`. Today `vault.rs` writes every note to `Notes/`, and the folder is only a line in the file.
1. New `crates/workspace-core/src/places.rs`: one function decides where a note goes, `Notes/<folder>/<title>.md`. It handles unsafe names, names that differ only in case, numbering, and files that are away in a cloud service.
2. `vault.rs`: `save_note_held`, `move_note_folder`, `move_folder` and imports ask it. Moving renames the file first, then writes the folder line. Never overwrite. Remove a folder Mercury emptied when only `.DS_Store` is left.
3. Reading: the place on disk wins, except a file directly in `Notes/` that has a folder line.
4. "Tidy folders": preview, move, undo. One row in Settings, Storage. Existing notes never move without a click.
5. Split `vault.rs` (2,265 lines) into note, folder and parsing modules in a separate commit without behaviour change.
6. Tests: every way to add context (write, import, sync, zip, agent, MCP) lands in the right place; importing twice makes no duplicate; a crash between rename and write loses nothing; links, search, versions, attachments and trash survive a move; symbolic links and `..` cannot leave the vault; undo.

## Step 4. Gaps to close or state openly
- Folder choice for connected folders exists only as command line flags (`--brain-folder`, `--save-folder`). The Mac app needs a setting.
- `skill.save` has no action in `crew-core`. Check the reference and port it if the interface calls it.
- Not ported: pictures of PDF pages, text recognition in PDFs, reading GIF pictures. Refused in plain words today.
- With a system proxy the DNS guard is bypassed. An MCP token inside an address path is stored as plain text. A crash can leave `.mercury-<job>.part`.
- Large modules to consider after Step 3: `app-directory/src/connections.rs`, `local-brain-server/src/oauth.rs`, `workspace-core/src/hindsight.rs`. Split only what is tangled.

## Step 5. Independent review
One reviewer each for: web, vault, security and folders. Give the diff and the rules, not the author's opinion. Confirm each finding in the code, write a failing test, fix.

## Step 6. Full tests
All of "Checks" for the whole workspace, `src-tauri` tests and Clippy, interface checks. Six speech tests need `ggml-tiny.en.bin` (78 MB). Tony has not approved that download: report them as not run.

## Step 7. Build, install, open
1. Interface: `pnpm --dir apps/desktop install --frozen-lockfile`, then `pnpm --dir apps/desktop tauri build`.
2. Result: `apps/desktop/src-tauri/target/release/bundle/macos/Mercury.app` and `bundle/dmg/`.
3. Tony approved (22 Dec 2026) installing to `/Applications/Mercury.app` and opening it. Nothing was installed there before. If something is there now, look at what it is first.
4. Signed for this Mac only (`signingIdentity: "-"`). Other Macs will block it. Real distribution needs Tony's Apple Developer certificate.

## Step 8. Live test
`_relay/plans/LIVE-TEST-PLAN.md`.

## Step 9. Ship
Push `tony/mercury-finish`, open a pull request against `main` that names draft PR 2. Tony merges. GitHub Actions is blocked by the account's budget, which only the owner can raise, so CI has not run. Fill in `docs/rebuild/PARITY.md` and `ACCEPTANCE.md` only with evidence.

## Checks
```bash
JOBS=3 PAR=2 python3 _relay/tools/fast.py --workspace
cargo clippy --offline -j 3 --workspace --all-targets -- -D warnings
(cd apps/desktop && node_modules/.bin/tsc --noEmit && node_modules/.bin/vitest run && node_modules/.bin/vite build)
```
`fast.py` turns the Keychain off and keeps test data in `target/`. Run it from the repository root. It skips the speech tests and says so.

## Decisions for Tony
1. `hover` holds unsafe Mac code outside `macos-bridge`. Keep or move.
2. macOS 14 as the minimum.
3. No Windows or Linux installers.
4. Download of the speech model for tests.
5. The GitHub Actions budget, and an Apple certificate.
