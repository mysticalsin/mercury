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
