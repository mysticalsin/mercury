# Remaining work

**Newest plan, 23 December 2026: [brain-and-backend/README.md](brain-and-backend/README.md).** It holds everything that is still open: the full second brain, meetings, the last abilities, features that did nothing, and the backend that can be hosted and connected, with order, times and decisions. The lanes it names are in [lanes/README.md](lanes/README.md). The tickets below stay as history: T08, T11, T12, T20 to T22 and most of T23 are merged or part of a lane now.

Code goes only to GitHub `mysticalsin/mercury`, never to Azure.

## Older tickets

Source: `_relay/evidence/ACCEPTANCE-MAP.md` (209 checks: 27 proven, 21 code only, 61 partly, 69 missing, 27 need the running app, 4 in progress). Row numbers refer to `docs/rebuild/ACCEPTANCE.md`.

How to use: take one ticket, write your tool's name in "Owner", work in your own worktree and branch, follow `_relay/plans/AGENT-BRIEF.md`. Verify the gap in the code first, the audit read code and ran nothing. Do not take a ticket that has an owner.

## Wave 1: before anyone relies on the app

| Ticket | Rows | Work | Owner |
|---|---|---|---|
| T01 | R02, R04, App rows | Connect the app directory to server, interface and agents | merged |
| T02 | A06 | A locked note still shows its title, file name, tags and attachment names on disk. Seal them, rename the files, extend the test at `vault.rs:1837` | merged |
| T03 | J08 | Ask saves notes and tasks without asking. Return a draft with Save and Discard (`local-brain-server/src/agent.rs:628`) | merged |
| T04 | M01, M02, M03, M08, M09, L17 | Meetings: Record and Stop that use `recordMeeting` and `hearComputer`, a consent tick before any listening, and file transcription | merged |
| T05 | F08, C02, C03, D02, D06, E01, J03 | Interface: tables and task lists in chat, Enter opens the first match, settings found by plain words, setup resumes and repeats, schedule from a hiring sentence, brain speed independent of refresh rate | merged |
| T06 | F04 | Stop keeps the partial reply | merged |
| T07 | F07 | Attached pictures reach models that can see (`Block::Image` exists, `crew-core` never makes one) | merged |
| T08 | K02, I02, A07 | Trash view, smart folders, templates, older versions of notes, editing a note that is unlocked for a moment | claude, `target/swarm/tidy` |
| T09 | none | Choosing connected folders, the save folder and local tool addresses in the Mac app. Today only command line flags | merged |
| T10 | none | Tidy folders, `docs/rebuild/FOLDERS.md` | merged |
| T11 | S07, S08 | Backup before a database change, and restore | claude, `target/swarm/models` |
| T13 | N02 to N17 | Embed Hover as a library, safety gates first | merged, off by default; 8 checks on a real Mac open (`docs/rebuild/HOVER.md`) |
| T12 | M14 | Hide Mercury's windows from screen sharing | claude, `target/swarm/hover` |
| T14 | A06 | Third round on locking: no lock or unlock may leave words readable, or a deleted attachment sealed, without saying so | merged |

## Wave 2: larger features
| Ticket | Rows | Work |
|---|---|---|
| T20 | L03 to L07, L09 to L13, L18 to L21 | Dictation into other apps: key, typing, modes, vocabulary, history |
| T21 | M05 to M07, M10 to M13 | Spoken assistant: answer key, read aloud, voice chat, live suggestions |
| T22 | G02 to G04, G06, G09, A15 | Agent actions: scripts, git, long commands, "always allow" per folder, undo after approval, saved passwords |
| T23 | I10, R03, J09, J11, O03, C10 | Apple Mail, Calendar, Safari, feeds and Health import, timed access for outside tools, recall weights, recap, site sign-in, `mercury://` links |
| T24 | S11 | Updater. Needs Tony's Apple certificate |

## Decisions for Tony
- **Hover:** decided on 22 Dec 2026, it is part of the first version (T13).
- **Cmd N:** `PARITY.md` says Hire, `ACCEPTANCE.md` says quick capture.
- **Languages (Q04):** English only today.
