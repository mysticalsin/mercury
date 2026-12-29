# Mercury: the full second brain and its own backend

Plan of 23 December 2026, for Tony and for every agent that builds. It answers this request: build the last abilities, add the whole second brain with meetings in full detail, give every feature that does nothing a real backend that runs locally, and build the backend that can be hosted and then connected.

**Where the code goes:** only to GitHub `mysticalsin/mercury`. Never to Azure, never anywhere else. A lock in `scripts/pre-push` refuses every other address. Azure is also not used for hosting.

## What you get

1. **Nothing hollow.** Every button does what it says, or it is gone. [NOTHING-HOLLOW.md](NOTHING-HOLLOW.md) lists each feature that did nothing, and what gives it a backend.
2. **A real second brain.** One search and one Ask over everything, answers that open their source, your Obsidian folder as it is, quick capture, words in pictures, people, promises and decisions, what disagrees and what is old, a backup that brings everything back. [BRAIN.md](BRAIN.md)
3. **Meetings, the whole way.** Before, during and after the call, in your languages, with names, times, owners and days, and questions you can ask later. [MEETINGS.md](MEETINGS.md)
4. **The last abilities**, and the ideas from the videos in our own way: three first things a day, screens on request, decision cards, "do this for all of them", proof of done. [ABILITIES.md](ABILITIES.md)
5. **A backend you can host.** The same program with a second door: accounts, invitations, one brain per person, agents that work while every Mac is off. [SERVER.md](SERVER.md)
6. **Connected.** Your Mac opens the company workspace, sends what you choose, keeps the server's backup. Your phone uses the browser. [CONNECT.md](CONNECT.md)
7. **A guide you can follow** without ever having run a server, with prices. [RUN-YOUR-OWN.md](RUN-YOUR-OWN.md)

## The backend in five sentences

Mercury already has a backend: a program on your Mac that the window talks to. The hosted version is the same program on a small rented computer, with a front door that asks people to sign in. You first try it on this Mac, with one button in Settings and two people in two browser windows, for free. Then you rent one server for about 7 to 10 dollars a month, press a few buttons in the browser, and send your colleagues a link. Your Mac keeps working alone if you never do this.

## Order and time

Times are Toronto time. They rest on what the lanes of today really took: two to five hours each, eight at a time. If the usage limit, the disk or a hard fault stops the work, everything after it moves. On the evening of 23 December the disk was full (4 GB free) and new builds wait until there is room.

| Step | What | Expected |
| --- | --- | --- |
| 1 | New Mac app with the twelve new abilities, tried and installed | 23 Dec, about 20:00 |
| 2 | First wave, running now: `apps`, `schedules`, `brain`, `rooms`, `mail`, `office`, `control`, `host` (S1), `accounts` (S2) | built by about 23:30 |
| 3 | Second wave: `folder` (B1), `meetings` (M1 to M3), `truth` (N1 to N3, N5), `keep` (B4) | built by about 24 Dec, 01:00 |
| 4 | Join both waves one by one, run everything | 24 Dec, about 04:00 |
| 5 | Third wave: `door` (S3, S4), `find` (B2), `capture` (B3, B5, B11), `minutes` (M4, M5), `inbox`, `board` (L7), `keys` (N4, N6, N8) | joined 24 Dec, about 11:00. **Two people on one Mercury, on this Mac** |
| 6a | Fourth wave, first half: `server-brain` (S5 to S7), `records` (B6, B7, B10), `ask-meetings` (M6, M7), `call-help` (M13), `screens` (L2), `decide` (L3 to L5, L8) | joined 24 Dec, about 18:00 |
| 6b | Second half, once 6a is joined: `server-apps` (S8, S11, S12, L6), `connect` (C1, C2, C5, N7), `today` (B8, B9) | joined 25 Dec, about 00:00. **Your Mac connects to it** |
| 7 | Fifth wave: `server-ship` (S9, S10, then S13), `phone` (C4), `before-calls` (M9, M10), `in-step` (C6), L1; C3 as soon as S10 is joined | joined 25 Dec, about 10:00 |
| 8 | Proof: every row of the acceptance list tried, outside security review, load run, restore by the guide | 25 Dec, about 18:00 |
| 9 | Your first real server | when you have chosen the place and made the account: about one hour together |

Inside a step a lane starts only when what it needs is joined.

Not in this order because something of Tony's is needed first: M8 (names by voice, D5), M11 (D6), M12, S14, S15 (D6), R1, R2.

## Decisions

**Needed from Tony before the first real server. Everything else goes on without waiting.**

| No. | Question | My recommendation |
| --- | --- | --- |
| D1 | Where may the data live, and who looks after the server? | Try it on this Mac first. Then Render in Frankfurt. If the data must stay in Canada: Fly.io in Toronto |
| D2 | Which AI model may the server use, who pays, and what is the limit per month? | One company key with a low limit to start. Small servers cannot run a model themselves |

**Taken by me as a start, easy to change. Say so if you want it another way.**

| No. | Question | What I go on with |
| --- | --- | --- |
| D3 | How do people sign in? | One-time link and an own password. Company sign-in later (S14) |
| D4 | Is the sound of meetings kept? | No, it is deleted when the note is made, unless you switch it on |
| D9 | The old "department server" screens | They lead to the new company connection (N7) |
| D12 | Two stores of knowledge | They stay, with one search over both; approved knowledge is also written as files (B10) |
| D13 | What counts as a note | Every Markdown file in your folder, except the folders Mercury uses itself |

**Waiting for Tony, not in the way of anything above.**

| No. | Question |
| --- | --- |
| D5 | Downloads from inside the app, each with its own yes: meaning search about 30 MB, good speech recognition for meetings 574 MB, telling speakers apart about 40 MB. The last one also needs a new library |
| D6 | Registering Mercury with Google, Microsoft, Slack, Notion, Zoom, so that connecting is one click. It needs your accounts, and reviews can take weeks. Google and Microsoft first |
| D7 | Apple Developer Program, 99 dollars a year: a signed app, updates, no repeated permission questions |
| D8 | Languages of the interface: English only today |
| D10 | May the host read this one GitHub repository, or shall the image be built on GitHub and only fetched? |
| D11 | Licence: the packages say MIT, there is no licence file, the repository is private. Ask a lawyer before Mercury goes to others |
| D14 | May agents in rooms use the apps you connected? My recommendation: yes, with every send on a card that names the room and the person whose connection it is |
| D15 | May Mercury choose a model for each request by itself? My recommendation: only when you switch it on, and it always shows which one it took |
| D16 | May the agents' browser fill in website sign-ins that you stored? My recommendation: not yet. You sign in once in the agent's window, and it stays signed in |

## All tickets

State on 23 December 2026, 21:18 Toronto: "joined" means it is in the joined code with its tests, "runs" means a builder works on it.

| Ticket | What | Size | Needs | Lane | State |
| --- | --- | --- | --- | --- | --- |
| N1 | The first model reaches every agent | M | | `truth` | joined |
| N2 | Drafting in the Brain is real | S | | `truth` | joined |
| N3 | Outside agents can be added | M | | `truth` | joined |
| N4 | Own AI apps in rooms | M | | `keys` | joined |
| N5 | Rows without effect go | S | | `truth` | joined |
| N6 | Automations that think | M | `schedules` | `keys` | joined |
| N7 | Old department screens lead to the new connection | S | C1 | `connect` | joined |
| N8 | Secrets an agent may use | M | | `keys` | joined |
| B1 | Your folder, as it is | M | | `folder` | joined |
| B2 | One search and an honest Ask | L | `brain` | `find` | joined |
| B3 | Anything goes in | M | | `capture` | joined |
| B4 | Full backup and full export | M | | `keep` | joined |
| B5 | Bring your old brain along | M | B3 | `capture` | joined |
| B6 | People, companies, decisions, promises, dates | L | B2 | `records` | joined |
| B7 | Staying true | M | B6 | `records` | joined |
| B8 | From knowing to doing | L | B6, `schedules` | `today` | joined |
| B9 | Who may read what | M | B2 | `today` | joined |
| B10 | The Brain as files | M | B1, B2 | `records` | joined |
| B11 | Mac sources still missing (Mail, Calendar, Contacts, Safari, feeds, Health) | M | B1 | `capture` | joined |
| M1 | The note makes itself | M | | `meetings` | joined |
| M2 | Transcripts, languages, own words | M | | `meetings` | joined |
| M3 | A recording that survives | S | | `meetings` | joined |
| M4 | A summary you can trust | L | M1, M2 | `minutes` | joined |
| M5 | One press, from anywhere | L | M1, M3 | `minutes` | joined |
| M6 | Lock, keep, delete, play | M | M1 | `ask-meetings` | joined |
| M7 | Ask your meetings | M | M1, B2 | `ask-meetings` | joined |
| M8 | Who is speaking | L | M1, D5 | later | |
| M9 | Before the call | L | M1, B6 | `before-calls` | joined |
| M10 | After the call | M | M4, `mail`, `office`, B6 | `before-calls` | joined |
| M11 | Meetings Mercury did not hear | M | D6, `apps` | later | |
| M12 | A visible helper that joins calls | L | Tony | last | |
| M13 | Help during the call | L | M1, B2 | `call-help` | joined |
| L1 | "Are we ready?" | M | B6, B8, L7 | fifth wave | joined |
| L2 | Screens on request | L | B2 | `screens` | joined |
| L3 | Who decides what | M | `rooms`, `schedules` | `decide` | joined |
| L4 | The same for all of them | M | `rooms`, `mail` | `decide` | joined |
| L5 | Threads side by side | S | `rooms` | `decide` | joined |
| L6 | Seats | M | S5 | `server-apps` | joined |
| L7 | Board, proof and checking | L | `rooms` | `board` | joined |
| L8 | One decision, well put | S | L3, L7 | `decide` | joined |
| S1 | "At this computer" apart from "this person" | M | | `host` | joined |
| S2 | Accounts, passwords, sessions, links | M | | `accounts` | joined |
| S3 | The door, two people in two browsers | L | S1, S2 | `door` | joined |
| S4 | Every route has a rule, attack tests | M | S3 | `door` | joined |
| S5 | A second brain for each person on the server | L | S3, S4, B2 | `server-brain` | joined |
| S6 | Company models, limits, work with every Mac off | M | S4 | `server-brain` | joined |
| S7 | Quiet events, devices, leaving | M | S3 | `server-brain` | joined |
| S8 | Connected apps on the server, always on | M | S5, `apps`, `inbox` | `server-apps` | joined |
| S9 | Container and start checks | M | S5 | `server-ship` | joined |
| S10 | Backup, restore, update | M | S5 | `server-ship` | joined |
| S11 | Claude, Cursor and other agents on the server | M | S5 | `server-apps` | joined |
| S12 | Webhooks and public pages | M | S4, S6 | `server-apps` | joined |
| S13 | Proof before real company data | M | S1 to S12 | proof | under way: load run and security review done; its repairs and the guide tested by somebody who has nothing else are left |
| S14 | Company sign-in | M | S3, Tony's IT | later | |
| S15 | Ask Mercury from Slack | M | S5, S12, D6 | later | |
| C1 | The Mac opens the company workspace | M | S3, S4, S7 | `connect` | joined |
| C2 | Send to the company | M | C1, S5 | `connect` | joined |
| C3 | Your Mac keeps the server's backup | S | S10, C1 | `connect` | joined |
| C4 | On the phone, in the browser | M | S3, S5 | `phone` | joined |
| C5 | Move a workspace to the server | M | S5, B4 | `connect` | joined |
| C6 | Notes in step | L | B1, S5, C1 | `in-step` | joined |
| R1 | Signed app | S | D7 | later | |
| R2 | Updates from GitHub releases | M | R1 | later | |
| R3 | Licence and notices | S | D11 | later | |
| R4 | Proof pass: agents use the finished app as a person would, area by area | L | all | proof | under way: first round done (15 areas), its repairs run, see `_relay/plans/open-repairs/` |

### R1 Signed app (S)
Once Tony has the Apple Developer Program (D7): signing and notarising in the present release script, the certificate from the Keychain by its name, never in the repository. Test: a freshly downloaded app opens on another Mac without a warning, and permissions stay after an update.

### R2 Updates (M)
Mercury looks at the releases on GitHub `mysticalsin/mercury`, only when the person switched that on, checks the signature, shows what changes and installs after a yes. Test: a wrong signature and an older version are refused; a failed update leaves the old app usable.

### R3 Licence and notices (S)
The licence Tony chose (D11) as a file, and a list of the libraries used with their licences, made by a script and shown in Settings, About.

### R4 Proof pass (L)
Agents use the finished app as a person would, one area each: setup, chat and approvals, rooms, Brain, meetings, connected apps, schedules, Mac control, server with two people. Every row of `docs/rebuild/ACCEPTANCE.md` gets one of three words in `_relay/evidence/RESULTS.md`: seen working, not working, or not tried with the reason. What does not work is fixed and tried again.

## For whoever builds (Claude, Neon, Codex or another)

1. Read `../lanes/BRIEF.md` (rules, commands, tests), the design part of the page your ticket is on, and `docs/rebuild/CONTRACTS.md`.
2. Take a ticket whose needs are joined and that nobody has. Write your name into "State" in the same commit as your first change.
3. Work in your own worktree and branch from the newest joined branch. Tests first, see them fail.
4. A second agent tries to break the result. Fix what holds.
5. One person joins, one lane at a time, and runs all tests again on the joined code: Rust, Clippy, types, interface tests and a real interface build.
6. Push only to GitHub `mysticalsin/mercury`, only work branches. Tony merges.

The rules that decide everything else: Rust core, no new dependency, no telemetry, nothing faked, no silent change of model, every send, payment and deletion asks, on-device only is on by default, plain short English, no names or words of other products.

`../../tools/build-lanes.js` is the script that starts builder, reviewer and fixer for lanes of this plan.

## When is it done?

- Every ticket above except those waiting for Tony is joined, with its tests.
- The rows of sections I, J, K, M and R of `docs/rebuild/ACCEPTANCE.md` that these tickets name are tried, and the result is written into `_relay/evidence/RESULTS.md`.
- Two people used one server for a day, with one Mac off, and a restore was done by the guide.
- What could not be proven is named. "Free of faults" cannot be proven, and nobody should claim it.
