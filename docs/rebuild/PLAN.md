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
| In-app update stays hidden until builds are signed | Updating an unsigned Mac app cannot complete |

## Not offered, because each needs a hosted service Mercury does not have

Cloud computer, live multi-person sync, iPhone companion, Slack bot, credits and billing. No button for any of these is shown.

## Waves and their gates

1. **Foundations.** Shell, people and settings, job engine, model providers, app directory, voice, Mac shell, Mercury core repairs. Gate: `cargo test --workspace`, desktop checks, shell interface tests.
2. **Features.** Knowledge, sources, rooms, planning, files and money, marketplace, agent runs with tools, Mercury section. Gate: each feature's reference tests pass on the Rust server.
3. **Integration.** Native windows, connected apps, meetings end to end, everything that says "Soon".
4. **Proof.** A crawler presses every enabled control on every page and fails on no effect, console errors or 4xx/5xx. Independent reviews for security, correctness and parity. Fix and repeat.

Status per requirement is in [PARITY.md](PARITY.md). Interfaces between builders are in [CONTRACTS.md](CONTRACTS.md).

## What this environment cannot prove

It runs Linux. Mac-only code is type-checked for `aarch64-apple-darwin` and must be run once on a Mac before release. Signing needs the owner's Apple certificates.
