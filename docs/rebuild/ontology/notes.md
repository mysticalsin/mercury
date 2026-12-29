# Notes, attachments and copies

Detail pages of the [ontology audit](README.md). Read at commit `2690177`; paths and line numbers are from the root of the repository at that commit. "Bug, confirmed by reading" means the code was followed from both ends, not that it was run.

## N1. A note's identity is not stored
**Concept:** an item should get one opaque id that is written down and never recomputed by a rename, move, lock or copy.

**Model fault**
- crates/workspace-core/src/vault/parsing.rs:47: a note without an id line takes one from its file name or path.
- crates/workspace-core/src/vault/parsing.rs:85: the same for a task.
- crates/workspace-core/src/vault/parsing.rs:108: the same for a skill.
- crates/workspace-core/src/vault/parsing.rs:128: the same for an automation.
- crates/workspace-core/src/meetings.rs:557: the same for a meeting.
- crates/workspace-core/src/vault.rs:1081-1108: two files with one id are told apart only in memory; the longer name gets `id-hash(path)`.
- crates/workspace-core/src/lock.rs:173-180: a lock can issue a new id; crates/workspace-core/src/lock.rs:244 keeps it in a second field, `lock_id`.

**Workarounds**
- crates/workspace-core/src/vault.rs:301: settles duplicate ids after a full read.
- crates/workspace-core/src/vault.rs:329: settles them again after one file is read.
- crates/workspace-core/src/lock.rs:176-177: guesses whether the id spells the title.
- crates/workspace-core/src/lock.rs:497-504: accepts `bound` or `bound-suffix` as one note.
- crates/workspace-core/src/lock/copies.rs:39-41: picks `lock_id` or the id.
- crates/workspace-core/src/lock/copies.rs:53-67: keeps salted marks of former ids.
- crates/local-brain-server/src/agent.rs:168: matches citations by present or former id.
- crates/local-brain-server/src/agent.rs:222: passes the former-id lookup to redaction.
- crates/local-brain-server/src/agent.rs:625: the same after an answer.
- crates/workspace-core/src/lock/journal.rs:41-45: records the id before and after.
- crates/workspace-core/src/lock/journal.rs:430-447: finds version folders of a lost id by title.
- crates/workspace-core/src/archive.rs:132-139: decides "same note, moved" by id and content.

**Stays with a better model** (a Finder copy arrives with the same id line, so copies must still be detected): crates/workspace-core/src/lock.rs:366-375, crates/workspace-core/src/lock.rs:399, crates/workspace-core/src/trash.rs:398.

**Harm**
- **bug, confirmed by reading (privacy).** An agent run stores the ids of the notes it read. crates/crew-core/src/agent_tools.rs:267-274 asks only whether a stored id is among the ids locked now. After a lock that changes the id, crates/crew-core/src/agent_tools.rs:278-291 returns nothing to hide, crates/crew-core/src/agent_tools.rs:310-345 neither flags the run nor deletes personal exports, and crates/crew-core/src/jobs.rs:42 and crates/crew-core/src/exports.rs:217 show its text. Nothing in crew-core calls `was_locked_as`. Reuse of the run as history is still blocked (crates/crew-core/src/agent_tools.rs:357-366). It needs a note whose file had no id line, or an id that spells its title, such as a file written outside Mercury.
- **bug, confirmed by reading.** A copy that was never saved has an id made from its path. Moving it (crates/workspace-core/src/vault/notes.rs:47-53) gives another id. Renaming the original to a longer name swaps which file owns the id (crates/workspace-core/src/vault.rs:1094-1096). The first save writes the suffixed id into the file, which ends the drift.
- **bug, confirmed by reading.** An id-less note that is renamed to `Plan 2.md` on a name collision during a move changes id, and that new id is then written.
- **possible, needs a run.** After a lock that changes the id, the window keeps the old id selected. apps/desktop/src/mercury/views/NotesStudio.tsx:410-415 then falls to another note, while the lock window can stay open with the passphrase typed (apps/desktop/src/mercury/views/NotesStudio.tsx:611-618, 633). A second press would lock that other note.
- The test at crates/local-brain-server/src/agent.rs:988 asserts that the id changes on lock.

**Fix:** store an id for every file and never change it on lock. Writing ids into files on first sight can make two computers that sync one vault write different ids, so write at first change or use an id derived the same way everywhere. Medium to large; stored run and chat ids need an alias map. A small fix for the privacy bug alone: have crew-core ask `was_locked_as`.

Verdict: holds in part: the derived, changing id is real and causes a privacy bug, but copy detection is needed anyway because other programs copy files.

## N2. A title is used as the reference between items
**Concept:** a machine-made relation should hold an id and show the current title.

**Model fault**
- crates/workspace-core/src/format.rs:123: `TaskItem.source` is a string holding `[[Note]]`, `[[Meeting]]` or `"Ask"`.
- crates/local-brain-server/src/agent.rs:671: writes the literal `"Ask"`.

**Workarounds**
- crates/workspace-core/src/vault/notes.rs:140-148: keeps old titles as aliases after a rename.
- crates/workspace-core/src/lock/edit.rs:46-52: the same rule for locked notes.
- crates/workspace-core/src/vault.rs:193-196: resolver one: title, id or alias.
- crates/workspace-core/src/graph.rs:150-158: resolver two: own name map, last title wins.
- crates/workspace-core/src/graph.rs:448-453: resolver three: first title wins.
- crates/workspace-core/src/hindsight.rs:653-659: resolver four, with a meeting-title fallback.
- crates/local-brain-server/src/agent.rs:470-473: resolver five, ignores id and `#section`.
- apps/desktop/src/mercury/views/NotesStudio.tsx:129-133: resolver six, in the window.
- crates/local-brain-server/src/vault_routes.rs:397-399: finds a meeting's tasks by action text and `[[meeting title]]`.
- crates/orbs-runtime/src/lib.rs:361: writes `[[title]]` as a task source.
- crates/orbs-runtime/src/lib.rs:400: finds an existing task by lower-cased title.

Considered and dropped: crates/mcp-server/src/tools.rs:219-223 and crates/crew-core/src/note_requests.rs:66-76 resolve a title that a caller typed, which is input, not a stored relation.

**Harm**
- **bug, confirmed by reading.** A rename adds the alias only if a note links to the old title (crates/workspace-core/src/vault/notes.rs:142-146). A task whose `source` is that title loses its link (crates/workspace-core/src/graph.rs:185-187).
- **bug, confirmed by reading.** After a meeting is renamed, "actions to tasks" creates every open task again (crates/local-brain-server/src/vault_routes.rs:397-399).
- **bug, confirmed by reading.** Two notes with one title resolve to different notes in the graph and in health, hindsight and Ask.

**Fix:** one resolver, and ids for task source and meeting action; keep `[[Title]]` for text a person writes. Medium; task sources need a one-time conversion.

Verdict: holds: no comment or document makes a title the intended identity of a machine-made relation.

## N3. Derived text does not record which notes it came from
**Concept:** tasks, automation memory and chat messages built from notes should carry note ids, as agent runs and citations already do.

**Model fault**
- crates/workspace-core/src/format.rs:123-124: a task has a title string and `orb`, no note ids.
- crates/workspace-core/src/lock/copies.rs:21-30: so salted title marks are kept in `locked.json`.

**Workarounds**
- crates/workspace-core/src/lock.rs:103-108: makes title marks.
- crates/workspace-core/src/lock/copies.rs:53-56: writes them at lock time.
- crates/workspace-core/src/vault.rs:441-447: collects titles to hide from assistants.
- crates/workspace-core/src/vault.rs:999-1077: matcher that replaces titles with "a locked note".
- crates/workspace-core/src/vault.rs:423-429: applies it to automations and runs.
- crates/workspace-core/src/vault.rs:435-437: applies it to the task list.
- crates/workspace-core/src/vault.rs:492-493: applies it to one task.
- crates/workspace-core/src/vault.rs:562-567: applies it to search hits.
- crates/local-brain-server/src/agent.rs:160-172: hides chats that quote a line of 12 characters or more.

Considered and dropped: crates/workspace-core/src/lock/copies.rs:71-113 names copies made outside Mercury, which no record of origin covers. crates/workspace-core/src/lock/journal.rs:401 and 429-449 are about file names and version folders (cause 1).

**Harm**
- Another computer does not hide the title. docs/rebuild/FOLDERS.md:68 says so, so this is a known limit, not a new bug.
- **bug, confirmed by reading (privacy).** Titles are hidden in a task only when `orb` is set (crates/workspace-core/src/vault.rs:1067-1076). Tasks made by MCP (crates/mcp-server/src/tools.rs:266-277), by an agent (crates/crew-core/src/agent_tools.rs:460-466) or by Ask (crates/local-brain-server/src/agent.rs:666-672) have no `orb`, so assistants read a locked title in them. docs/rebuild/FOLDERS.md:68 says agents never repeat one.
- docs/rebuild/FOLDERS.md:66: conversations that cannot be told apart stay readable (known limit).

**Fix:** store source note ids on machine-made items and hide by id; keep text matching for what a person typed. Medium; old items have no record.

Verdict: holds in part: provenance is missing, but text matching must stay for typed text, old items and outside copies.

## N4. A synced copy is not modelled apart from a note
**Concept:** one source link (app, external key, note id, last imported text, state) with its own lifetime.

**Model fault**
- crates/workspace-core/src/format.rs:84-89: `source_app`, `source_ref`, `source_copy` live on the note.
- crates/workspace-core/src/connectors.rs:172-186: a second half lives in a per-computer progress file.
- crates/workspace-core/src/lock.rs:474: `source_copy` takes the fake value `"unlocked"`.

**Workarounds**
- crates/workspace-core/src/lock.rs:245: replaces the reference with `locked:<hash>`.
- crates/workspace-core/src/connectors.rs:357-359: keeps locked references out of progress.
- crates/workspace-core/src/connectors.rs:368-370: rebuilds the reference-to-note map by scanning.
- crates/workspace-core/src/connectors.rs:373-379: tries the plain, then the hidden reference.
- crates/workspace-core/src/connectors.rs:562-565: drops progress for a locked copy.
- crates/workspace-core/src/connectors.rs:653-656: the same for account items.
- crates/workspace-core/src/connectors.rs:605: deletes only what this computer saw.
- crates/workspace-core/src/connectors.rs:731-745: infers user edits from hashes, writes "(your edits)".
- crates/workspace-core/src/connectors.rs:393-411: scrubs and checks progress files on lock.
- crates/workspace-core/src/lock/journal.rs:268-270: calls that scrub.
- crates/workspace-core/src/vault/notes.rs:264-266: a duplicate clears the source fields.

**Harm**
- **bug, confirmed by reading.** A deletion by the person is not recorded. crates/workspace-core/src/connectors.rs:567-594 and crates/workspace-core/src/connectors.rs:705-723 add the note again when the item changes at the source. No comment says this is wanted, and folder sources do remember a removal (docs/rebuild/PARITY.md:439).
- **bug, confirmed by reading.** A Finder copy keeps `source_ref`; `copies_of` collects into a map, so the list order decides which file sync updates or trashes.
- **bug, confirmed by reading.** The folder "Synced from this Mac" (crates/workspace-core/src/gateway.rs:331, apps/desktop/src/mercury/smart.ts:12) matches any `source_app`, so it lists pasted web links (crates/local-brain-server/src/routes_gateway.rs:354) and cloud account items.
- crates/workspace-core/src/hindsight.rs:362 counts any `source_app` as experience. No wrong result shown; removed as harm.

**Fix:** a source-link table keyed by external key, and a separate origin kind. Medium; existing fields and progress files must be read in.

Verdict: holds: the listed code exists only because nothing owns the link between a note and its source.

## N5. "Sealed" has no field; it is inferred from names
**Concept:** an attachment should have a stored state (plain, sealed, damaged), and its real name should be apart from its placeholder.

**Model fault**
- crates/workspace-core/src/format.rs:50-56: `NoteAttachment` has no state.
- crates/workspace-core/src/lock.rs:25-26: the states are the words `"Locked file"` and `" (still locked)"`.

**Workarounds**
- crates/workspace-core/src/lock.rs:207: trims `.locked` to recover the path.
- crates/workspace-core/src/lock.rs:212-216: appends it.
- crates/workspace-core/src/lock.rs:381: decides "ours" by suffix.
- crates/workspace-core/src/lock.rs:384: decides "must be readable" by suffix.
- crates/workspace-core/src/lock.rs:424: strips the suffix on unlock.
- crates/workspace-core/src/lock.rs:428: marks damage by editing the file's name.
- crates/workspace-core/src/lock.rs:544: refuses a file by both suffixes.
- crates/workspace-core/src/trash.rs:73-75: `sealed_by_lock` is title plus path suffix.
- crates/workspace-core/src/trash.rs:79-81: `kept_sealed` adds "has `was`".
- crates/workspace-core/src/trash.rs:322-323: restore compares that guess with the note's lock.
- crates/workspace-core/src/trash.rs:396: tests title or `kept`.
- crates/workspace-core/src/trash.rs:407: trims the suffix.
- crates/workspace-core/src/trash.rs:409-414: appends it and sets the placeholder title.
- crates/workspace-core/src/trash.rs:430: selects by placeholder title.
- crates/workspace-core/src/lock/journal.rs:392-393: finds still-sealed files by name.
- crates/workspace-core/src/lock/journal.rs:416: title, then content, then name.
- crates/workspace-core/src/lock/journal.rs:425: falls back to the suffix when unreadable.

Considered and dropped: crates/workspace-core/src/lock/edit.rs:59-63, crates/workspace-core/src/lock.rs:422 and crates/workspace-core/src/trash.rs:444 convert the first encryption format (old files).

**Harm**
- Name against content: crates/workspace-core/src/trash.rs:71-72 says the name is used on purpose, so that a damaged file is still known, and docs/rebuild/FOLDERS.md:64 says encryption is told by content. The two rules are deliberate; no wrong result found. "A rename would drop the state" removed: no rename of an attachment exists.

**Fix:** store state and original metadata on the record. Medium; infer once from old names. Content checks stay, since files can be damaged or changed outside.

Verdict: holds in part: names do carry state, but part of it is damage and tamper defence that a field alone would not replace.

## N6. Several notes can own one attachment
**Concept:** an attachment belongs to exactly one note; a copy copies the file.

**Model fault**
- crates/workspace-core/src/format.rs:91: a note lists paths, and several notes can list one path.

**Workarounds**
- crates/workspace-core/src/vault/notes.rs:58-60: collects files other notes use.
- crates/workspace-core/src/trash.rs:190: a deleted note copies shared files.
- crates/workspace-core/src/trash.rs:258: a deleted attachment does the same.
- crates/workspace-core/src/lock/journal.rs:256-257: keeps shared files when sealing.
- crates/workspace-core/src/lock/journal.rs:285-286: keeps them when undoing.
- crates/workspace-core/src/lock/journal.rs:371: keeps them when removing returned files.
- crates/workspace-core/src/lock/journal.rs:409-410: reports them as shared.
- crates/workspace-core/src/lock/journal.rs:459-462: leaves them out of leftovers.
- crates/workspace-core/src/lock.rs:436-437: gives a copy its own paths at unlock.

Considered and dropped: crates/workspace-core/src/vault/parsing.rs:17-21 is hostile input, crates/workspace-core/src/lock.rs:137-143 is crash repair, crates/workspace-core/src/versions.rs:164-169 handles late cloud sync, and crates/workspace-core/src/trash.rs:507-513 is ordinary lifetime of versions.

**Harm:** none seen. crates/workspace-core/src/vault.rs:1490 tests a Finder copy; docs/rebuild/FOLDERS.md:66 does not speak of shared files, so it was removed.

**Fix:** copy the files when a copy gets its own id. Medium. A Finder copy still shares until Mercury handles it, so some check stays.

Verdict: holds in part: shared ownership explains these checks, but outside copies keep creating it.

## N7. A locked note is a normal note with fake fields
**Concept:** a locked note has no readable title, body, links or tags; content should be `Sealed | Plain`.

**Model fault**
- crates/workspace-core/src/format.rs:72-82: `locked: bool` beside optional `encrypted_blob` and `sealed_meta`.
- crates/workspace-core/src/vault.rs:31: the body is the fake text `"[Locked Note]"`.
- crates/workspace-core/src/lock.rs:24: every title is `"Locked note"`.

**Workarounds that a type would remove** (placeholders and impossible states)
- crates/workspace-core/src/vault.rs:730: guards a locked note without ciphertext.
- crates/workspace-core/src/vault/notes.rs:22: the same before a move.
- crates/workspace-core/src/vault/folders.rs:85: the same for folders.
- crates/workspace-core/src/vault/parsing.rs:72: puts the placeholder body in.
- crates/workspace-core/src/graph.rs:93: keeps the placeholder title out of mentions.
- crates/local-brain-server/src/agent.rs:161: empties the placeholder body.
- apps/desktop/src/mercury/smart.ts:16: does not search the placeholder body.

**Checks that stay as a match on the type** (deliberate privacy rules or lock operations): crates/workspace-core/src/vault.rs:404,446,486,695,735,743,785,1172; crates/workspace-core/src/vault/notes.rs:73,220,253,307; crates/workspace-core/src/alerts.rs:252; crates/workspace-core/src/graph.rs:103,168; crates/workspace-core/src/hindsight.rs:360,654,660,757; crates/workspace-core/src/insights.rs:98,117; crates/workspace-core/src/gateway.rs:157,233; crates/workspace-core/src/templates.rs:53; crates/workspace-core/src/versions.rs:72,116,166; crates/workspace-core/src/format.rs:470,503; crates/workspace-core/src/connectors.rs:357,562,653,725; crates/workspace-core/src/archive.rs:212; crates/workspace-core/src/lock.rs:121; crates/workspace-core/src/lock/journal.rs:227,337,391,451; crates/local-brain-server/src/agent.rs:163,215,434,468,471,613; crates/local-brain-server/src/vault_routes.rs:214; crates/local-brain-server/src/enterprise.rs:392; crates/orbs-runtime/src/lib.rs:326.

**Harm**
- **bug, confirmed by reading (minor).** crates/workspace-core/src/graph.rs:446-464 has no locked filter and gets locked notes from crates/workspace-core/src/vault.rs:626 and 665, so they lower link density.

**Fix:** make content an enum. Medium; no data move.

Verdict: holds in part: only the placeholder and impossible-state code goes away; most checks are real privacy rules.

## N8. Meeting actions and summary exist twice
**Concept:** an action item and its task are one commitment, and a meeting has one summary. (Same root as Mac cause 2.)

**Model fault**
- crates/workspace-core/src/meetings.rs:16-21: an action has no id and no task link.
- crates/workspace-core/src/meetings.rs:452: the summary is written to front matter.
- crates/workspace-core/src/meetings.rs:461: and again to `## Summary`.

**Workarounds**
- crates/local-brain-server/src/vault_routes.rs:399: matches actions to tasks by text.
- crates/local-brain-server/src/vault_routes.rs:400-408: copies an action into a task.
- crates/workspace-core/src/meetings.rs:564: picks section, front matter or re-analysis.

Considered and dropped: crates/workspace-core/src/meetings.rs:529-535 is reading the Markdown format itself.

**Harm**
- **bug, confirmed by reading.** Finishing the task never ticks the action, so crates/workspace-core/src/alerts.rs:396 and crates/workspace-core/src/insights.rs:106 keep reporting it.
- **bug, confirmed by reading.** Editing the task title makes a second task on the next conversion.

**Fix:** ids on actions, the task as the record of state, one place for the summary. Medium.

Verdict: holds: the copy is a second record with no link back.

## N9. "Sent" is a free-text label on the item
**Concept:** "sent" is a relation (item, brain id, version sent).

**Model fault**
- crates/workspace-core/src/format.rs:92-94: `pushed_to` holds a display label.
- crates/workspace-core/src/meetings.rs:54: the same on a meeting.

**Workarounds**
- crates/local-brain-server/src/routes_gateway.rs:277: rebuilds the sent list from the label.
- crates/local-brain-server/src/enterprise.rs:400: blanks `pushed_to` to get a rule anyway.
- crates/local-brain-server/src/enterprise.rs:466-490: keeps a receipt and also writes the label.

Considered and dropped: crates/workspace-core/src/gateway.rs:207-213, 254, 289 matches a department a person typed against server labels, which is outside input.

**Harm**
- An edited note is not suggested again (crates/workspace-core/src/gateway.rs:233, crates/workspace-core/src/insights.rs:117). crates/workspace-core/src/gateway.rs:214 says only unsent items are suggested: deliberate, not a bug.
- "A second destination overwrites the first": crates/workspace-core/src/format.rs:92 says the field is the last one, and receipts keep earlier sends up to a limit. Removed as harm.

**Fix:** send records with brain id and content version. Small to medium.

Verdict: holds in part: there are two records of a send, but no wrong behaviour against the stated intent.

## N10. An imported skill's identity is its path
**Concept:** a department skill is known by its skill id, wherever it is stored.

**Model fault**
- crates/workspace-core/src/vault.rs:977-978: the path comes from the slug.
- crates/workspace-core/src/vault.rs:1090: duplicate ids are not settled for skills.

**Workarounds**
- crates/local-brain-server/src/enterprise.rs:662-663: changes the slug when two departments share it.
- crates/local-brain-server/src/enterprise.rs:672-673: calls copies whose path was not rewritten "withdrawn".

**Harm**
- **bug, confirmed by reading.** When a second department publishes the same slug, the first is saved under a new path, the old file stays with the same id, both are listed, and the reply calls the old one withdrawn. The window does not show that list (apps/desktop/src/mercury/api/client.ts:876).

**Fix:** look up by skill id before choosing a path. Small.

Verdict: holds: a lookup by id would remove the duplicate.

## N11. A note's folder has two sources of truth
**Concept:** the directory is the folder.

**Evidence:** crates/workspace-core/src/places.rs:62-73 reads directory and `folder:` line.

**Workarounds:** none that would go.

Considered and dropped: docs/rebuild/FOLDERS.md:26 and 29 make this deliberate ("The disk wins", old notes stay until asked). crates/workspace-core/src/places.rs:47-57 and 81-83 allow for names a person gave in Finder, crates/workspace-core/src/vault/notes.rs:20-54 moves files, and crates/workspace-core/src/tidy.rs converts old vaults.

**Harm:** none seen.

Verdict: rejected: it is a documented rule for old vaults and Finder, with one clear winner.

## N12. "Note" and "version" each name two things
**Concept:** one word per concept.

**Evidence:** crates/crew-core/src/note_requests.rs:63 (Brain entry), crates/workspace-core/src/format.rs:193-198 (skill `version` and `version_of`), crates/crew-core/src/entry.rs:15 (revision number).

**Workarounds:** none; no code translates between the meanings.

**Harm:** none seen.

Verdict: rejected: naming only, which the brief does not count.

## Looked like one, is not
- `crates/workspace-core/src/lock/journal.rs` records, temp files and `finish_locks`: crash safety.
- `.icloud` markers and "file may be locked by now" filtering: cloud-folder behaviour.
- `is_bound` and first-form branches: reading an old encryption format.
- Templates as files named by file name: a deliberate simple kind.
- Task `# title` body heading: cosmetic Markdown.
- `search.rs` postings beside SQLite: performance.
- Trash kinds `damaged` and `away`: reporting unreadable records.

## Not read, or only searched
- Lock and connector tests, most of `connectors/databases.rs` and `documents.rs`.
- `crypto.rs`, `defense.rs`, `embed.rs`, `genui.rs`, parts of `hindsight.rs`, `search.rs`, graph layout.
- Most of `cloud_sync.rs` and `enterprise.rs`, plus oauth, llm and voice routes.
- crew-core beyond the run, export and note tools; most of mcp-server; the window beyond `smart.ts` and `NotesStudio.tsx`.
