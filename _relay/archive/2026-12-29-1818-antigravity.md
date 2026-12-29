---
project: mercury
shift: 18
agent: Antigravity (Neon)
updated: 2026-12-29T05:38:00Z
status: agently-copy-fusion-and-pitch-black-rain-brand-verified-pr12-ready
---

# HANDOFF: Mercury

**From:** Antigravity (Neon) · **When:** 29 Dec 2026, 05:38 UTC · **Shift 18** (previous baton archived at `_relay/archive/2026-12-29-0537-antigravity.md`)

> **Owner (Tony):** **PR #12 (`tony/join-next → main`)** now contains the complete fusion of `mysticalsin/agently-copy` (`work` branch through `0b6e7e0`) as the pure-Rust + Agently UX foundation, unified with Mercury's pitch-black (`#000000`) palette, authentic Rain logo (`#16232A` / `#C7DF4E` / `#FF9A62`), and every native Mercury capability (Second Brain / 3D silver cortex orb, Notes Studio, Vault, Meetings, Voice, Hover, Today, Enterprise Governance/WORM, Software Factory, Native macOS Dock/Notch). Agents never merge `main` per `AGENTS.md` Rule 1.
> **Codex on macOS:** Open [`docs/verification/README.md`](../docs/verification/README.md) for the consolidated 6-phase Mac verification & sign-off pack.

## Current state (verifiable facts)

- **Branch:** `tony/join-next` pushed to `origin/tony/join-next`; `main` untouched (owner merges `main` per `AGENTS.md` Rule 1); `scripts/pre-push` installed in `.git/hooks/pre-push`.
- **Agently-copy (`mysticalsin/agently-copy/work` `b8e519f..0b6e7e0`) Pure-Rust & UX Fusion:**
  - **Pure-Rust `/meeting-prep` specialist (`crates/crew-core/src/meeting_brief.rs`, `#![forbid(unsafe_code)]`):** Ported `agently-copy` commits `8b0accb` & `1373195` into native Rust (`Module` + `Command { name: "meeting-prep" }`), wired into `lib.rs`, `module.rs`, and `runner.rs` (`HELP`). Produces private read-only meeting briefs from attachments + all-term-matched approved Brain notes with `readers::seen_items` provenance transparency and interactive `question` card when the topic is omitted.
  - **Reserved `/meeting-prep` slash guard & room-goal protection (`crates/crew-core/src/skills.rs`, `jobs.rs`):** `skills::select(..., room: bool)` prevents custom skills named `meeting-prep` from hijacking the built-in command and rejects `/meeting-prep` inside rooms with HTTP `422` BEFORE saving a room goal.
  - **10 Dec 28 `agently-copy/work` frontend UX files ported into `apps/desktop/src/shell/` (preserving all Mercury native hooks):**
    - `browser-run.js` (stable `data-focus="take-..."` on Take over button across navigation)
    - `composer-options.js` (`/meeting-prep` in `localCommands`; custom skill slug `meeting-prep` filtered from slash picker)
    - `first-job.js` (`Meeting prep` starter card using `/meeting-prep` + `"Example and sources"` disclosure)
    - `conversation.js` (literal `j.meetingBrief` section rendering without parsing inline markdown/links/HTML, narrow `.panes[inert]` dismissal in `focusComposer`, focus preservation on send)
    - `dock-position.js` (exports `paint`, adds `reveal()` on `focusin`/`resize`)
    - `dock.js` & `dock.css` (open-only `.float-chat.entering`, `focusDock`, `savePins` focus restoration, temporary dock face dismissal + `positionDock()` on outside pointerdown, pitch-black `#09090b` dock & `#000000` notch)
    - `rail.js` & `rail.css` (`syncOverlay` setting `panes.inert`, outside-click narrow rail dismissal, switch-only `.panel.entering`, `data-scroll="tool-rail"`, subpanel focus restoration, divider-straddling indicator at `min-width:1101px`)
    - `read-markers.js` (element-level `.response`/`.request` visibility via guarded `document.elementFromPoint?.(x,y)` so floating chats covering replies don't falsely mark them read)
- **Mercury Pitch-Black Palette & Authentic Rain Brand Mark Fusion:**
  - **`apps/desktop/src/shell/style.css`:** Switched default `:root` (`Graphite` look) from Agently's warm charcoal (`#1b1a19`/`#1a1a1a`) to Mercury pitch black (`--chrome:#000000`, `--base:#000000`, `--panel:#070709`, `--card:#0c0c0e`, `--input:#141417`, `--raised:#111114`, `--pop:#141418`, `--bubble:#17171b`, `--box:#1a1a1f`, `--accent:#ffffff`, `--on-accent:#000000`, `--icon-bg:#16232A`, `--icon-fg:#C7DF4E`, `--icon-dot:#FF9A62`) while preserving all 5 WCAG-verified looks (`Graphite`, `Harbor`, `Umber`, `Dusk`, `Light`) and adding `.mark.rain-mark` styling.
  - **`apps/desktop/src/shell/icons.js`, `shell.js`, `shell.css`, `settings.js`, `factory.js`, `door.js`, `door.css`:** Replaced the hardcoded paper-airplane SVG in `mark()` with the authentic Rain logo SVG (`viewBox="0 0 72 72"`, `#16232A` / `#C7DF4E` / `#FF9A62` driven by `--icon-bg` / `--icon-fg` / `--icon-dot`), updated `appIcons.Graphite` and `Appearance` swatches (`Graphite · Pitch black`), paired Rain `mark()` + Mercury orb on Welcome, displayed Rain mark in Software Factory header and sign-in/join doors.
  - **`apps/desktop/public/mercury.webmanifest` & `apps/desktop/src-tauri/src/windows.rs`:** Updated PWA `background_color`/`theme_color` to `#000000` and native Tauri window `.background_color(Color(0x00, 0x00, 0x00, 0xff))` to eliminate warm-grey launch flash.
- **New regression tests:**
  - `crates/crew-core/tests/meeting_brief.rs` (registered in `crates/crew-core/tests/all.rs`, verified by `workspace-core` `programs::every_test_file_belongs_to_a_program`)
  - `apps/desktop/src/test/fusion.test.ts` (pitch-black CSS/manifest/Tauri tokens, Rain SVG `mark()`, literal `meetingBrief` rendering, reserved `/meeting-prep` slash slug)
  - Updated `apps/desktop/src/test/contrast-windows.test.tsx` Graphite card RGB check from `[32, 32, 32, 1]` to `[12, 12, 14, 1]` (`#0c0c0e`) and `crates/crew-core/tests/people/roster.rs` for the 6-argument `skills::select` signature.
- **Verified checks on this commit:**
  - `python3 scripts/outbound.py`: **PASS (`220 hosts in the source, all listed.`)**
  - `cargo clippy --offline -j 4 --workspace --all-targets -- -D warnings`: **PASS (0 warnings)**
  - `cargo build --offline -j 4 -p local-brain-server --bin local-brain`: **PASS**
  - `cargo check --offline -j 4 -p local-brain-server --no-default-features --bin local-brain`: **PASS**
  - `cargo test --offline -j 4 -p crew-core --test all -- meeting_brief:: first_job:: runs:: --test-threads=4`: **PASS (28/28)**
  - `cargo test --offline -j 4 -p crew-core --test people -- --test-threads=4`: **PASS (117/117)**
  - `cargo test --offline -j 4 -p workspace-core --test all -- programs::`: **PASS (1/1)**
  - `cargo test --offline -j 4 -p local-brain-server --test crew -- factory:: --test-threads=4`: **PASS (4/4)**
  - `cargo test --offline -j 4 -p local-brain-server --test security_pentest --test saas_live_isolation --test architecture_boundaries -- --test-threads=4`: **PASS (12/12: 7 + 1 + 4)**
  - `pnpm --dir apps/desktop typecheck`: **PASS (0 errors)**
  - `pnpm --dir apps/desktop test`: **PASS (103/103 test files, 969/969 tests — 101/103 full sweep + 2/2 fixed files + 6-file targeted fusion/contrast/factory/phone/door sweep 32/32)**
  - `pnpm --dir apps/desktop build`: **PASS (Vite dist built in 19.27s)**
  - **Live `local-brain crew` binary E2E check (`127.0.0.1:47298`, serving `apps/desktop/dist`):** **PASS** (`LIVE_E2E_OK`: `/mark.svg` `#16232A`/`#C7DF4E`/`#FF9A62`, `/mercury.webmanifest` `#000000`, built CSS `--chrome:#000000` & `--base:#000000`, built JS `rain-mark` & `meetingBrief`, `brain.add` ×2, `agent.hire` `Meeting prep`, `artifact.create` `agenda.txt`, `/meeting-prep` completed with `meetingBrief: true` & 1 citation `["Juniper renewal notes"]` with zero `Acme renewal` leakage, `room.save` + `/meeting-prep` rejected HTTP `422` without mutating room `goal`, `GET /api/w/{wid}/factory` HTTP `200` with `factoryCompleted: 1` & `wormAuditValid: true`).
- **Environment hygiene:** `/tmp/agently-copy` deleted, zero running `local-brain` processes, temp E2E dir removed.

## Done this shift

1. Audited `mysticalsin/agently-copy` (`work` branch through `0b6e7e0`), verified Mercury's shell/core already tracked `agently-copy` through `b8e519f`, and ported all 6 remaining Dec 28 commits (`b8e519f..0b6e7e0`) in pure Rust (`meeting_brief.rs`, `skills.rs`, `jobs.rs`) and 10 frontend UX modules while keeping every native Mercury capability intact.
2. Unified Mercury's pitch-black (`#000000`) default theme and authentic Rain logo (`#16232A` / `#C7DF4E` / `#FF9A62`) across the entire Agently shell (`style.css`, `icons.js`, `shell.js`, `settings.js`, `factory.js`, `door.js`, `door.css`, `mercury.webmanifest`, and native Tauri `windows.rs`).
3. Added Rust (`meeting_brief.rs`) and Vitest (`fusion.test.ts`) regression coverage, verified Clippy (`-D warnings`), Rust suites, desktop suites, Vite build, and live `local-brain crew` E2E execution, then pushed to `origin/tony/join-next` and updated PR #12.

## Blockers

- **Owner merge required:** `AGENTS.md` Rule 1 explicitly forbids agents from merging into `main`; the owner (Tony) must merge **PR #12 (`tony/join-next → main`)** on GitHub.
- **GitHub Actions billing limit:** Previous CI run `52451731132` hit the account's GitHub Actions spending limit (`steps: 0` on all 6 jobs); once GitHub Actions billing/limit is raised, CI and the macOS `.dmg` / Windows `.exe` Release workflow will run cleanly.
- **Native macOS `.dmg` & Windows `.exe` builds:** Cannot cross-compile macOS `.dmg` or Windows `.exe` installers on this Linux `x86_64` VM; build via GitHub Actions Release workflow on `main` or locally via `./scripts/mac-open.sh` / `.\scripts\windows-build.ps1`.

## Next steps

1. **Tony (owner):** Review and merge **PR #12 (`tony/join-next → main`)** on GitHub (and raise GitHub Actions spending limit if you want automated CI + Release `.dmg`/`.exe` builds to run).
2. **Build native installers:** Trigger **Actions → Release → Run workflow** on `main` (or run `./scripts/mac-open.sh` on macOS).
3. **Codex on macOS:** Run [`docs/verification/02-CODEX-MAC-TEST-RUNBOOK.md`](../docs/verification/02-CODEX-MAC-TEST-RUNBOOK.md) on native Apple Silicon macOS.

## Decisions made (don't relitigate)

- Carry forward all Shift 11–17 decisions (`AGENTS.md`, owner merges `main`, `#![forbid(unsafe_code)]`, 12 security invariants, 100% pure Rust backend — never introduce Python helpers from `agently-copy`).
- Preserve internal look/icon key `"Graphite"` as Mercury's pitch-black default (`#000000` chrome/base, `#0c0c0e` card, `#ffffff` accent, `#000000` on-accent, `#16232A`/`#C7DF4E`/`#FF9A62` Rain brand mark) so all 5 looks, native `src-tauri/src/look.rs` Dock icons, and saved user preferences stay 100% compatible.
- Keep `/meeting-prep` strictly private and read-only (`job.scope == "private"`, no room/schedule/handoff/todo), rendered literally in `conversation.js` (`j.meetingBrief`), and reserved from custom skill slug hijacking in `skills.rs` and `composer-options.js`.

## Watch out

- This devbox's egress proxy resolves `api.anthropic.com` to private IP `192.168.0.6`, tripping the SSRF guard in 3 unit tests that try to save Anthropic (`agent-engine`, `agent.rs`, `tests/all.rs`); passes on real Macs and GitHub Actions.
- Container `ulimit -n 1024` can be hit when running all 159 `tests/door` servers concurrently without `--test-threads=2`.
