# Tidy folders

Mercury keeps notes as Markdown files that people also open in Finder and Obsidian. Until now every note was written directly into `Notes/`, and its folder was only a line inside the file. A vault with a few thousand imported notes was one long list on disk. From now on the folders on disk are the folders in Mercury.

## Where files go

| What | Place |
|---|---|
| A note without a folder | `Notes/Title.md` |
| A note in the folder `Work/Plans` | `Notes/Work/Plans/Title.md` |
| A note copied from an app | `Notes/<App>/<its folder there>/Title.md` |
| A meeting, task, orb or skill | `Meetings/`, `Tasks/`, `Orbs/`, `Skills/`, as before |
| An attachment | `Attachments/<note id>/`, as before |
| A template | `Templates/Name.md` |
| An older version of a note | `.rain/versions/<note id>/`, one Markdown file each |
| A deleted item | `.rain/trash/<item id>/`, as before |
| Settings, indexes, sync state | `.rain/` or the state folder of this computer, never next to notes |

Nothing else is written into the vault. No temporary or lock file stays behind.

## Rules

1. **One function decides the place.** Every way to add context uses it: writing, import, sync, zip, agents and MCP.
2. **Moving a note moves its file.** So do renaming and deleting a folder. A name that is taken gets a number. Nothing is ever overwritten.
3. **A folder that Mercury empties is removed**, when nothing but Finder's `.DS_Store` is left in it. A folder that a person made in Mercury stays in the list.
4. **The disk wins.** When a person moves a file to another subfolder, that is its folder from then on. Only a file directly in `Notes/` with a folder line inside is an older note that is not tidied yet, and keeps that folder.
5. **A crash never loses a note.** The file is renamed first and its folder line is written after. Between the two, rule 4 gives the right answer.
6. **Files that are away in a cloud service are not moved**, and their names count as taken.
7. **Existing notes stay where they are** until the person asks, or moves them. Other apps may point at those files.

## Tidying an existing vault

Settings, Storage gets one row, "Tidy folders", which appears only when some notes are not in their folder.

- It says how many notes would move and shows each old and new place before anything happens.
- "Move files" moves them. Skipped files are listed with the reason.
- "Undo" puts back what is still where Mercury put it.
- Links, ids, search, versions and attachments keep working, because none of them depend on the path.

## Code

The rules live in `workspace-core/src/places.rs` with their own tests. `vault.rs` asks it for a place and does not build paths itself. `vault.rs` is by far the largest file, so its note, folder and parsing parts move to modules of their own at the same time, without a change in behaviour.

## Around a note: trash, smart folders, templates, versions

All of it is in the Notes page. The library list opens each of them; no new page or address.

**Trash.** A window lists what was deleted, newest first. Each row has "Restore" and "Delete for good". Deleting for good and emptying ask first. A record (`item.json`) that cannot be read is listed too, with the reason and its place on disk, because it stops every note from being locked. It can be removed after the same question. One that is only away in a cloud service is listed and left alone. Deleting a note for good also removes its older versions.

**Smart folders.** A saved search over folder, tag, words, pinned and age (changed in the last N days, or not for N days). All that are filled in must match. Words are never looked for in the text of a locked note. They are made and removed in the library list and kept in `.rain/smart_folders.json`.

**Templates.** Plain Markdown in `Templates/`, so they can be written in any editor. "Templates" next to "New" starts a note with that text. A note can be saved as a template under a name that is not taken. Locked notes cannot. A removed template goes to the trash. An export holds the templates.

**Older versions.** Each time the title or text of a note changes, the form it had is written to `.rain/versions/<note id>/`. At most 30 versions and 2 MB per note are kept, the newest one always. A form that text from another computer replaced is kept for 30 days whatever these bounds say, so that a server cannot push the person's own text out by writing over a note again and again. "Versions" lists them, shows one and restores it; the present text becomes a version first. They are not searched, exported, or shown to agents and MCP.

**A locked note keeps no version.** Locking removes all of them, and the lock window says so. A lock that was cut short finishes this at the next start.

**Locking and unlocking follow three rules.** (1) Before the first change, one record in the state folder of this computer names every file the operation creates, replaces or removes, with a hash of its content, and every temporary file it writes through. A stop is repaired from that record at the next start: finished when the note was written, undone when it was not. Only named files with that content are touched. (2) A readable file is removed only after its encrypted form was read back and opens to the same content, and only while that encrypted form is unchanged. An encrypted file is never written over. (3) What is still readable, or still sealed, is read from the disk, and the error, the alert and the lock window show that one list.

**What the record holds.** Paths, so also the note's readable file name, the names of its attachments and, after an unlock started, its title; the app's own name for a synced note; hashes. Never the text or the passphrase. It is readable by its owner only and is removed as soon as the operation is done. It stays only while something is left that nothing else could find: the note cannot be read, or a file could not be renamed, moved or removed. A sealed list next to it keeps salted hashes of the places of readable files that were sealed, never their names.

**Editing while locked.** A note opened with its passphrase can be changed and saved. The new title, text and tags are encrypted in memory and only that is written, exactly as typed. A note that is not locked has passwords and keys replaced by `[REDACTED]` when it is saved, and the window says so. The passphrase stays in the window until "Lock note again" or until the page is left.

**Encryption.** A new lock needs a passphrase of at least 12 characters. The text, the encrypted record and each attachment are written as `rain-lock-v2:<rounds>:<salt>:<nonce>:<ciphertext>`: AES-256-GCM with a PBKDF2-SHA256 key of 600,000 rounds. A count below that or above 2,400,000 is refused. Each part is bound to the note it was locked in (the `lock_id` line), to what it is and to the key settings, so it opens nowhere else. Notes of the first form open as before and move to the second when they are next locked or changed; attachments that were already encrypted move when the note is next locked. A file counts as encrypted by what it holds, never by its name.

**Shared folders.** Before locking notes in a folder that several computers share, update Mercury on every one of them. An older version cannot open a newer lock and can spoil it.

**A file that cannot be opened.** A lock is not removed while one of the note's attachments cannot be opened, as when a sync service has not brought all of it. The person can try again later, or remove the lock and give that file up.

**What stays readable.** The folder, department, category, author, dates and pin of a locked note. When a note is locked, Mercury names other files in the vault that hold its title, a line of 40 characters or more of its text, or its id (copies made by the Finder or a sync service, templates, tasks, meetings, automation memory and runs). It changes none of them. Conversations that cited, read or quoted the note are hidden as a whole. Older backups, copies made elsewhere, and conversations or runs that could not be told apart can still hold what was readable.

**Titles of locked notes.** So that automations and agents never repeat one, the computer that locks a note keeps a salted hash and the length of its title in `locked.json` in its private state folder, never in the vault. A title is found however it is written: in capitals, with accents typed either way, broken over lines, inside marked text, a link or a file name. A note locked by an earlier version is found only as its title was typed, until it is locked again. Another computer that receives the vault does not have it, and does not hide that title from what it already wrote.
