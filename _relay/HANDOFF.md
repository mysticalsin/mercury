# HANDOFF: Mercury

**From:** Claude Code (Opus, lead of a swarm of Sonnet builders) · **When:** 24 Dec 2026, 03:05 Toronto · **Shift 9**

## Goal

Every ticket of `_relay/plans/brain-and-backend/README.md` that does not wait for the owner is joined with its tests; the acceptance rows it names are tried and written down; two people used one server for a day with one Mac off; a restore was done by the guide; what could not be proven is named.

## Where the code is

- Repository: GitHub `mysticalsin/mercury`, private. **Push only there, never to Azure** (a push lock refuses anything else: `scripts/pre-push`).
- `tony/join-all` = the newest joined state (35 of 65 tickets; 21 are still to build, 9 wait for the owner or come at the end; see the state column of the plan). `tony/join-seventh` = `b39420f` = fixed base of the running lanes, do not move it.
- `main` is merged by the owner only.

## Proven, with output

- Complete check of `b39420f`: Rust `binaries 47, failed 0; 2418 passed, 0 failed, 22 ignored`; interface `Tests 737 passed (737)`; Mac shell 75 passed; Clippy without a word for the workspace and for the Mac shell.
- The Mac app of `b39420f` is built and installed in `/Applications` (signature valid, identical to the build). A test copy opened the data of older versions, 0.0 % CPU at rest.
- The built Mac app connected to a real server program with a one-time code, appeared there as "Mercury on a Mac", the code was refused a second time, Disconnect signed it out.
- Two people on one server: see `_relay/evidence/RESULTS.md`.

## Running

| Lane | Tickets | Worktree (`target/swarm/`) | Branch |
| --- | --- | --- | --- |
| server-ship | S9, S10 | `web` | `tony/t-server-ship` |
| today | B8, B9 | `folders` | `tony/t-today` |

## Next steps

1. Join the two lanes when their fixer is done (merge into `tony/join-all`, then `python3 -I _relay/tools/one-program.py`, Clippy for the workspace **and** `apps/desktop/src-tauri`, interface with its real build, tests).
2. Start from `tony/join-seventh`, one worktree each (branches exist): `in-step` (C6), `server-apps` (S8, S11, L6), `to-company` (C2, C5), `ask-meetings` (M7, M6), `call-help` (M13), `phone` (C4), `stay-true` (B7, B10), `before-calls` (M9, M10). Each is built by one agent, reviewed by a second, settled by a third.
3. Then L1 (needs B8), C3 (needs S10), S13 (load, security review, guide), R4 (use every page as a person would).
4. Complete check, Mac build, install, pull request. The owner merges.

## Rules that tests enforce

- Never `config.user` in `crew-core/src` or `local-brain-server/src`; ask `at_desk`, `desk_person`, `notes_of`, `run_vault`.
- Every address of the server has one line in `crates/local-brain-server/src/door/rules.rs`.
- In the interface `src/place.ts` alone knows whether this is a server.
- New test files need `mod name;` in `tests/all.rs`.

## Waits for the owner

- Where the first real server lives, which model it uses and its monthly limit (D1, D2).
- GitHub's own checks cannot start: "an Actions budget is preventing further use".
- The container image was never built: that needs a yes to download its base images, or GitHub's checks.
- Delete two old build folders (48 GB): `target/debug` and `apps/desktop/src-tauri/target/debug` of the main worktree.

## Executed side effects, never repeat blindly

- Pushed branches: `tony/join-all`, `tony/join-two`, `tony/join-server`, `tony/integration` and the lane branches named in the plan.
- `/Applications/Mercury.app` replaced three times; the older apps are kept in the lead's scratch folder.
- Nothing was deployed, no account was made, nothing was merged into `main`.
