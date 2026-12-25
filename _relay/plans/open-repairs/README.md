# Open repairs

State of 25 December 2026. Two rounds looked for faults: a security review of the server (17 areas, 102 findings) and testers who used Mercury by hand (15 areas, 211 faults). Twenty-two repair jobs followed, then a second round of the hosting guide (19 faults, all repaired) and three reviewers who read the last packages (22 problems, 17 repaired). What was found and what became of every single point stands in `_relay/evidence/SECURITY-REVIEW.md` and `_relay/evidence/USED.md`; the long texts of the findings and the task of each job are in the history of this folder (commit `4e849644`).

This page holds only what is still open. Take a point from the top, work as `BRIEF-repairs.md` says, and delete its line here in the same commit. `BRIEF-use.md` says how a tester works, `BRIEF-security.md` how a reviewer works; the tools they name are in `_relay/tools/`.

## 1. Faults a tester saw and nobody repaired

- **An agent's card for a page, a note, a task or a memory cannot be corrected before the yes** (annoying). Only mail and the drafts of the local tools have Edit. `apps/desktop/src/shell/decisions.js:57`: offer Edit on these cards too and save the changed input before the approved call runs. Test: edit a `save_page` card, approve, the file holds the edited text exactly once.
- **An agent's question cannot offer choices to click** (annoying). `crates/agent-engine/src/run.rs:35-46`: an optional list of options for `ask_user`, shown as buttons on the card beside the free answer. Test: two options give two buttons, and the pressed one is the answer.
- **The first round of a folder in step shows only a grey button** (annoying; about 50 seconds for 210 notes). `apps/desktop/src/shell/in-step.js:71-73` waits for the whole round: return at once, say "Sending, N of M" and look again.
- **Outlook, Salesforce, LinkedIn chosen in the first setup change no suggestion** (annoying), and Teams is not listed. `crates/crew-core/src/catalog.rs:113-324`: templates name single apps; name kinds instead (mail, calendar, customers).
- Smaller: an import of a folder has no "Select all"; a file whose title ends in `.md` gets the ending twice; the page for a new password also asks for the name; the properties of an Obsidian note are shown nowhere.

## 2. Left by the builders

Every point was named by the builder or by the second agent who attacked the repair. None of them stops anybody; they are ordered by area.

**A full disk on a server**
- Under 200 MB of free space the background worker is not stopped, and asking an agent, lowering a role or closing a folder to agents is refused.
- One member with two slow uploads can hold both places for large uploads; several attachments at once can go over a person's limit.
- A restore cannot bring back a secret or an outside agent that was removed by mistake. A changed `MERCURY_SECRET_KEY` on the same disk is not handled (read, not tried).
- No test: the room check for the sound of meetings, the alert after a failed backup, clearing old copies made before an update, the 503 when the session check fails after a request.

**People, workspaces and rights on a server**
- An admin cannot cancel or renew an invitation that their list shows as a member's. A link takes every invitation that was open when it was made; links made before this change accept none.
- "Forget for everybody" by a manager still removes later changes in rooms the manager is not in.
- Model settings without a provider answer "ok" and save nothing. After a hand-over nobody sees the old lines of a record.
- The notes folder of a person who left stays on the server until somebody deletes it by hand; `local-brain admin people` names it, `what-to-do.md` says how.

**Backup and restore**
- A restore upload that takes longer than the first-owner link (one hour) is refused at its end.
- `before-restore/` keeps the rows of a deleted account until the next restore; a new server does not know who was deleted after the backup.
- The two `docker compose` commands for a restore in `docs/hosting/what-to-do.md` were never run (no container on the build computer).

- The daily check of websites, copies of connected accounts, automations, schedules and mail rest after a restore. That the copies of accounts rest has no test.

**What leaves the Mac for a company's server**
- PDF, pictures, old Office formats, objects and macros inside a file are not opened; the page says so.
- A move does not check tasks and board cards that were written from a locked note. Locked titles typed into chats are not cut.
- The search for passwords finds "Bearer <token>" and one-word assignments only.

**Foreign files (PDF, Office, ZIP)**
- A file that was too slow to read stays refused until a person asks again or Mercury restarts.
- The ZIP of a Health export, Mercury's own archive import, Apple Notes bodies and pictures are still opened in the main process.
- The reading process is a process of its own, not a sandbox. Two readers of 256 MB on a server with 512 MB were not tried.

**Words of other people and runs a model wrote**
- Titles of room tasks written by a colleague that become steps of a plan carry no writer's name.
- A tool that sends, but whose name and description do not show it, can still run without a card on "Just do it". Sending tools are recognized by their name.
- "Show again" on a screen card sends a title written by the model as the person's message (read, not tried).
- After one file was read, a chat keeps "has read something from outside", so even a typed "Run X" asks for a card there. Question for the owner.
- Schedules and runs saved before this change carry no such marks.

**Notes in step with a company server**
- A plain file without an id of its own that is renamed and edited in the same round is still a deletion plus a new file, and leaves a copy in the trash.
- A change of capitals is refused by a server that was not updated, and holds back an edit of the same file.
- On a Linux server a file that differs only in capitals and appears between listing and renaming would be overwritten (read, not tried).
- When a replacement changes text and properties, the old properties are neither in the history nor in the trash.
- When another computer replaces a note, its old text is kept whole in the history, also a line that looks like a password, until the note is locked or the history is cleared.

**Keys for AI tools**
- A room key reads everything since it was let in, and nobody is told that a colleague's tool reads a shared room. Question for the owner.
- The limit of one archive import at a time has no test. Redirecting a planned run sends the earlier task text as the person's own prompt.
- The pill "Connected" lies over a long command line. "Check" on a stopped program starts it without a question.

- A key for chosen notes follows the note's id. A copy of that note that keeps the written id and has a shorter file name takes the id over (read, not tried).

**The brain and records**
- Today lists the eight newest promises made to you that were marked received.
- "Forget" with a joined spelling that is only a surname also finds other people of that surname; a join that is removed is removed in all of the person's workspaces.
- A meeting day without a time is kept at noon UTC. In the zones UTC+13 and +14 it could read as a day off (not tried).
- A record that joins several statements of one sentence shows only the first value.
- Adding a web page again whose words changed takes its approved words out of use until they are reviewed.
- An export holds every file of the notes folder; an import refuses more than 200 MB or 100,000 files.
- Not read by a second person: the graph, the studios, briefs, saved views, alerts, the PDF writer and the layout from Markdown to Word.

**Rooms and the board**
- A step of a plan or a task that a person completed is never judged by a model. Ticking a room task done closes its card even while a check runs, and also when the card waits for somebody else's decision. Question for the owner.
- While an agent works in a room its steps count as a change, so sharing or deleting that room from the chat can be refused until it is quiet.

**Chats and agents**
- Changing the model, the instructions or the tools of an agent still ends a waiting run without a warning.
- Deleted files stay on the computer when a workspace moves to a server; only the owner of a file sees it under "Recently deleted".

**Meetings**
- Teams transcripts with one space before the time are not read as timed. In a recording from one microphone another person's "I will" is marked as yours.
- Text typed into a meeting stays in the browser's storage until Save, Cancel or sign-out.

**Notes**
- A notes folder with 20 MB: the first overview took 9.4 s and a search 2 to 4 s in a debug build on a busy Mac; renaming a folder with 20 notes of 1 MB took minutes. Each move reads the vault again.
- Importing a ZIP accepts every file that is not hidden.

**Files agents make**
- Text files in Latin-1 or Windows-1252 and tables with semicolons and decimal commas are refused with a sentence. No font is embedded in PDFs, so Vietnamese, Chinese, Japanese and Korean are refused by name and Word is offered.

**Today, tasks, schedules**
- French time words in the sentence for a schedule are not read. Tasks on the board cannot be ordered by hand.
- An attendee called Will or Mark can be given an action that begins with that word.

**First hour and settings**
- The quick capture inside the app has no voice button. In an ordinary browser window Command N belongs to the browser.
- Photos of other members are not shown. Escape in the first setup still skips it.

## 3. Not proven

- No host was tried: `deploy/render.yaml`, `deploy/fly.sh`, `deploy/fly.toml` and the container were never run for real. The facts about Render and Fly in the guide were read on 24 December 2026.
- GitHub's own checks cannot start until the owner raises the Actions budget.
- Real vendors: every connected app, Google and Microsoft mail and calendar were tried against a stand-in only.
- Real models: all runs used a pretend model.
- On a real Mac with a person in front of it: Touch ID, the microphone with a headset, a real call, two screens, a real iPhone, a real certificate, two computers.
- Many of the tests written with the repairs were not seen failing first; the reports in `USED.md` and the commits say which.

## 4. Waits for the owner

- A yes to download `rusqlite` 0.39.0 with its SQLite (about 5.3 MB, crates.io): the present SQLite 3.50.2 has the WAL-reset fault that 3.51.3 repairs.
- A yes to download container images and the languages, speech and embedding models (decision D5).
- Decisions D1 (where a company's data lives) and D2 (which model on the server, who pays) before a first real server; an Apple Developer certificate (D7), a license (D11), registrations at vendors (D6).
