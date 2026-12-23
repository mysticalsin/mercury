# Remaining work, in tickets

Source: `_relay/evidence/ACCEPTANCE-MAP.md` (209 checks: 27 proven, 21 code only, 61 partly, 69 missing, 27 need the running app, 4 in progress). Row numbers refer to `docs/rebuild/ACCEPTANCE.md`.

How to use: take one ticket, write your tool's name in "Owner", work in your own worktree and branch, follow `_relay/plans/AGENT-BRIEF.md`. Verify the gap in the code first, the audit read code and ran nothing. Do not take a ticket that has an owner.

## Wave 1: before anyone relies on the app

| Ticket | Rows | Work | Owner |
|---|---|---|---|
| T01 | R02, R04, App rows | Connect the app directory to server, interface and agents | claude, `target/swarm/apps` |
| T02 | A06 | A locked note still shows its title, file name, tags and attachment names on disk. Seal them, rename the files, extend the test at `vault.rs:1837` | free, after the vault merge |
| T03 | J08 | Ask saves notes and tasks without asking. Return a draft with Save and Discard (`local-brain-server/src/agent.rs:628`) | free, after the vault merge |
| T04 | M01, M02, M03, M08, M09, L17 | Meetings: Record and Stop that use `recordMeeting` and `hearComputer`, a consent tick before any listening, and file transcription | claude, `target/swarm/meet` |
| T05 | F08, C02, C03, D02, D06, E01, J03 | Interface: tables and task lists in chat, Enter opens the first match, settings found by plain words, setup resumes and repeats, schedule from a hiring sentence, brain speed independent of refresh rate | claude, `target/swarm/polish` |
| T06 | F04 | Stop keeps the partial reply | free |
| T07 | F07 | Attached pictures reach models that can see (`Block::Image` exists, `crew-core` never makes one) | free |
| T08 | K02, I02, A07 | Trash view, smart folders, templates, older versions of notes, editing a note that is unlocked for a moment | free, after tidy folders |
| T09 | none | Choosing connected folders, the save folder and local tool addresses in the Mac app. Today only command line flags | free |
| T10 | none | Tidy folders, `docs/rebuild/FOLDERS.md` | claude, after the vault merge |
| T11 | S07, S08 | Backup before a database change, and restore | free |
| T12 | M14 | Hide Mercury's windows from screen sharing | free, after the Mac fixes |

## Wave 2: larger features
| Ticket | Rows | Work |
|---|---|---|
| T20 | L03 to L07, L09 to L13, L18 to L21 | Dictation into other apps: key, typing, modes, vocabulary, history |
| T21 | M05 to M07, M10 to M13 | Spoken assistant: answer key, read aloud, voice chat, live suggestions |
| T22 | G02 to G04, G06, G09, A15 | Agent actions: scripts, git, long commands, "always allow" per folder, undo after approval, saved passwords |
| T23 | I10, R03, J09, J11, O03, C10 | Apple Mail, Calendar, Safari, feeds and Health import, timed access for outside tools, recall weights, recap, site sign-in, `mercury://` links |
| T24 | S11 | Updater. Needs Tony's Apple certificate |

## Decisions for Tony
- **Hover (N02 to N17):** the code is in the repository, but the app does not contain it. `PLAN.md` says it does. Embed it, or take it out of the first version.
- **Cmd N:** `PARITY.md` says Hire, `ACCEPTANCE.md` says quick capture.
- **Languages (Q04):** English only today.
