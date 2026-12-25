# HANDOFF: Mercury

**From:** Claude Code (Opus, lead of a swarm of Sonnet builders) · **When:** 25 Dec 2026, 01:55 Toronto · **Shift 11**

## Goal

Every ticket of `_relay/plans/brain-and-backend/README.md` that does not wait for the owner is joined with its tests; the acceptance rows it names are tried and written down; two people used one server for a day with one Mac off; a restore was done by the guide; what could not be proven is named.

## Where the code is

- Repository: GitHub `mysticalsin/mercury`, private. **Push only there, never to Azure** (`scripts/pre-push` refuses anything else).
- `tony/join-all` = the newest **completely checked** state (`9cdf3873` with all 22 repair packages, or newer).
- `tony/join-next` = the newest state. New in it: the repairs of three reviewers, passwords in one's own notes, the second round of the hosting guide, what rests after a restore, evidence. Checked so far: the whole interface (`956 passed`), Clippy for the changed crates, 141 Rust tests of what changed.
- **A script on the owner's Mac waits for power (its charger gives 8 W) and for 15 GB of free disk space. Then it does steps 1 to 5 below by itself**, moves `tony/join-all` and `tony/join-two` when all is green, and writes what came out as the last section of `_relay/evidence/RESULTS.md`. Without such a section it has not run to its end.
- 55 of 65 tickets joined. S13 and R4 (proof) are nearly done. Eight wait for the owner: M8, M11, M12, S14, S15, R1, R2, R3.
- `main` is merged by the owner only.

## Proven, with output

- `9cdf3873`: interface `Tests 951 passed (951)`; Rust `60 programs, 2957 passed, 0 failed, 22 ignored`; Mac shell 72, 2, 3; Clippy without a warning.
- Security review: 102 findings, 102 closed (`_relay/evidence/SECURITY-REVIEW.md`). Use by hand: 211 faults, 4 open (`_relay/evidence/USED.md`).
- The hosting guide followed twice by people who had nothing else; a restore worked on the page and by command (`_relay/evidence/RESULTS.md`).
- 25 people on one server: 4 % of one core, 173 MB at most.
- Installed `/Applications/Mercury.app` is still the old build of `aaef4ad`.

## The ten-hour day

Two people used one server for ten hours with one Mac off: nothing missing, no fault (`_relay/evidence/RESULTS.md`). It ran on `5653695`, updated to `c1abedf` at half-time, not on the newest code.

## Next steps

1. Complete check of `tony/join-next` (needs a real charger and 18 GB of free disk):
   - `cargo build --offline -p local-brain-server --bin local-brain` first (tests start it), then `cargo clippy --offline --workspace --all-targets -- -D warnings` and `cargo test --offline --workspace --no-fail-fast`
   - the same Clippy and test commands in `apps/desktop/src-tauri` (a workspace of its own)
   - in `apps/desktop`: `npx tsc --noEmit`, `npx vitest run`, `npx vite build`
2. Green: `tony/join-all` and `tony/join-two` to that commit, push to `mysticalsin/mercury`.
3. Look at every page once with `_relay/tools/look.mjs` (its new check finds a part that lies over the next one), also with the largest text on a phone.
4. `in_step_random` for some hours in release mode; all Rust tests once with `TZ=Pacific/Kiritimati` and once with `TZ=Pacific/Pago_Pago`.
5. Mac app: `apps/desktop`, `tauri build --bundles app`; try it with `scripts/mac-try.sh <empty folder>`; install only when `/Applications/Mercury.app` is not open; keep the old one.
6. Pull request to `main`. The owner merges.
7. After that: `_relay/plans/open-repairs/README.md`, from the top.

## Decided

- A password written in one's own note stays when it is saved; it is blanked in all that leaves (agents, models, AI tools, exports, the company). Keys of a known form are still not kept.
- After a restore nothing starts by itself until the owner presses "Start the schedules": schedules, automations, waiting work, website checks, copies of accounts, mail.

## Rules that tests enforce

- Never `config.user` in `crew-core/src` or `local-brain-server/src`; ask `at_desk`, `desk_person`, `notes_of`, `run_vault`.
- Every address of the server has one line in `crates/local-brain-server/src/door/rules.rs`; `src/place.ts` alone knows whether this is a server; new test files need `mod name;` in `tests/all.rs`.
- A test program or `local-brain` started directly from a build folder needs `MERCURY_KEYCHAIN=off MERCURY_STATE_DIR=<folder> HOVER_DATA_DIR=<folder>`, or it touches the real Keychain and settings.

## Waits for the owner

- D1 (where the first real server lives) and D2 (its model, who pays, the monthly limit).
- A yes to download `rusqlite` 0.39.0 with its SQLite (about 5.3 MB, crates.io): the bundled SQLite 3.50.2 has the published WAL-reset fault, repaired in 3.51.3.
- GitHub's Actions budget; a yes to download container base images (the image was never built); an Apple certificate.
- The other questions stand in the plan and in `open-repairs/README.md`.

## Executed side effects, never repeat blindly

- Pushed branches: `tony/join-all`, `tony/join-next`, `tony/join-two`, `tony/join-server`, `tony/integration` and the lane branches named in the plan.
- `/Applications/Mercury.app` replaced four times; the older apps are kept in the lead's temporary folder.
- About 6,600 test entries named `dev.rain.mercury` lie in the owner's login Keychain (lead's repeat scripts, 24 Dec); the owner was asked whether to remove them and has not answered.
- Nothing was deployed, no account was made, nothing was merged into `main`.
