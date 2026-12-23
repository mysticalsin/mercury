# Mercury rebuild plan

## Target

Mercury opens as the workspace designed in `agently-copy`: the same frame, geometry, interactions and states. Mercury's own features (notes, meetings, tasks, mind graph, automations, enterprise gateway, Mac connectors) live in one Mercury section inside that frame. Every visible control does real work or is not shown.

"Works" means there is evidence: a test that fails without the feature, or a recorded click that changed something observable.

## Decisions

| Decision | Reason |
| --- | --- |
| Use the existing front end from `agently-copy` as the shell instead of redrawing it | It already is the design, and it has its own interface tests |
| Port its Python backend to Rust on the same SQLite schema | `AGENTS.md` requires a Rust core. An identical schema lets the original test suite run against the port |
| Keep the reference suite outside this repository | It is Python. The behaviour it proves is ported to Rust and Playwright tests here |
| The lead agent is called Mercury. No Agently or Linus name, art or copy | Those marks belong to someone else |
| Slash commands stay deterministic. Plain messages use a real model with tools | Mercury must be useful with no model connected and never fake a model |
| A failed model call is reported. It never switches model silently | A hidden fallback is a false answer |
| Model downloads always ask first | An earlier app pulled 3.58 GB on every launch |
| Speech recognition runs in Rust, outside the window process | Browser speech recognition uses a cloud service and has exhausted window memory before |
| Embed `promptadvisers/hover` (MIT) as a library with its own window switched off | It is Rust, has a `desktop` feature that can be left out, and already gates each action. The owner asked for all of it, so every hover feature stays and is reached through Mercury's own interface instead of a second window |
| Hover is the second crate allowed to contain unsafe code | Its Mac control layer is Objective-C and FFI. This is an exception to `AGENTS.md` section 1 and needs the owner's approval before release |
| One SQLite version for the whole build | Cargo links only one. Hover runs on Mercury’s rusqlite 0.37 without source changes |
| The Rain mark is a source file. No setting changes it | Owner's requirement |
| In-app update stays hidden until builds are signed | Updating an unsigned Mac app cannot complete |

## The backend that can be hosted

Decided by the owner on 23 December 2026: Mercury also gets a backend that a company can host, and the Mac app connects to it. It is the same `local-brain` program with a second door: accounts, one notes folder per person, and nothing that touches the machine it runs on. The Mac app keeps working alone. Design, order and tickets: [`_relay/plans/brain-and-backend/README.md`](../../_relay/plans/brain-and-backend/README.md).

## Not offered

Billing and credits, several companies on one server, sound on the server, a wake phrase. No button for any of these is shown.

## Waves and their gates

1. **Foundations.** Shell, people and settings, job engine, model providers, app directory, voice, Mac shell, Mercury core repairs. Gate: `cargo test --workspace`, desktop checks, shell interface tests.
2. **Features.** Knowledge, sources, rooms, planning, files and money, marketplace, agent runs with tools, Mercury section. Gate: each feature's reference tests pass on the Rust server.
3. **Mercury.** Every 0.2.0 feature in the Field Guide, dictation, spoken answers, hover for desktop control, and the look and motion measured from the owner's recordings.
4. **Integration.** Native windows, connected apps, meetings end to end, everything that says "Soon".
5. **Proof.** Haiku agents use the app end to end as a person would, one agent per area, and every failure is fixed and tested again. That pass is the definition of done. A crawler also presses every enabled control on every page and fails on no effect, console errors or 4xx/5xx. Independent reviews for security, correctness and parity. Fix and repeat.

Status per requirement is in [PARITY.md](PARITY.md). The tests that decide "done" are in [ACCEPTANCE.md](ACCEPTANCE.md), the look and motion in [DESIGN.md](DESIGN.md). Interfaces between builders are in [CONTRACTS.md](CONTRACTS.md).

## What this environment cannot prove

It runs Linux. Mac-only code is type-checked for `aarch64-apple-darwin` and must be run once on a Mac before release. Signing needs the owner's Apple certificates.
