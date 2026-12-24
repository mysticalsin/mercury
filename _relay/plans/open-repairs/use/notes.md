# notes

## use

```json
{
 "tried": [
  {
   "row": "-",
   "what": "Start my copy, create a workspace, open Notes",
   "result": "works",
   "seen": "Welcome note shown. nohup fails inside the command sandbox, so start.sh and the browser steps ran outside it. Extra copies ran only inside use/notes (empty: 48582, big: 48584); all are stopped."
  },
  {
   "row": "K01",
   "what": "Note with heading, checkboxes, [[link]], web link, table, code, callout, emoji title, attached PNG and three ways of embedding it; restart",
   "result": "works",
   "seen": "All rendered in Preview and survived the restart. Ticking in Preview changed the file and showed on Tasks. Attaching a picture adds a chip only, not an embed in the text."
  },
  {
   "row": "K02",
   "what": "Folders (Test/Plans), move a note, tags, pin, template save and use, trash with confirm and restore, smart folder",
   "result": "partly",
   "seen": "All worked, files moved on disk, pin survived restore. Folders cannot be renamed or deleted. Two smart folders may share a name. Cmd+S does nothing while the Tags field or Folder list has focus."
  },
  {
   "row": "-",
   "what": "Older versions: preview and restore",
   "result": "works",
   "seen": "Old text shown first; restoring wrote the file and kept the replaced state as a new version."
  },
  {
   "row": "-",
   "what": "Daily note",
   "result": "not possible here",
   "seen": "No daily-note control in the Notes page or its source; I found none promised in the plan either."
  },
  {
   "row": "-",
   "what": "Rename a linked note; backlinks",
   "result": "partly",
   "seen": "Wikilinks, Markdown link and canvas file card rewritten, count shown. Links written with an alias are rewritten too."
  },
  {
   "row": "A4",
   "what": "Lock a note, then search notes, state, search database and log for its words and title",
   "result": "works",
   "seen": "No match for any of five words or the title after locking; still none while unlocked. Wrong passphrase refused in plain words. Cmd+K finds nothing."
  },
  {
   "row": "B9 (ticket)",
   "what": "Close a folder to agents, then pretend agent: tools, search_notes, search_brain, list_files, read_note by id",
   "result": "works",
   "seen": "'Nothing found', 'I did not find this', 'No files', 'There is no note with this id that can be read'. Same for the locked note. An open note was found and read. I could still read the closed one."
  },
  {
   "row": "-",
   "what": "Agent add_note with a folder, approve the card",
   "result": "fails",
   "seen": "Card said 'Folder: Secret Clients' and later 'Test/Plans'; both notes landed in Notes."
  },
  {
   "row": "B10 (live)",
   "what": "Tidy folders: preview, move, undo",
   "result": "works",
   "seen": "Preview named the one file, it moved, Undo moved it back."
  },
  {
   "row": "B2",
   "what": "Add, edit, rename and delete files outside Mercury while open; edit the open note outside while typing",
   "result": "works",
   "seen": "List updated within seconds. Conflict gave 'Save mine over it' / 'Discard mine'; the outside text was kept in Older versions. Saving back to a connected folder after approval not tried."
  },
  {
   "row": "B5 (live)",
   "what": "Conflict with an outside change, history, unsaved text across navigation and reload",
   "result": "partly",
   "seen": "409 with clear choice; typed words survived page change and reload. /append /replace /rewrite and two browser windows not tried."
  },
  {
   "row": "B1 (ticket)",
   "what": "Obsidian-like folder (properties, aliases, embeds, callout, canvas, nested list, CRLF, BOM, broken header, Latin-1) as notes folder; checksums before and after; edit, tick, pin",
   "result": "partly",
   "seen": "15 files byte-identical after opening; each edit changed only its own line. A Latin-1 file is silently missing; canvas words are not found in the search box; properties such as status or renewal are shown nowhere; ![[Note#heading]] shows as a link chip only."
  },
  {
   "row": "K11",
   "what": "Export the vault and import the zip into an empty copy; import it twice; broken zip",
   "result": "partly",
   "seen": "Notes, task, template, attachment and locked note byte-identical; second import added nothing. Closed-folder setting and smart folders lost. Broken zip message is technical: 'invalid Zip archive: Could not find EOCD'."
  },
  {
   "row": "-",
   "what": "Settings, Privacy, Export everything, Save everything to a folder",
   "result": "works",
   "seen": "137 files including notes/.rain/closed.json and smart_folders.json; the locked note's words appear only in my own chat message that quoted one. Bringing it back was not tried."
  },
  {
   "row": "B1 (live)",
   "what": "Import txt, md, csv, docx, xlsx, pdf, html as Brain documents; twice; broken, empty and password files; zip",
   "result": "partly",
   "seen": "All seven read with the right words. Twice gives duplicates. Broken and password files are accepted as 'No readable text'. ZIP refused in plain words. Empty file says 'Check the size of empty.txt.' File sizes show as '0.00 MB'."
  },
  {
   "row": "B5 (ticket)",
   "what": "Bring your old brain along with a zip of Markdown: list, import, same again, undo; broken and password zip",
   "result": "works",
   "seen": "'2 notes will come', then '0 notes will come. 2 notes already here.', Undo removed both. The .txt was left out ('1 files that no page shows'). Both bad zips: 'This ZIP could not be opened.'"
  },
  {
   "row": "K03",
   "what": "Attach 9 MB, 12 MB, 60 MB; import a 20 MB zip",
   "result": "fails",
   "seen": "9 MB attached. 12 and 60 MB show 'Failed to buffer the request body: length limit exceeded'. The zip imports, then the program stays busy with database errors."
  },
  {
   "row": "K04",
   "what": "Press Cmd+N on several screens; phone quick capture",
   "result": "fails",
   "seen": "Cmd+N opens 'Hire an agent'. Phone-width camera button saves text into Notes/Inbox ('Saved, and searchable'). The Mac global shortcut cannot be tried in a browser."
  },
  {
   "row": "B10",
   "what": "Notes at 1360x900, 900x700, 390x844 (emulated)",
   "result": "partly",
   "seen": "No sideways scroll. The library panel is squeezed to 168 px so folders, tags and Trash are hidden. 90% and 130% text size not tried."
  }
 ],
 "findings": [
  {
   "title": "New does nothing when a locked note is at the top of the list",
   "severity": "blocks",
   "steps": "Lock a note so it is the newest (or select it). Go to Notes, All notes, and press New. It also happens after selecting an empty folder, or after a restart.",
   "expected": "An empty draft opens.",
   "seen": "The pane keeps showing 'Locked note / Unlock with passphrase'. No title field appears. Seen three times.",
   "picture": "$SCRATCH/use/notes/shots/27-newafterlocked.png",
   "where": "apps/desktop/src/mercury/views/NotesStudio.tsx:341 (isLockedView ignores isNew)",
   "repair": "const isLockedView = Boolean(!isNew && rawActive?.locked && !unlockedCache[rawActive.id]). Test: with a locked note first in the list, New shows the title field."
  },
  {
   "title": "After importing a 20 MB zip of large notes the app answers with database errors for many minutes, also after a restart",
   "severity": "blocks",
   "steps": "Fresh workspace. Make a stored zip of 20 files Big/n0..19.md, each 'mosswhale line\\n' x 70000 (about 1 MB, within the 5 MB text limit). Vault, Import a zip. Wait for 'Imported 20 files', then add a task, search, or quit and start again.",
   "expected": "The import finishes and the app stays usable.",
   "seen": "Import reported after 51 s. More than 6 minutes later the program used 30-90% CPU and logged 'database is locked' every few seconds. Tasks showed 'All (0)' and 'The local database could not complete this request' although the task file was written. Search took 45 s and 52 s (after restart). SIGTERM did not stop it (three times; I used kill -9). Reproduced on two fresh copies. The trigger is synthetic: very many short lines per note.",
   "where": "crates/crew-core/src/extract_claims.rs:93-94 (readable() counts newlines from the start of the text for every line, quadratic; top Mercury frame in a process sample), driven by the records errand at crates/crew-core/src/records.rs:592-622",
   "repair": "Count line numbers incrementally while walking the pieces, and do the reading outside the database write, in bounded steps that stop on shutdown. Test: readable() on 70,000 lines finishes in under a second; a request during record sync does not get 500."
  },
  {
   "title": "'Export the vault' leaves things out without saying: pictures in your own folders, the list of folders closed to agents, and smart folders",
   "severity": "blocks",
   "steps": "(a) Use a folder with attachments/acme-chart.png and Clients.base, Export the vault, list the zip. (b) Tick 'Agents may not read this folder', make a smart folder, export, import into an empty copy.",
   "expected": "'A zip of the whole vault': pictures come along and the closed folder stays closed, or the page says what is left out.",
   "seen": "(a) Zip has no picture and no .base file, twice; 'Not exported.txt' names only the Latin-1 file, so embeds break after moving. (b) In the new copy Secret Clients is unticked, so agents may read it, and my smart folder is gone.",
   "picture": "$SCRATCH/use/notes/empty/shots/87-closed-lost.png",
   "where": "crates/workspace-core/src/archive.rs, in_archive() and export_zip() at line 200: only Mercury's own folders, .md and .canvas; .rain/closed.json and .rain/smart_folders.json are not added",
   "repair": "Export every visible file the folder listing reads plus .rain/closed.json and .rain/smart_folders.json, and accept them on import (merging closed entries). Test: export and import a folder with a lower-case attachments/ picture and a closed folder, then compare files and closed state."
  },
  {
   "title": "Every new note starts with a fake checklist item that turns into a real task",
   "severity": "wrong",
   "steps": "Notes, New, type a title only, Save, open Tasks.",
   "expected": "An empty note and no task.",
   "seen": "The file holds '- [ ] First checklist item' and Tasks lists 'First checklist item' under To do. The same text is prefilled on every New, also on the phone layout.",
   "picture": "$SCRATCH/use/notes/shots/10-tasks-fake.png",
   "where": "apps/desktop/src/mercury/views/NotesStudio.tsx:434",
   "repair": "Start with an empty body (body: from ?? \"\"); the placeholder already explains checklists. Test: a new note saved with only a title adds no task."
  },
  {
   "title": "The approval card for an agent's note shows a folder that is then ignored",
   "severity": "wrong",
   "steps": "In Mercury's chat with the pretend model: call add_note {\"title\":\"Agent peek\",\"text\":\"xyz\",\"folder\":\"Secret Clients\"}, then press Add note.",
   "expected": "The note goes where the card says, or the card does not name a folder and the tool refuses the field.",
   "seen": "Card: 'Folder: Secret Clients'. File: Notes/Agent peek.md. Same with 'Test/Plans'.",
   "picture": "$SCRATCH/use/notes/shots/32-agentadd.png",
   "where": "crates/crew-core/src/own_cards.rs:14-60 lists every input field; crates/crew-core/src/agent_tools.rs:554-568 add_note reads only title and text",
   "repair": "Reject fields that are not in the tool's schema, or show only schema fields on the card. Test: an add_note call with an extra 'folder' never produces a card naming it."
  },
  {
   "title": "The search box says 'I did not find this' for words that are on a canvas",
   "severity": "wrong",
   "steps": "Notes folder with Boards/Plan.canvas holding 'Canvas idea: dragonfruitbadger'. Press Cmd+K and type dragonfruitbadger.",
   "expected": "The canvas is listed (the plan says canvas text is searchable).",
   "seen": "'0 results' and 'I did not find this'. GET /api/search?q=dragonfruitbadger returns the canvas hit.",
   "where": "apps/desktop/src/shell/mind.js:104-105 (kinds has no 'canvas', so the hit is filtered out at line 118)",
   "repair": "Add a canvas entry to kinds and open it read only. Test: a canvas hit from the API appears as a row in the palette."
  },
  {
   "title": "Damaged and password-protected documents are accepted as if they had been read",
   "severity": "wrong",
   "steps": "Brain, Add a source, Files and notes, Document: add a truncated .docx, a garbage .pdf or .xlsx, or an encrypted .docx.",
   "expected": "Refused in plain words: damaged, or needs a password.",
   "seen": "The window closes with no message and each file appears in To review with only 'No readable text. Download the file or add a note.' Sources count goes up.",
   "picture": "$SCRATCH/use/notes/shots/59-review-broken.png",
   "where": "crates/crew-core/src/extract.rs:184-188 swallows the parse error, 206-208 replaces it with 'No readable text'",
   "repair": "For purpose Brain return 422 'This file is damaged or protected by a password' when document() fails. Test: a truncated docx and an OLE-encrypted docx are refused."
  },
  {
   "title": "Attaching a file over about 11 MB shows a programmer's error and never states the limit",
   "severity": "wrong",
   "steps": "Open a note in Edit, attach a 12 MB file.",
   "expected": "'This file is larger than N MB, so it was not attached.'",
   "seen": "Toast 'Failed to buffer the request body: length limit exceeded' (HTTP 413), for 12 MB and 60 MB.",
   "picture": "$SCRATCH/use/notes/shots/79-toobig.png",
   "where": "crates/local-brain-server/src/vault_routes.rs:21 and :41; apps/desktop/src/mercury/views/NotesStudio.tsx:632-646 sends without checking size",
   "repair": "Check file.size in uploadAttachmentFile and say the limit, and map 413 to the same words. Test: a file over the limit gives that sentence and no request."
  },
  {
   "title": "Adding the same document twice creates two identical entries",
   "severity": "wrong",
   "steps": "Add call-summary.txt and contract.pdf as Brain documents, then add the same two again.",
   "expected": "'Already in the Brain', nothing new.",
   "seen": "Each appears twice in To review and Sources goes from 8 to 10. No notice.",
   "picture": "$SCRATCH/use/notes/shots/57-dups.png",
   "where": "apps/desktop/src/shell/add-knowledge.js:166 and the upload handler behind it (crates/crew-core/src/capture.rs:191 already keys captures by sha256, this path does not)",
   "repair": "Compare the file's hash with existing sources of the same person and workspace and say it is already there. Test: two uploads of the same bytes give one source."
  },
  {
   "title": "Renaming a note rewrites links that used its other names, changing your wording",
   "severity": "wrong",
   "steps": "Note with aliases [Acme, ACME Corp]; other notes say 'met [[Acme]] team' and 'Signed with [[ACME Corp]]'. Rename the note.",
   "expected": "Alias links stay as written, since they still lead to the note.",
   "seen": "Both become [[Acme master record]] in the daily notes. Seen on two renames.",
   "where": "crates/workspace-core/src/vault/notes.rs:270-272 (names.find also matches aliases and every match of the note id is rewritten)",
   "repair": "Return None when the written name is one of the note's aliases and not its old title, file name or path. Test: rename keeps [[Alias]] unchanged."
  },
  {
   "title": "A file that cannot be read is silently missing from your notes",
   "severity": "wrong",
   "steps": "Put Clients/latin1.md (a Latin-1 byte 0xE9) in the folder and use it as notes folder. Look at All notes and the Vault page.",
   "expected": "The page names the file and why it is not shown.",
   "seen": "Vault says 'It holds 7 notes' for 8 note files; no mention anywhere on screen. Only the export's 'Not exported.txt' says 'This file is not UTF-8 text'.",
   "picture": "$SCRATCH/use/notes/shots/50-vaultpage.png",
   "where": "crates/workspace-core/src/vault.rs:355 and :384 collect problems(); no route or apps/desktop/src/mercury/views/VaultView.tsx shows them",
   "repair": "Send problems with the vault overview and list them on the Vault page. Test: a non-UTF-8 file appears in that list."
  },
  {
   "title": "Moving a note to another folder leaves the old folder name written in the file",
   "severity": "wrong",
   "steps": "In a note's details pick Folder Test/Plans and Save. Read the file header.",
   "expected": "folder: \"Test/Plans\" or no folder line.",
   "seen": "The file is in Notes/Test/Plans/ but still says folder: \"Notes\" (two notes). Obsidian would show the wrong property.",
   "where": "crates/workspace-core/src/vault/header.rs:145 (the old header is parsed with the new path, so folder looks unchanged and the old line is kept)",
   "repair": "Compare with the path the file was read from, or always rewrite an existing folder line that differs from the note's folder. Test: move a note and read the header."
  },
  {
   "title": "Command N hires an agent; there is no quick capture on the computer screen",
   "severity": "wrong",
   "steps": "On Today press Cmd+N. Press Cmd+/ to see the list of shortcuts.",
   "expected": "Row K04: quick capture opens over any screen.",
   "seen": "'Hire an agent' opens. The shortcut list gives Cmd+N as 'Hire an agent'. Quick capture exists as a phone-only button and a Mac-app global shortcut (Control+Alt+C, not testable here).",
   "picture": "$SCRATCH/use/notes/shots/41-capture.png",
   "where": "apps/desktop/src/shell/shell.js:267 (n:['hire'])",
   "repair": "Map Cmd+N to the existing Quick capture dialog and move hiring to another key, or correct row K04 with the owner's agreement. Test: Cmd+N opens 'Quick capture'."
  },
  {
   "title": "In a smaller window folders, tags and Trash disappear inside a tiny box",
   "severity": "annoying",
   "steps": "Open Notes at 900x700, then at 390x844.",
   "expected": "Folders and Trash are visible or clearly reachable.",
   "seen": "The library panel is 168 px high with about 600 px of content and no visible scroll bar: at 900 'Trash' is cut in half and no folders show; on the phone only 'All notes' and 'Pinned' show.",
   "picture": "$SCRATCH/use/notes/shots/77-phone-top.png",
   "where": "apps/desktop/src/mercury/styles/rain.css:824-838 (fixed 168px grid row)",
   "repair": "Give the row minmax(168px, 45%) on desktop widths and turn the library into a collapsible folder picker on phones. Test: Trash is inside the visible box at 900x700."
  },
  {
   "title": "Folders can be created but never renamed or deleted",
   "severity": "annoying",
   "steps": "Make a folder, then look for rename or delete: right-click it, select it, look at its row.",
   "expected": "Rename and delete (when empty or with a preview).",
   "seen": "Right-click does nothing; the only option under a selected folder is 'Agents may not read this folder'. A misspelt folder stays in the list.",
   "picture": "$SCRATCH/use/notes/shots/14-folder.png",
   "where": "apps/desktop/src/mercury/views/NotesStudio.tsx:533 (only createFolder); crates/workspace-core/src/vault/folders.rs:45 already has rename_folder",
   "repair": "Add a folder menu with Rename (using rename_folder) and Delete for empty folders. Test: rename a folder in the interface and check the files moved."
  }
 ],
 "ideas": [
  "Fix the two things that stop a working day first: New with a locked note on top, and a large import that leaves the database locked; both have small, located causes.",
  "Make 'Export the vault' and the Vault page honest: take every file along (including closed-folder choices) and list anything skipped or unreadable, so a move to a new Mac can be trusted.",
  "Give a desktop quick capture on Cmd+N and an empty new note with a 'Today' daily note, so writing something down between two meetings takes one key."
 ],
 "notTried": [
  "I04 (sync a folder of 1,000 files and change one)",
  "B9 live row: quitting during an agent run and reopening",
  "B10 ticket: the Brain written as files and edited outside",
  "Page commands /append, /replace, /rewrite, and a conflict between two browser windows (only an outside editor)",
  "Saving to a connected folder only after approval",
  "ChatGPT, Claude, Notion and Evernote exports in 'Bring your old brain along' (only a Markdown zip)",
  "Bringing the 'Export everything' zip back with Full backup, Bring everything back",
  "Text size 90% and 130%, full screen, light theme",
  "Pictures and pptx as Brain documents, drag and drop onto a note, voice capture",
  "Very long note titles, and pressing Save twice quickly",
  "Anything that needs the Mac app (global keys, menu bar, Touch ID)"
 ]
}
```
