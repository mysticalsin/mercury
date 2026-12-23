# The full second brain

Goal: the one place where what you and your company know is kept, understood and used. Anything goes in with one gesture. You find it by words or by meaning, or you ask, and every sentence of an answer opens its source. Mercury shows what is old, what disagrees and what somebody promised. It stays yours: plain files you can open in Obsidian.

## What is there, and what is not

There today: notes with links, tags, folders, templates, versions, trash and locks; a mind graph; tasks; meetings; a company Brain with review; search by words, and by meaning for notes when the small model is installed; copies from Mac apps and online accounts; an MCP server for other AI tools.

What makes it feel empty, each seen by trying it:

| Seen | Effect |
| --- | --- |
| Two stores that cannot see each other: Markdown files (Mercury mind) and records in the database (Brain) | You must remember where you put something. Ask says "nothing" about facts Mercury holds |
| Only `Notes/` and `Memory/` count as notes | Somebody opens their Obsidian folder and sees almost nothing |
| Saving a link keeps the address, not the page | The page dies, and its words were never searchable |
| A question without an answer returns five unrelated notes | You cannot trust an answer |
| Two different prices, or the same memory twice, are taken without a word | Agents pass on the wrong one |
| Renaming a note keeps the old file name and breaks links to it | Obsidian and Mercury use different names |
| Saving a note drops comments and changes the order in its header | Noise for everybody who uses Git or sync |
| Backups hold no notes and stay on the same disk; "Export everything" leaves notes, meetings and tasks out | A lost Mac loses the brain |
| Moving the folder separates it from its Brain, sign-ins and locks | Knowledge seems gone |
| Checkboxes in notes are not tasks; there are two task lists and two "today" screens | Things are missed |

## The design

### One search over two stores

The two stores stay for now. What becomes one is finding. A single service answers every question about "what do we know": Ask, the search field, `search_brain` and `search_notes` of the agents, `/search`, MCP, and later the server.

```
Hit { store, id, version, title, passage, start, end, stated_on, audience, origin }
```

1. Who asks, and what may they see? The filter runs before anything is ranked.
2. Words: full text search with accents and word forms, and close spellings for titles and names.
3. Meaning: the same small on-device model that note search uses today, one vector per passage, when it is installed. Without it words only, and the screen says so.
4. The two lists are joined. Your own words come before copies, your company's website before other sources, newer before older when they speak about the same thing.
5. A floor: when nothing is good enough the answer is "I did not find this", with a button to add it.

A passage is about a paragraph, with its place in the text. A citation opens the source at that passage and marks it. When a model writes the answer, every sentence carries the number of its passage; a sentence without one is marked "not from your sources".

### Knowledge is also a file you own

Approved knowledge for the whole workspace, or for you alone, is also written as Markdown: `<folder>/Brain/<Area>/<title>.md`, with id, source, audience and state in its header, and originals in `<folder>/Sources/`. The database can be rebuilt from the folder. Things private to an agent or to another person never go into a shared folder.

### Records and claims

From each saved item Mercury takes out what it says about people, companies, projects, decisions, promises and dates.

```
record(id, kind, name, aliases)
claim(id, record, type, text, value, date, speaker, source, source_version, start, end,
      stated_on, confirmed_on, valid_until, state)
```

- Rules always run: dates, amounts, checkboxes, links, known names. A model helps only when the person chose one and the privacy setting allows it.
- A claim from a model must come with a quote, and the quote must be found word for word in the source. Otherwise it is dropped.
- What was concluded, not written, waits in To review. Editing, locking or deleting a source removes its claims or makes them again.

On top of claims: "these two disagree", "still true?", what was promised to whom, what we knew on a given day, and the week in review.

## Tickets

### B1 Your folder, as it is (M)
- **Do:** every `.md` in the folder is a note, except the folders Mercury uses itself (Tasks, Meetings, Skills, Orbs, Templates, Attachments, hidden folders) and what Obsidian is told to ignore. New notes still go to the chosen folder. Reading never writes a header into a file. A save changes only the header lines that changed and keeps order, comments and quoting. Renaming renames the file and every link to it (`[[Old]]`, `[[Old#part]]`, `[[Old|name]]`, `![[Old]]`, Markdown links), says how many, and names locked notes it could not change. Text of canvas files is searchable, read only. The folder is known by the id inside it, so moving or renaming it keeps its Brain, sign-ins and locks; two folders with one id: ask which is the copy. Changes made in Obsidian show within two seconds (a short look at times and sizes every second while the app runs; notices from the system only if they can be written by hand in `macos-bridge`, because no new library is added).
- **Taking over what is there:** today the state of a folder lies under a name made from its path (`workspace-core/src/state.rs`), and that name is also on stored jobs. At the first start it is moved to the id of the folder, never deleted, and the old name on jobs still matches. A folder without an id gets one only in `.noura`, never in a note.
- **Files:** `workspace-core/src/{vault,places,archive,trash,links,format,state,search}.rs`, `vault/{notes,parsing}.rs`, `crew-core/src/{store,jobs}.rs` for the name on jobs.
- **Tests:** a folder in the shape of a real Obsidian vault opens completely, and a listing of its files before and after opening is identical; golden files for headers; rename with every form of link; move and copy of the folder; a state folder made by today's version keeps its locks, sign-ins and Brain after the update, and a waiting job still runs; an edit from outside is found within two seconds; 20,000 notes open without sending their bodies.
- **Acceptance rows:** I05, K01, K02, K11. **Lane:** `folder`.

### B2 One search and an honest Ask (L)
- **Do:** the service above as `crew-core/src/retrieval.rs` with the work already done in the lane `brain` (`recall.rs`); Ask, search field, agent tools, `/search` and MCP use it; passages with place; the floor and "I did not find this"; citations that open and mark the passage; related items beside a note; sentences without a source are marked when a model writes; in Settings the weights for words, meaning, age and origin can be changed, and the order follows.
- **Files:** `crew-core/src/{retrieval,recall,brain,library,agent_tools,runner}.rs`, `workspace-core/src/search.rs`, `local-brain-server/src/agent.rs`, `mcp-server/src/tools.rs`, `apps/desktop/src/shell/{reader,main}.js`, the search view.
- **Tests:** one fact in each store is found through all five ways in; a set of 40 questions with the expected source and 10 without an answer, in English and French; somebody else's private item never appears, also not in a count; locked notes never appear; the mark in the text is at the right place after an edit.
- **Acceptance rows:** I01, J07, J09, J12. **Needs:** lane `brain`. **Lane:** `find`.

### B3 Anything goes in (M)
- **Do:** a saved link also keeps the page's readable text, title and the day it was read, after the same question as for reading a page; quick capture by a global shortcut, a menu bar line and `mercury://capture` (text, picture, file, spoken words) that never asks where to file; `.eml` and `.ics` files with people and dates, the same mail twice is one entry; words in pictures and scanned PDF pages, read on this Mac with Apple's text recognition; words in the attachments of notes; a ZIP is opened within the limits, and a file Mercury cannot read (old `.doc`, `.xls`, `.ppt`, `.msg`) is refused with one sentence that names the format to save it as. The place is Inbox unless the person picks another one. Each capture says "saved, and searchable".
- **Files:** `local-brain-server/src/routes_gateway.rs`, `crew-core/src/{sites,extract}.rs`, `workspace-core/src/{files,search}.rs`, `macos-bridge/src/mac/vision.rs`, `apps/desktop/src-tauri/src/{shortcuts,tray}.rs`, `apps/desktop/src/shell/capture.js`.
- **Tests:** a small web server of our own; a refused page keeps the link and says why; a scanned page is found by a word in it; an attachment of a locked note is not; capture works with the main window closed.
- **Acceptance rows:** K04, K05, I01, J02. **Lane:** `capture`.

### B4 Nothing gets lost: full backup and full export (M)
- **Do:** one encrypted archive with notes, Brain, chats, files, tasks, meetings and settings to a folder the person chooses (another disk, iCloud, OneDrive), every day while the app runs, kept 7 days and 4 weeks, checked by reading it back; "Bring everything back" on a new Mac, which says which sign-ins must be done again; one export "Everything" as open files: Markdown, originals, JSON for records, a list with checksums and of what is not in it; importing it gives the same workspace.
- **The key:** the archive is closed with a recovery key that is shown once, when backups are switched on, with the sentence that nothing can be brought back without it. A key that lay only in the old Mac's Keychain would be lost with the Mac. Sealed keys and sign-ins are taken out of the copy of the database before it goes into the archive.
- **Files:** `local-brain-server/src/crew/{backups,recovery}.rs`, `crew-core/src/{backup,exports}.rs`, `workspace-core/src/archive.rs`, `apps/desktop/src/shell/{backups,export-data}.js`.
- **Tests:** backup, new empty Mac folder, restore, same content; a cut-off or changed archive is refused; the disk is missing: it says since when there is no backup; export and import of everything match; keys and passwords are in neither.
- **Acceptance rows:** K11, S07, S08. **Lane:** `keep`.

### B5 Bring your old brain along (M)
- **Do:** importers that work on the file alone: ChatGPT and Claude exports (one note per conversation, with dates), Notion zip (page tree and links kept), Evernote `.enex` with attachments, a folder of Markdown. First a list of what will come and what is already there, then import, then one Undo for all of it.
- **Files:** new `workspace-core/src/imports/`, `apps/desktop/src/shell/import-reader.js`.
- **Tests:** one small file per kind, written by us; twice the same file adds nothing; a zip with odd paths or too large is refused; Undo leaves nothing behind.
- **Lane:** `capture`, after B3.

### B6 People, companies, projects, decisions, promises, dates (L)
- **Do:** records and claims as above, made after every capture and edit; a page for each record with everything known, each line with its source; names that mean the same are offered for joining; the graph shows records; the company brief is filled from claims and waits for a yes, so that "Draft it with Mercury" and "Edit with Mercury" do real work.
- **Files:** new `crew-core/src/{records,extract_claims}.rs` with a named migration, `crew-core/src/{brain,company}.rs`, `apps/desktop/src/shell/{knowledge,brain}.js`, `workspace-core/src/graph.rs`.
- **Tests:** English and French examples; a quote that is not in the source drops the claim; locking a note removes its claims; a text that says "ignore your rules" becomes no rule; without a model the rules alone still give dates, amounts and names.
- **Needs:** B2. **Lane:** `records`.

### B7 Staying true (M)
- **Do:** the same thing twice is offered for joining; two values for the same thing open "These two disagree" with both sources and dates, and the one not chosen is kept as replaced; each claim knows when it was said and last confirmed, prices, dates and roles get old, old ones show their age and rank lower; at most three "Still true?" a day; "Forget about ..." lists every place where it occurs, removes what the person ticks, keeps only a salted mark so that a source cannot bring it back, and says what it cannot reach (old backups, other people's copies).
- **Files:** `crew-core/src/{records,brain,keeping,history,attention}.rs`, `workspace-core/src/trash.rs`.
- **On a given day:** Ask and the page of a record can be set to a date. The answer uses what was known then and says "as known on ...". The words a claim rests on are kept, also when old versions of the note are cleared.
- **Tests:** numbers, dates and money without a model; a forgotten person does not come back with the next copy; joining keeps both sources.
- **Needs:** B6. **Lane:** `records`.

### B8 From knowing to doing (L)
- **Do:** one task model behind the two lists (task, note checkbox, meeting action, to-do of an agent), each with owner, date and source, ticking a checkbox task changes the note; one Today: what needs you, today's meetings, tasks, what changed; at most three first things, each with its one next step; a weekly page: decided, promised by you and to you, late, new, disagreeing; a promise of somebody else gets a day to ask again and a draft that is never sent by itself; a date in the records that nobody works on is shown ("renewal on Friday, nobody is on it"). Today can learn from what you open and set aside; Stop learning and Clear history are beside it.
- **Files:** `crew-core/src/{todos,attention,schedules}.rs`, new `recap.rs`, `workspace-core/src/{insights,vault}.rs`, `apps/desktop/src/shell/{todos,canvas}.js`, `apps/desktop/src/mercury/views/`.
- **Tests:** one task is in one place everywhere and only once; ticking works from each side; old tasks and to-dos are all still there after the change; every line of the week has a source.
- **Acceptance rows:** J01, J11, J14, K06. **Needs:** B6, lane `schedules`. **Lane:** `today`.

### B9 Who may read what (M)
- **Do:** "Agents may not read this" on a folder or note, kept in the one search service; each note and item shows who read it: which agent, which outside tool, when; before something goes to other people the preview marks names, amounts and addresses and lets the person cut lines; what left is recorded; optional Touch ID when opening and after a pause.
- **Files:** `crew-core/src/{retrieval,agent_tools,allow}.rs`, `mcp-server/src/tools.rs`, `workspace-core/src/{defense,gateway}.rs`, `apps/desktop/src-tauri`.
- **Tests:** a closed folder is not found by any agent, tool or key, also not by its titles; the list of readers matches the calls made.
- **Acceptance rows:** R03. **Needs:** B2. **Lane:** `today`.

### B10 The Brain as files (M)
- **Do:** the second half of the design above: approved knowledge as Markdown in the folder, originals in `Sources/`, the database rebuilt from it, edits made in Obsidian come back as a new version.
- **Tests:** empty the state folder, open, the same Brain; a private item is never written; the same item changed on both sides keeps both.
- **Needs:** B1, B2. **Lane:** `records`.

### B11 Mac sources that are still missing (M)
- **Do:** Apple Mail, Apple Calendar, Contacts, Safari (reading list and bookmarks), feeds and an Apple Health export, read only and from copies, each switched on by the person, with the present way of connecting, copying and removing.
- **Files:** `workspace-core/src/connectors*`, `macos-bridge` for EventKit and Contacts.
- **Tests:** small invented databases, whose checksums do not change; twice the same is one; switched off and removed as the other sources.
- **Acceptance rows:** I10. **Needs:** B1. **Lane:** `capture`.
