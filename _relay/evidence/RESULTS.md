# Live test results

Test copies only (`~/Mercury-Test`, `~/Mercury-Test-Web`). Invented content. "App" is the built `Mercury.app`; "browser" is
the same server and interface opened in a browser, used while the Mac screen was locked. Rows follow `../plans/LIVE-TEST-PLAN.md`.

## 23 December 2026

| What | Where | Result |
|---|---|---|
| Starts, idles at 0% CPU, listens only on 127.0.0.1, writes only to its test folders | App | PASS |
| A second launch leaves the first one running | App | PASS |
| Window, Dock, notch, permissions, shortcuts, microphone | App | NOT TESTED: the Mac was locked |
| First hour: workspace, model, apps, agents, first message | Browser | PASS |
| Every main screen and every settings page opens without a console error | Browser | PASS |
| A folder `Test/Plans` made in Mercury is `Notes/Test/Plans` on disk, the note is a plain Markdown file in it | Browser | PASS |
| Lock a note: its words, title and file name are gone from every file of the vault and the state folder | Browser | PASS |
| Assistants over MCP (C1, C2): read 40 checks, append 43, full access 43, as a program and over HTTP; a revoked token is refused | App (program), browser server (HTTP) | PASS, `run_orb` skipped (no automation then) |
| Mercury uses another MCP server (C3): connect, list tools, no agent may use it at first, asks before the call, one call sent | Browser | PASS |
| A tool answer that gives orders is not obeyed | Browser, `qwen3.5:4b` | PASS |
| Agent with a local model adds a task: asks first, nothing written before the yes, right title and date after it | Browser, `qwen3.5:4b` | PASS |
| Ask answers from a meeting and names it as the source | Browser, `qwen3.5:4b` | PASS |
| Automation: create, run, receipt on disk | Browser | PASS |
| Room with two agents | Browser | PASS |
| Search finds messages, tasks and automations | Browser | PASS |
| Real accounts (C7), Claude Desktop (C8), speech recognition | - | BLOCKED: need Tony (sign-in, a yes to change a settings file, a 78 MB download) |

### Found by this test and fixed

- Agents only saw models that answered while Mercury started. The list is now searched again when it is needed.
- A new passphrase was asked once, so a typing slip lost the note. It is asked twice.
- Two first opens of the database at once could fail (5 of 40 runs; 0 of 100 after the fix).
- Several decisions and actions on one line of a transcript counted as one.
- The Ask page scrolls past its answer, and the notes screens use developer words: in work on `swarm/words`.

### Automated checks on the merged code (`1dc42d3` or its parent)

Rust 1363 passed, 0 failed, 21 ignored (need a speech model, a real Mac session or a named model). Mac shell 38 passed.
Interface 162 of 162. Clippy and type check clean.

## Second round, 23 December 2026 (build of `b06d3a9`)

| What | Where | Result |
|---|---|---|
| Rust 1383 passed, 0 failed, 21 ignored; interface 163 of 163; types clean | Automated | PASS |
| The real window draws; a second launch brings the first window forward | App | PASS |
| Assistants over MCP: read 40 and 39 checks, append 43 and 42, nothing skipped, revoked token refused | App (program), browser server (HTTP) | PASS |
| Full access is held back while the append-only guard is on | Same | PASS |
| MCP client: a failing tool is reported as it is, after one call | Browser, `qwen3.5:4b` | PASS |
| MCP client: a refused call never reaches the server | Browser and server log | PASS |
| MCP client: server gone, then back; a slow tool | Browser | PASS |
| All 110 marketplace apps open and say how to connect | Browser | PASS |
| Edited address gets no token (C4); program tools start, stop and leave nothing behind (C5) | Automated tests | PASS |
| Installed in `/Applications`, same bytes as the build, signature valid (ad hoc) | App | PASS |

Open: third round on locking (rare cases where a lock leaves words readable without saying so, or strands a deleted attachment).
No way to lose the text of a note was found.

## Third round, 23 December 2026 (build of `02e483e`: 17 more lanes and the fixes of an independent review)

| What | Where | Result |
|---|---|---|
| Rust 1844 passed, 0 failed, 21 ignored (need a speech model, a real Mac session or a named model); Clippy clean | Automated | PASS |
| Interface 533 of 533, types clean, real interface build | Automated | PASS |
| Mac shell 51 and 2, Mac bridge 9, Clippy on both clean | Automated | PASS |
| Assistants over MCP: read 40 and 39 checks, append 43 and 42, full access 43 and 42, revoked token refused in every mode | App (program), browser server (HTTP) | PASS |
| Setup from an empty start to the first saved draft; every settings page opens | Browser | PASS |
| The lead agent asks a question, saves a page, hires an agent, makes a room and a schedule; each only after a yes on its card | Browser, scripted model | PASS |
| Window parked out of sight, two minutes, Mac load 150 to 190: priority 46 to 54 (before: 4), every look answered in under 5 ms (before: no answer in 20 s) | App | PASS |
| A job that writes one word a second, 60 words, window out of sight: done after 62 s | App, scripted model | PASS |
| Installed in `/Applications`, same bytes as the build, signature valid (ad hoc) | App | PASS |

`tools/scripted_model.py` is the scripted model: it pretends to be LM Studio and answers what a message asks for, so
agents can be tried without a real model. `tools/client.py` makes the same calls as the page.
