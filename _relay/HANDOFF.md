# HANDOFF: Mercury

**From:** Claude Code (Opus, lead of a swarm of Sonnet builders) · **When:** 24 Dec 2026, 15:13 Toronto · **Shift 10**

## Goal

Every ticket of `_relay/plans/brain-and-backend/README.md` that does not wait for the owner is joined with its tests; the acceptance rows it names are tried and written down; two people used one server for a day with one Mac off; a restore was done by the guide; what could not be proven is named.

## Where the code is

- Repository: GitHub `mysticalsin/mercury`, private. **Push only there, never to Azure** (a push lock refuses anything else: `scripts/pre-push`).
- `tony/join-all` = the newest joined state. 55 of 65 tickets are joined. Left: S13 and R4 (proof tickets, under way) and eight that wait for the owner's decisions (M8, M11, M12, S14, S15, R1, R2, R3).
- `main` is merged by the owner only.

## Proven, with output

- Complete check of `c21c08c`: `binaries 47, failed 0; 2685 passed, 0 failed, 22 ignored`; interface types, tests and build exit 0; Clippy for the workspace and for the Mac shell exit 0.
- 25 people at work on one server: 4 % of one core, 173 MB at most, a whole workspace in 8 ms; 67,200,000 random rounds of notes in step without lost words (`_relay/evidence/RESULTS.md`).
- Security review of the server: finished, 17 areas, two agents each. Use by hand: 15 areas, 334 rows tried, 211 faults.
- The installed `/Applications/Mercury.app` is the older build of `aaef4ad`; everything newer is not in it.

## Running

Repair lanes, one worktree each. **Which lane does what, what was decided and what waits for what: `_relay/plans/open-repairs/README.md`.** Work of a lane that is not committed yet lies in its worktree under `target/swarm/`.

## Next steps

1. Join each lane when its second agent is done: merge `tony/<lane>` into `tony/join-all`, then `python3 -I _relay/tools/one-program.py`, the touched tests, Clippy for the workspace **and** `apps/desktop/src-tauri`, the interface with its real build.
2. Start the waiting lanes from the newest `tony/join-all` in the order of that table.
3. When all are joined: use the joined program again by hand (every fault of `open-repairs/use/`), and let somebody with nothing but `docs/hosting/` do the first hour and a restore.
4. Run the random test of notes in step again (`in_step_random`, release mode) after s-trust and s-step.
5. American spelling in everything a person reads ("organisation", "colour", "Licences", "summarise").
6. Complete check, Mac build, install, pull request. The owner merges.

## Rules that tests enforce

- Never `config.user` in `crew-core/src` or `local-brain-server/src`; ask `at_desk`, `desk_person`, `notes_of`, `run_vault`.
- Every address of the server has one line in `crates/local-brain-server/src/door/rules.rs`.
- In the interface `src/place.ts` alone knows whether this is a server.
- New test files need `mod name;` in `tests/all.rs`.
- A test program or `local-brain` started directly from a build folder needs `MERCURY_KEYCHAIN=off MERCURY_STATE_DIR=<folder> HOVER_DATA_DIR=<folder>`, or it touches the real Keychain and settings.

## Waits for the owner

- Where the first real server lives, which model it uses and its monthly limit (D1, D2).
- A yes to download `rusqlite` 0.39.0 with its SQLite (about 5.3 MB, crates.io): the bundled SQLite 3.50.2 has the published WAL-reset fault, repaired in 3.51.3.
- GitHub's own checks cannot start: "an Actions budget is preventing further use".
- The container image was never built: that needs a yes to download its base images, or GitHub's checks.
- An Apple certificate, so that macOS stops asking for the Keychain after each update.

## Executed side effects, never repeat blindly

- Pushed branches: `tony/join-all`, `tony/join-two`, `tony/join-server`, `tony/integration` and the lane branches named in the plan.
- `/Applications/Mercury.app` replaced four times; the older apps are kept in the lead's temporary folder.
- About 6,600 test entries named `dev.rain.mercury` were left in the owner's login Keychain by the lead's repeat scripts; the owner was asked whether to remove them and has not answered.
- Nothing was deployed, no account was made, nothing was merged into `main`.
