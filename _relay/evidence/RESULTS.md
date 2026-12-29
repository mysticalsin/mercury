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

## Two people on one server, on this Mac (24 December, 01:25 to 01:58 Toronto)

A real server (`local-brain server`, builds `e52ecb2`, `689295d` and `8b9b660`) with two made-up people in two separate browsers,
and a pretend model beside the server that repeats what it is asked. Everything was done in the windows, as the two people.

| Tried | Seen |
|---|---|
| The first person opens the one-time link, sets a password and makes a workspace | works, setup in seven steps |
| Inviting a second person with a one-time link | they join, are a member, get their own setup |
| The company's own model beside the server, named with `--inside` | saved after the password was asked, used by all |
| A shared room | appears in the other window without a reload; a private agent does not |
| An answer in the shared room | grows in both windows (before `8b9b660` only in the window of the person who asked) |
| "Stop all agents" while a colleague's run is under way | the run ends, its words stay, the reason is given; new questions are refused until it is lifted |
| A limit of 3 runs a day for each person | the fourth is refused with "You have started all of your runs for today on this server." |
| One fact for the workspace, one only for its writer | both find the first; the second is in no search and in nothing the other window receives |
| A schedule for 01:55, all windows closed, the server restarted at 01:51 | ran at 01:55:00 |
| Switching the second person off while their window is open | the window goes to the sign-in page, the old session gets 401 |

Not tried: two computers, a full day, a real cloud model, a restore by the guide.

## A Mac connects to a server (24 Dec 2026, 02:57 Toronto)

The built Mac app of `b39420f` (a test copy with folders of its own) and the server program of the same commit, both on this Mac, with made-up people.

| Step | What happened |
| --- | --- |
| A code is made on the server's page | 200, works once and for ten minutes |
| The Mac connects with address and code | the company is listed with its address and person |
| The same code a second time | "That code doesn't work. Make a new one on a device that is signed in." |
| The server's list of devices | a new line "Mercury on a Mac" |
| Disconnect | the Mac's list is empty, the server has one device fewer |

Found and repaired: `localhost:47300` without `http://` was tried with a certificate and called offline.

Not tried: the company's window itself by hand (it opens from the workspace switcher), a real address with a certificate, two computers.

Older data: the server of the two-person trial and the Mac's test copy both opened what earlier versions had written.

## 25 people at work on one server (24 Dec 2026, 11:53 Toronto)

`_relay/tools/server-load.py` with the small server program of `fe29200` on this Mac (10 cores): 25 invented people in 2 workspaces with 4,000 records, a window open for each, and a change by each about every 20 seconds, for two minutes. Run twice; the second run gave the same picture.

| | first run of the day (`aaef4ad`) | `b4fcd38` | `fe29200` |
| --- | --- | --- | --- |
| The whole workspace, half / 95 % / slowest | 39 / 111 / 185 ms | 34 / 42 / 49 ms | 8 / 10 / 10 ms |
| Processor | 27 % of one core | 19 % | 4 % |
| Memory at most | 275 MB | 184 MB | 166 and 173 MB |
| Database after the run | 17 MB | 13 MB | 18 MB |

With `fe29200`, 95 % of the answers took at most: "is there news" 2 ms, saving a to-do 4 ms, saving a note 12 ms, search 7 ms, Today 33 ms, a file of 400 KB 13 ms (the plan allows 250 ms). Nothing was refused and nothing failed. The server started in 0.34 s with 27 MB.

What changed the numbers: a look at a workspace no longer reads what the person may not see, and a private change wakes only its own person.

Not tried: a rented server. Half a core there is two to three times weaker than a core of this Mac.

## Notes in step, at random (24 Dec 2026, 12:08 to 14:46 Toronto)

`in_step_random` in release mode with `c21c08c`: 67,200,000 rounds of made-up edits, renames, deletions, cut connections and restarts on two sides. No round lost words or left the two sides different. Locked notes are not part of that test.

## The first owner of an empty server (24 Dec 2026, `a2886e7`)

A server without data was started the way a host starts it, and a made-up first person used only what the log and the pages said.

| Step | What happened |
| --- | --- |
| Start without `MERCURY_SECRET_KEY` | refused, with the sentence that says how to make one |
| The link in the log | opens "join", works once |
| Create a workspace, the seven steps of the setup | all worked |
| The backup key, an invitation, limits for people | all worked |
| Backups | the server made and checked its first one by itself |

## Every page, at a desk and on a phone (24 Dec 2026, `466acca`)

`_relay/tools/look.mjs` opened 63 pages at 1280x860, 900x700 and 390x844 and looked for words cut off, controls over each other, controls that are too small, and errors of the page. One fault was found and repaired. Four phone sizes had none. The main actions were also done with a finger in a real Chrome with touch. Not tried: a real iPhone.

## From a microphone to a note (24 Dec 2026, browser copy)

Whisper Tiny on this Mac; the browser's microphone got a recording of an invented meeting with ten sentences.

| Tried | Seen |
| --- | --- |
| The first recording | Mercury asks for the consent of everybody first |
| Ten sentences | written while they were spoken, and in the note; "Contoso" was twice heard as "Contazou" |
| Silence | "Nothing heard from your microphone for 30 seconds.", then "No words were heard, so no note was made." |

Not tried: a real microphone, two sides of a real call, a headset that is taken off.

## The guide, read by somebody who has nothing else (24 Dec 2026, `fe29200`)

Two testers got only `docs/hosting` and a computer. The first hour: 11 steps went well, 6 partly, 4 were not possible on this Mac. Getting everything back from a backup: 13 went well, 2 partly, 2 failed, 2 were not possible. The restore itself worked. The 26 gaps they found, and what became of each, are in `USED.md`.

## Sources on this Mac (24 Dec 2026, acceptance rows I04, I05, I06, I09 and J03)

| Row | What was done | What happened |
| --- | --- | --- |
| I04 | A folder of 1,000 notes is connected and read, one file is changed, all others are made unreadable, and the folder is read again (program of `fe29200`) | "0 added, 1 updated, 0 removed", 999 unchanged, no problem reported, in 0.2 s (the first reading took 20 s on a busy Mac). So only the changed file was opened. Its new word is found at once |
| I05, I06 | Invented databases of Apple Notes, Messages, Reminders, Things, WhatsApp and Podcasts, and a folder of an Obsidian vault, are read while the app that owns them has them open | everything arrives, and every file of the source is the same afterwards, byte for byte (38 tests; each reading checks it). Not tried: Tony's own databases, on purpose |
| I09 | The folder is left connected, a new file is added, nobody presses anything | it arrived by itself after 15.3 minutes (Mercury looks every 15). Paused: a second new file did not arrive in 25 minutes |
| J03 | The brain on a 60 Hz and a 120 Hz screen | a test runs both for the same time and finds the same position (`brain-motion.test.ts`). Not watched on two real screens |

## The guide again, by two others (25 Dec 2026, `410f434`)

After the 26 gaps were closed, two new testers got only `docs/hosting` and a computer. Nobody was blocked.

| Part | Went well | Partly | Not possible on this Mac | New faults |
| --- | --- | --- | --- | --- |
| The first hour | 14 | 5 | 3 | 10 |
| Getting everything back | 15 | 2 | 1 | 9 |

The restore worked on the page ("Your backup is back: 4 people, 5 notes, 7 chats, 1 file") and by command. A wrong key, a damaged file and a cut file were each refused in a sentence. Old passwords, sessions, keys for AI tools, public links and codes behaved as the guide says. The 19 faults were repaired in `41b71a9a`; the corrected steps were read against the source and are checked by a test for every name they quote, but nobody has followed them again. Not tried: the pages of the hosts, the steps in the Mac app, the icon on a phone, the two `docker compose` lines, a backup of a newer version.

## All 22 repair packages together (25 Dec 2026, 01:34 Toronto, `9cdf3873`)

| Check | Result |
| --- | --- |
| Interface | `Tests 951 passed (951)`, types and build exit 0 |
| Rust, all crates | `60 programs, 2957 passed, 0 failed, 22 ignored` |
| Mac shell | 72, 2 and 3 passed |
| Clippy, workspace and Mac shell | no warning |
| Pages, `look.mjs`, `410f434` | 64 for one person, 60 for a server's owner, 60 for a member, 60 on a phone: no finding. With the largest text one overlap on a phone, seen by eye and repaired (`a14361b7`) |
| Security review | 102 findings, 102 closed (`SECURITY-REVIEW.md`) |
| Use by hand | 211 faults, 4 open (`USED.md`, `../plans/open-repairs/README.md`) |

## Two people on one server for ten hours, with one Mac off (24 Dec, 18:11, to 25 Dec 2026, 04:11 Toronto)

`_relay/tools/server-day.py` with the small server program, one worker, a pretend model and made-up people. At half-time a real update was deployed (`5653695` to `c1abedf`).

| Looked at | Result |
| --- | --- |
| Requests | 25,861 in ten hours |
| Confirmed by the server | 136 to-dos, 130 notes, 200 messages to agents; 122 of them while Ana's Mac was off |
| Missing at the end, and missing on a server restored from the last backup | 0 and 0 |
| Ana's hourly schedule | 10 runs for 10 full hours, 5 of the hours while her Mac was off |
| The two-minute run while nobody had a window open | completed |
| Agent runs that did not end well | 0 |
| Away | 2.4 s for the update, 0.8 s after the program was killed |
| Memory | 37 MB in the first third, 46 MB in the last, 66 MB at most |
| Errors in the server's log | 0 |

The computer that ran all this was itself asleep, with short interruptions, from 21:33 to 23:12, so nobody worked for about 1 h 40 min of the ten hours. The first result therefore named one fault, "missed 2 of 10 hours": the runs of 22:00 and 23:00 had begun at 22:04:14 and 23:11:22, the seconds in which the computer woke up. The test now reads when its Mac slept and counts from the moment it woke. The same day checked again: at most 1 s late, no fault.
