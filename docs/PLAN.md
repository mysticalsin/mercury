# Mercury by Rain: build plan

Written 22 December 2026, against `main` at `cadbeb3`. Checks are in [ACCEPTANCE.md](ACCEPTANCE.md), the evidence in [foundation/](foundation/README.md).

## 1. End goal

Mercury is one Mac app that works like Agently, looks like Mercury (black and gray), and does everything Mercury and hover do today, with dictation, answering and a Mac assistant built in. All of it runs on a Rust core.

**Fully done** means all four are true for the same commit:

1. Every `linux` check in ACCEPTANCE.md has been passed by a Haiku tester that did not build the feature, with evidence attached.
2. Every `mac` check has been passed on Tony's Mac with the packaged app.
3. Every `key` check has been passed with a real account, or is listed by number as untested.
4. The four AGENTS.md commands and the CI lint command pass.

Anything less is reported as partial, by check number.

## 2. What we start from

| Source | What it gives us | State |
|---|---|---|
| Agently for Mac 0.1.65 | The product to match: 480 behaviours | Its Mac bundle holds the native half. Main screens load from its server, so they come from recordings, release notes and the clone |
| Drive recordings | Screens and measured motion: 110 behaviours | 14 of 15 usable. No streaming reply, approval card or error state on film |
| `agently-copy`, branch `work` | Codex's clean-room version of the screens: 101 features walked, 52 work | A good workspace app with no agent engine: replies don't stream and the model can't call tools |
| Mercury `main` (0.1.0) | 179 features in code: 147 work (104 exercised, 43 read only) | Three data-loss bugs. CI lint fails with 12 errors in `workspace-core` |
| Mercury Field Guide (0.2.0) | 68 described features | 35 have no code in any repository searched, 26 are partial |
| hover (MIT) | 108 features: voice, desktop control, research, studio | Source is in `crates/hover`. Core and desktop halves compile on Linux; its 357 Rust and 98 interface tests pass. Its Mac code hasn't been compiled |
| superwhisper 3.9.1 | How dictation should feel: 197 behaviours | Static reading only |
| Métis (Tony's, MIT) | Working hold-to-talk, listening and answering logic | TypeScript to port. Some Rust and Swift files are reusable |

## 3. Decisions

Each is a working assumption until Tony changes it.

| # | Decision | Why |
|---|---|---|
| D1 | Rust and Tauri v2 only. No Go | AGENTS.md requires a pure Rust core. A second language adds a process and a build without adding a feature |
| D2 | Agently's layout and motion, with the colours of the Mercury 0.2.0 screenshot | Tony asked for Agently's design in Mercury's dark and gray palette. The repo's slate and lime theme is older than that screenshot |
| D3 | The Rain logo lives in one source file that also generates the app icons. No setting, upload or API can change it | Tony's rule. Agently's app icon picker and workspace logo upload are left out on purpose |
| D4 | Dictation and answering have separate triggers | A dictated question must be typed out, never answered |
| D5 | The assistant is called Mercury, with "Hey Mercury" as its wake phrase | Replaces Agently's "Linus" and hover's own name with one assistant |
| D6 | hover's calls to Google, Fish Audio and Firecrawl stay, with the user's own keys, and are refused in on-device mode | Tony asked for a full embed. AGENTS.md rule 7 still applies |
| D7 | New vaults start empty. Sample content is opt-in and labelled | Today every vault is filled with an invented bank deal, which breaks the "zero fake features" rule |
| D8 | We take behaviour from Agently and superwhisper, never their code, prompts, artwork, sounds or names | They are other companies' products |
| D9 | No speech model ships until its licence has been read at the source | Métis's notices file is missing several |

**Left out of this version because they need a hosted service Rain doesn't have yet:** Agently's cloud computer, its phone app, credits and billing, and emailed invitations. Their screens stay hidden, so no control leads nowhere. Tony can put any of them back.

## 4. Look

### Colours

Sampled from the 0.2.0 screenshot. Text contrast on black must be at least 4.5:1.

| Token | Value | Used for |
|---|---|---|
| `bg` | `#000000` | Window, rail, lists |
| `surface-1` | `#101010` | Composer, buttons |
| `surface-2` | `#1a1a1a` | Avatars, selected rows |
| `surface-3` | `#202020` | Raised controls, menus |
| `line-soft` | `#1b1b1b` | Column dividers |
| `line` | `#292929` | Borders, rules |
| `ink` | `#f7f7f7` | Titles, body |
| `ink-2` | `#aaaaaa` | Secondary text |
| `ink-3` | `#919191` | Captions |
| `logo-tile`, `logo-lime`, `logo-orange` | `#16232a`, `#c7df4e`, `#ff9a62` | The logo only |

Status colours (error, success, warning) appear only on status. One stylesheet defines the tokens and no other file contains a raw colour.

### Motion

Measured from the recordings, plus or minus 17 ms.

| Event | Rule |
|---|---|
| Panel opens | Layout in one frame, content fades 110 to 210 ms, ease-out |
| Anything closes | One frame, no exit animation |
| Menu opens | 100 to 140 ms, fade, scale from 0.97 |
| Dialog opens | 140 to 230 ms, fade, scale from 0.98 |
| Side sheet opens | 190 to 220 ms, fade, 10 to 12 px from the right |
| Rail section changes | 130 to 180 ms fade |
| Message sent | Bubble shown and chat at the bottom within two frames |
| Reduce Motion | Everything above becomes instant. The brain shows a still frame, never a blank |

### The brain

The repo draws its brain as coloured dots on a 2D canvas. The 0.2.0 screenshot shows a different one: a glowing monochrome surface. Mercury ships the 0.2.0 look and keeps every interaction the repo has today: drag to orbit, zoom, hover, select, search highlight and drop to add. Rotation is timed by the clock, because today it speeds up on faster screens.

## 5. Architecture

One Rust workspace. Each crate has one job, a typed interface, and no knowledge of the UI.

| Crate or folder | Job |
|---|---|
| `crates/workspace-core` | Vault, notes, tasks, meetings, search, encryption, Mercury Brain |
| `crates/crew-core` | Agents, chats, rooms, schedules, Needs you, files. Rust port of the clone's `app/` |
| `crates/agent-engine` | Model providers, streaming, tool loop, permission gate |
| `crates/guard` | Network checks, secrets, loopback server rules. The only way out to the network |
| `crates/voice` | Capture, speech detection, speech engines, dictation, listening, answering |
| `crates/hover` | hover's engine (package `hover-core`) and interface, embedded with their licence and tests |
| `crates/macos-bridge` | The only crate with unsafe or native code |
| `crates/app-directory` | Connectors, OAuth, MCP client |
| `crates/orbs-runtime`, `crates/mcp-server`, `crates/local-brain-server` | Automations, MCP tools, local HTTP API |
| `apps/desktop/src/shell` | Agently layout |
| `apps/desktop/src/mercury` | Mercury views inside that layout |
| `apps/desktop/src/brand` | Logo source and colour tokens |
| `apps/desktop/src-tauri` | Windows, tray, notch, dock, shortcuts, updates |

Rules every crate follows:

- One permission gate. Agents, hover, voice, MCP clients and Orbs all pass through it, so a rule is written once.
- One secret store (Keychain), one network guard, one audit log.
- On-device mode is checked in `agent-engine`, `voice`, `hover-core` and GenUI, and tested in each.
- Core crates keep `#![forbid(unsafe_code)]`.

## 6. Work packages

Tony decided on 22 December 2026 that one session builds everything, on branch `claude/vibrant-rubin-t84tr2`. The session that wrote this plan supplies the plan, the checks, the inventories and the hover import, and no longer changes code.

| # | Package | Needs | Finished when |
|---|---|---|---|
| W0 | Stop data loss: same-title notes, MCP `write_note`, connector sync, locked notes, On-device bypass in GenUI, lint | none | A01 to A08 pass, lint is clean |
| W1 | `crew-core`: port of the clone's data and rules | W0 | The clone's own tests pass against the Rust server |
| W2 | `agent-engine`: providers, streaming, tools, permission gate | W1 | Sections F and G pass on `linux` |
| W3 | Shell: Agently layout on Tauri | W1 | Sections C, D, E and H pass |
| W4 | Colours, logo, motion | W3 agreed file layout | Section B passes |
| W5 | hover embedded: `hover-core`, windows, `control` command, Mercury guards | W0 | Section N passes, hover's 357 tests still pass |
| W6 | Dictation | `macos-bridge` | Section L passes |
| W7 | Listening and answering | W6 | Section M passes |
| W8 | Mercury views in the shell: Today, Brain, Mind & Ask, Library, Work, Studio, Enterprise | W3 | Sections J and K pass |
| W9 | Missing 0.2.0 features: Quick capture, Recall weights, live briefs, daily recap, Voice profile, background sync | W8 | Their checks in J, K, L and I pass |
| W10 | Mac shell: notch, dock, menu bar, notifications, updates | W3 | Section P passes |
| W11 | Connectors and MCP | `guard` | Sections I and R pass |
| W12 | Test rounds and packaging | all | Section S passes and section 1 above holds |

W0 goes first, because it protects real notes. W5 can run beside W1: nearly all of it stays inside `crates/hover`.

### hover, step by step

1. **Done.** Import hover's source at `b25bccc` into `crates/hover`, with its licence. Its folder shape is kept so upstream fixes can still be merged.
2. **Done.** Build the core without Tauri by default, use the workspace's SQLite version and drop hover's own build profiles. Without its logo, Firecrawl gets a plain globe icon.
3. **Done.** Compile the desktop half on Linux.
4. Move its Objective-C and unsafe code to `macos-bridge`.
5. Route its keys, network calls and bridge through `guard`. Stop reading `~/.env`.
6. Send its approvals through Mercury's permission gate, and stop outside MCP clients from using it to edit or delete notes.
7. Add its four windows to Mercury's Tauri app. Filter its close handler by window name, or it will stop Mercury's main window from closing.
8. Replace its name and app icons with Mercury's.

### Dictation rules

| Topic | Rule | From |
|---|---|---|
| Trigger | Hold to talk. Tap to start, tap again to stop. Another key during a hold cancels | superwhisper, Métis |
| Hold threshold | 250 ms | Métis |
| Length | A 30 second hold is kept in full. Tap mode runs until stopped | Field Guide |
| Result | Pasted at the cursor. If that fails, it stays on the clipboard with a notice | superwhisper |
| Clipboard | Restored afterwards, unless it changed meanwhile | superwhisper |
| Rewriting | If the model fails or is slow, the raw transcript is used | superwhisper |
| Silence | Produces nothing | superwhisper, Métis |
| Audio | Never written to disk unencrypted | AGENTS.md. Métis writes a temporary file here, so that part is not ported |

## 7. How the swarm works

1. **Opus** owns this plan, the interfaces between crates, merges and final review.
2. **Sonnet** builders each take one package in their own worktree. They write the failing test first, and hand back the diff, the test output and what they did not verify.
3. **Haiku** testers take one section of ACCEPTANCE.md each, on a fresh data folder, against the built app. They get the check text and never the builder's notes. For every check they record PASS, FAIL or BLOCKED with a screenshot, request or log line.
4. A FAIL goes back to a Sonnet fixer. A different Haiku tester re-runs it, plus the checks next to it.
5. After three failed rounds on one check, Opus takes it over.
6. Opus re-runs one in ten passes by hand. If any of those is wrong, that tester's whole section is run again.
7. Results go in `docs/test-runs/<commit>.md`, one row per check. A pass counts only for the commit it was run on.

## 8. Risks

| Risk | Effect | Answer |
|---|---|---|
| The build exists only in one session's container | Lost work if that container is reclaimed | Push the build branch early and after every package |
| hover's Mac code needs macOS 14, the Field Guide promises macOS 13 | People on 13 can't use it | Raise the minimum to 14, or switch hover's features off on 13 |
| The 0.2.0 source stays missing | 35 features are rebuilt from a guide | Tony checks his MacBook. No version of any file in `mercury`, `local-brain` or `soul` holds its interface text. If found, it replaces most of W9 and parts of W6 to W8 |
| No Mac in the build environment | Microphone, notch, dock, control and packaging can't be proven here | `mac` checks on Tony's Mac at the end of each wave |
| Microphone plus system audio with echo cancellation | Nothing to port, all new native code | Build it first inside W6, before any dictation UI |
| macOS permissions reset on unsigned builds | Dictation and control stop after each update | A Developer ID signature before the Mac test rounds |
| GitHub Actions budget is used up | CI doesn't start | Run the same commands locally and attach the output until it's restored |
| No recording of streaming or approvals | Feel may differ from Agently | Tony records one of each, or approves ours |

## 9. What Tony needs to decide or send

1. The 0.2.0 source, if it's on his MacBook.
2. `Mercury - In Motion.mp4`, attached to the session. It is over the Drive connector's size limit, and it shows the brain moving.
3. Anything in "Left out of this version" that he wants back.
