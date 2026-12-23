# Lanes

The remaining work, cut so that several agents can work at the same time. Each file in this folder is one lane: goal, files, decisions, and the behaviours it covers. `BRIEF.md` holds the rules for every builder. The behaviours come from the comparison with the newest release of the app Mercury is measured against (0.1.65, 20 December 2026), written in our own words and checked against our code.

## How a lane goes

1. A builder works in its own worktree and branch and commits there. Tests are seen failing first.
2. A second reader tries to break it and reports only what can be shown.
3. The builder settles the points that hold.
4. One person joins finished lanes into `tony/integration`, one at a time, and runs everything again on the joined copy.

## Groups

| Group | Lanes | Start |
| --- | --- | --- |
| Faults | locks, sync, files, record, policy | started 23 December 2026 |
| First wave | plans, setup, browser, voice, lead, hire, notch, cards | started 23 December 2026 |
| Second wave | outside, company, pages, import | started 23 December 2026 |
| Second wave, when folders are free | brain, apps, schedules | after the faults are joined |
| Third wave | rooms (needs lead and cards), mail (needs cards), control (needs notch and cards), office (needs pages), inbox (needs mail and schedules) | after the first wave is joined |

Left out until Tony decides: interface languages, saved website sign-ins that an agent's browser may fill in, a model chosen by itself for each request, agents in rooms that use connected apps, a wake phrase, an updater (needs an Apple certificate).

## Build folders

Every worktree needs its own build folder outside its sources. Cargo keeps the paths of sources relative to a build folder that lies above them, so worktrees that share one mix up each other's code and tests can pass on the wrong copy. `_relay/tools/lane.sh` and `ui.sh` do this for the worktrees in `target/swarm`; `newbase.py` makes the first folder from an old one. The paths at the top of these scripts point to a temporary folder of one session: change them before you use them.
