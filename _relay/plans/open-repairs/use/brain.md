# brain

## use

```json
{
 "tried": [
  {
   "row": "-",
   "what": "Start my own copy, create a workspace, pick the pretend model",
   "result": "works",
   "seen": "Ran on 48600. It had to run outside the command sandbox, where nohup failed ('can't detach from console'). Copy and browser are stopped."
  },
  {
   "row": "I01",
   "what": "Add a text memory about a customer (area Customers)",
   "result": "works",
   "seen": "Listed under Customers, counted on Overview, read into Records with its source, found in the search palette."
  },
  {
   "row": "I01",
   "what": "Add a web page by link (made-up address, no internet)",
   "result": "fails",
   "seen": "'Allow it this once?' appears, but Allow once, Cancel and Enter do nothing. Only Escape closes it. No second request is sent."
  },
  {
   "row": "I01",
   "what": "Add a document with accents and emoji in its name; add an image",
   "result": "works",
   "seen": "Both wait in To review. Keep it moved the document into Business and Records. The image got the pretend model's description."
  },
  {
   "row": "I01",
   "what": "Add a folder with .env, hidden folder, .exe, empty file, broken PDF and a subfolder",
   "result": "partly",
   "seen": ".env, hidden file and .exe were skipped. One empty file stopped the whole import (HTTP 422). Without it, three files arrived and the broken PDF said 'No readable text'."
  },
  {
   "row": "I01",
   "what": "Agent searches the Brain and its citation is opened",
   "result": "works",
   "seen": "Only approved text came back, not the refused one. [1] opened the item with the passage marked, and 'Read by Mercury' was logged."
  },
  {
   "row": "I02",
   "what": "Edit a memory, open Earlier versions, restore v1, reload",
   "result": "works",
   "seen": "v1 and v2 are in history, restore asks first, and the restored text survived reload."
  },
  {
   "row": "I02",
   "what": "Rename an item and compare the lists",
   "result": "fails",
   "seen": "Area page shows the new title. Sources, All documents and Overview keep the old one (seen with two items)."
  },
  {
   "row": "I03",
   "what": "Agent suggests facts: submit, refuse, edit before keeping, keep",
   "result": "works",
   "seen": "Only the submitted one reached To review, stayed pending after an edit, and was saved after Keep it. The refused one is nowhere. Saying No stops the whole run and says so."
  },
  {
   "row": "I08",
   "what": "Fail a first sync of a connected app",
   "result": "not possible here",
   "seen": "Needs a real sign-in and internet."
  },
  {
   "row": "I11",
   "what": "Remove a source, then Restore it from To review > Deleted",
   "result": "works",
   "seen": "Item, its record lines and its Brain file went, and Restore brought back the item and file."
  },
  {
   "row": "B10",
   "what": "Switch on the Brain as files, edit a file as Obsidian would, look at the switch-off choices",
   "result": "works",
   "seen": "Markdown files with headers appeared, the outside edit came back as a new version, and switching off offers keep or trash (I cancelled)."
  },
  {
   "row": "B10",
   "what": "Edit in the window while the same file changed outside",
   "result": "works",
   "seen": "'This changed in another window. Reopen it before saving.' The outside text was kept."
  },
  {
   "row": "-",
   "what": "Change access of a source to Just me",
   "result": "works",
   "seen": "Source list then said 'Just me' and the Brain file header said 'only you'."
  },
  {
   "row": "B6",
   "what": "Records from a memory, a document and notes written in the folder",
   "result": "partly",
   "seen": "Decisions, promises, dates, amounts and names written as 'Claire Martin is the CFO of Northwind Ltd' work. 'procurement director' and 'procurement manager' give no person."
  },
  {
   "row": "B7",
   "what": "Two day rates, the same line twice, one person written two ways",
   "result": "works",
   "seen": "'These two disagree' with both sources. Choosing moved the other to Replaced, Put it back worked, and Join put the Martin lines on Claire Martin."
  },
  {
   "row": "B7",
   "what": "A decision that replaces another one",
   "result": "fails",
   "seen": "'Paris, this replaces Frankfurt' and 'Frankfurt' both stay as current decisions, and no button marks one as replaced."
  },
  {
   "row": "B7",
   "what": "Still true? on a note dated March 2025 (I cleared the once-a-day mark in my own copy's database and restarted)",
   "result": "works",
   "seen": "Two questions on Today. No moved the price to Replaced, Yes showed 'Confirmed December 24', and the note was unchanged. Each question shows twice, in First and in Needs you."
  },
  {
   "row": "B7",
   "what": "Look at a record as known on an earlier day",
   "result": "fails",
   "seen": "'Nothing is known under this name any more' with no date field or way back until reload."
  },
  {
   "row": "B7",
   "what": "Forget about a person: list places, tick all, delete, then search files and database",
   "result": "partly",
   "seen": "Full-name lines, the uploaded file and the company fact went. The joined short spelling stayed in a note, and the full name stays in the record_joins table."
  },
  {
   "row": "B2",
   "what": "Open the source from a record line",
   "result": "partly",
   "seen": "The Brain item or note opens, but the line is not marked."
  },
  {
   "row": "N2",
   "what": "Are we ready? on a person",
   "result": "partly",
   "seen": "Listed 2 open promises and left out 'I will send ... statement of work' from my uploaded document."
  },
  {
   "row": "-",
   "what": "Double click on Add memory, spaces only, accents and emoji, restart with data",
   "result": "works",
   "seen": "One item only, the button stays off for spaces, and everything was there after restart."
  },
  {
   "row": "-",
   "what": "Look at Brain pages at 1360x900, 900x700 and 390x844",
   "result": "works",
   "seen": "No sideways scroll or clipped controls on the pages I pictured."
  }
 ],
 "findings": [
  {
   "title": "'Allow once' does nothing, so a web page can never be added while 'on this computer only' is on",
   "severity": "blocks",
   "steps": "Brain > Add a source > Files and notes > Webpage, type https://example.invalid/a, Add webpage, then click Allow once (or Cancel, or press Enter).",
   "expected": "The window closes and the page is read, or a clear failure is shown.",
   "seen": "The window stays and no request follows. Escape closes it and the form shows the question itself as the error. The window also has no padding, with text and buttons on its edge.",
   "picture": "$SCRATCH/use/brain/shots/17-webpage.png",
   "where": "apps/desktop/src/shell/ui.js:201 cancels every submit event, including the form method=dialog built in apps/desktop/src/mercury/ask.ts:12-21. The same askOnce is called from shell/api.js:32, mercury/api/client.ts:702 and mercury/audio.ts:109.",
   "repair": "In ui.js skip forms with method 'dialog' (if (event.target.method !== 'dialog') event.preventDefault()) and give the dialog the normal dialog padding. Test: load ui.js, call askOnce, click Allow once, expect true."
  },
  {
   "title": "Forget leaves lines that use the other spelling of a person I joined, and the person comes back",
   "severity": "wrong",
   "steps": "Note with 'Sophie Laurent is the director of Umbrella Ltd.' and 'Mrs. Laurent wants the invoice split in two.' Records > Join the two names. Forget about > Sophie Laurent > tick all > Delete for good.",
   "expected": "Both spellings are listed and removed, and only a salted mark stays.",
   "seen": "'Mrs. Laurent wants the invoice split in two.' stays in the note and Records shows a person 'Laurent' again. Same with 'Mrs. Martin' after Claire Martin. record_joins still holds 'laurent|sophie laurent' and 'martin|claire martin' in plain text.",
   "picture": "$SCRATCH/use/brain/shots/55-forgot-again.png",
   "where": "crates/crew-core/src/forgetting.rs:369 (term() is built from the typed words only); the record_joins rows are never read or removed there.",
   "repair": "Add every key joined to the typed name to the search terms (listed so the person can untick them) and delete those record_joins rows. Test: join, forget, assert no line with the alias and no join row."
  },
  {
   "title": "Looking at an earlier day can leave a person's page empty with no way back",
   "severity": "wrong",
   "steps": "Records > Claire Martin > As known on > a day before the notes existed (2026-12-01). Then Records > Claire Martin again.",
   "expected": "Name and date field stay, saying nothing was known on that day, with Back to today.",
   "seen": "Only 'Nothing is known under this name any more.' and a Records button. Reopening the person gives the same until the whole app is reloaded.",
   "picture": "$SCRATCH/use/brain/shots/25-asknown.png",
   "where": "crates/crew-core/src/records.rs:936-954 answers 404 when no claim exists by that day; apps/desktop/src/shell/known-records.js keeps the chosen day for that page and draws the date field only on success.",
   "repair": "Resolve the name from today's claims and return an empty list for the earlier day; also reset the day when leaving the page. Test: page with 'on' before the first claim returns 200, the name and no lines."
  },
  {
   "title": "My own promises written in an uploaded document are not counted as promises",
   "severity": "wrong",
   "steps": "Upload a .md with 'I will send Claire Martin the statement of work by 12 January 2027.', Keep it, open Claire Martin > Are we ready?, then Today.",
   "expected": "It is one of the open promises, as mine or with an unknown owner.",
   "seen": "'2 things are open' leaves it out and Today does not show it, while Records lists it under Promises.",
   "picture": "$SCRATCH/use/brain/shots/30-ready.png",
   "where": "crates/crew-core/src/records.rs:122 (every upload is 'inferred', so own=false), extract_claims.rs then blanks the speaker, and recap.rs:153 drops claims with no speaker.",
   "repair": "Treat a file or typed memory that the reader added and approved as their own, or show speakerless promises as 'who?'. Test: approved upload with 'I will' appears in recap::promises."
  },
  {
   "title": "Ordinary job titles are not recognised, so the main contact never appears in Records",
   "severity": "wrong",
   "steps": "Save 'Marie Dupont, procurement director at Acme Retail, decided on 12 November 2026 to renew for one year.' or a note 'Paul Bernard is the procurement manager at Globex Ltd.' and open Records.",
   "expected": "People Marie Dupont and Paul Bernard, company Acme Retail.",
   "seen": "No person for either and no company Acme Retail. Records shows only the promise and dates.",
   "picture": "$SCRATCH/use/brain/shots/08-records.png",
   "where": "crates/crew-core/src/extract_claims.rs:53 (ROLE allows only a fixed few words before director or manager).",
   "repair": "Allow one or two words before director, manager, officer and lead (and add partner, consultant, VP). Test: both sentences above give the person and the company."
  },
  {
   "title": "A note saved under People becomes a person whose name is the whole sentence",
   "severity": "wrong",
   "steps": "Add knowledge > Memory > area People > 'Zoë Ångström-Lefèvre 🌟 prefers e-mail.' with no title, then Records.",
   "expected": "A person 'Zoë Ångström-Lefèvre' with that line, or no new person.",
   "seen": "People lists 'Zoë Ångström-Lefèvre 🌟 prefers e-mail.' as a person's name.",
   "picture": "$SCRATCH/use/brain/shots/53-nothingnew.png",
   "where": "crates/crew-core/src/records.rs:117 takes any People title of up to 60 characters as a name.",
   "repair": "Use the title only when it looks like a name (a few capitalised words, no sentence end) or the item has contact fields. Test: this sentence makes no record with that name."
  },
  {
   "title": "After renaming or changing an item, the source lists still show the old title and old words",
   "severity": "wrong",
   "steps": "Add a memory, Edit its title or fee, save, open Sources > All documents and Overview, then open the source card from the item.",
   "expected": "Lists show the new title (row I02), and the item says it was changed since the source.",
   "seen": "Lists keep 'Globex prefers Fridays' after renaming to 'Paul Bernard call time', and 'fee is EUR 120,000' beside an item saying 135,000, with no note that it was edited.",
   "picture": "$SCRATCH/use/brain/shots/14-alldocs.png",
   "where": "crates/crew-core/src/brain.rs:341 (edit changes the knowledge entry only, never its source).",
   "repair": "For a typed memory with one item, rename the source with it (not its original text), and show 'Edited since' on the source card. Test: edit title, source title follows."
  },
  {
   "title": "Fixing a title on something I already approved silently takes it out of the Brain",
   "severity": "annoying",
   "steps": "Keep an uploaded file or agent suggestion, open it, Edit, change only the title, Save, go back to its area.",
   "expected": "My own edit stays approved, or I am told before saving that agents will stop using it.",
   "seen": "It is 'pending' again, gone from Learnings or Business, and back in To review, with no warning in the edit window.",
   "picture": "$SCRATCH/use/brain/shots/40-learnings.png",
   "where": "crates/crew-core/src/brain.rs:346-348 (back_to_review for every inferred item, whoever edits).",
   "repair": "Keep it approved when the editor is the person who may approve it. Test: owner edits an approved file item and it stays approved."
  },
  {
   "title": "One empty file stops a whole folder import",
   "severity": "annoying",
   "steps": "Folder with an empty .txt and a normal .md > Import a snapshot > tick both > Import selected.",
   "expected": "The good file is imported and the empty one is named as skipped.",
   "seen": "'Choose a nonempty file up to 50 MB.' and nothing after it is imported (tried twice). There is also no 'select all', so every box is ticked by hand.",
   "picture": "$SCRATCH/use/brain/shots/59-folderfail.png",
   "where": "apps/desktop/src/shell/add-knowledge.js, the loop in on('folder-snapshot') from line 249: the first failed upload ends it.",
   "repair": "Catch errors per file, continue, list the failures by name, leave empty files out of the list, and add Select all. Test: [empty, good] imports the good one."
  },
  {
   "title": "'Folders on this computer: 1 folder' opens the add window again, so I cannot reach what I imported",
   "severity": "annoying",
   "steps": "Import a folder, then click 'Folders on this computer' on Overview or Sources.",
   "expected": "The list of saved copies.",
   "seen": "'Add a folder of files' opens. The list with 'Saved copies' exists at #brain/folders but this button does not lead there.",
   "picture": "$SCRATCH/use/brain/shots/50-folderlist.png",
   "where": "apps/desktop/src/shell/folders.js:21-24 navigates only for connected folders, not for snapshot copies.",
   "repair": "Also navigate when any source has a folder and no folderId. Test: with one snapshot source, folder-source goes to brain/folders."
  },
  {
   "title": "Pressing 'Read with Mercury' again raises 'An agent needs help' when there is simply nothing new",
   "severity": "annoying",
   "steps": "Records > Read with Mercury, wait for it to finish, press it again.",
   "expected": "'There is nothing new to read.' and no alarm.",
   "seen": "'Mercury is reading...' together with 'An agent needs help', and a failed run whose error is 'There is nothing new to read.'",
   "picture": "$SCRATCH/use/brain/shots/53-nothingnew.png",
   "where": "crates/crew-core/src/record_reading.rs:23 and 124: a queued run ends as failed; known-records.js shows the reading toast regardless.",
   "repair": "Check before queuing (or finish the run as completed) and show the sentence as a toast. Test: second read creates no failed job."
  },
  {
   "title": "A person's page shows every sentence twice, and the number on their button counts both",
   "severity": "annoying",
   "steps": "Records > a person with a role line and a promise line.",
   "expected": "Each sentence once, with both labels.",
   "seen": "'Claire Martin is the CFO...' as Role and again as Mention; each promise again as Date. The button said 13 for about 8 sentences.",
   "picture": "$SCRATCH/use/brain/shots/29-claire-joined.png",
   "where": "crates/crew-core/src/records.rs, page(): the duplicate check keys on kind and value as well as source and place.",
   "repair": "Group claims by source and start and join their labels; count lines. Test: a role line gives one row."
  },
  {
   "title": "Opening a source from Records does not show which line was meant",
   "severity": "annoying",
   "steps": "Records > a person or company > click the source name under a line.",
   "expected": "The source opens at that line with it marked (B2).",
   "seen": "A Brain item or note opens with nothing marked; in a long document the line must be searched by eye.",
   "picture": "$SCRATCH/use/brain/shots/24-citation.png",
   "where": "apps/desktop/src/shell/known-records.js:42 passes only the source id, although each line carries start and end.",
   "repair": "Pass the line text or span to the knowledge and note openers (knowledge.js already marks from data-span). Test: click from a record finds a mark element."
  },
  {
   "title": "The Forget window tells me to change 'company (company)' and its lines run together",
   "severity": "annoying",
   "steps": "Records > Forget about > a name that is in a waiting Company profile line (Claire Martin or Falcon) > Show the places.",
   "expected": "'Company profile: 2 waiting lines' with a link, and clear rows.",
   "seen": "'Change these yourself: company (company).', titles glued to explanations ('Steering Northwind 2The lines...'), and raw browser boxes around each group.",
   "picture": "$SCRATCH/use/brain/shots/32-places.png",
   "where": "crates/crew-core/src/forgetting.rs:286 and 197 (heading falls back to the entry kind).",
   "repair": "Name the company entry 'Company profile', and style the title and detail on separate lines. Test: the sentence contains no raw kind name."
  },
  {
   "title": "Small wrong words and cut-off titles across the Brain",
   "severity": "cosmetic",
   "steps": "Add a long memory without a title, upload a tiny .md, import one folder, look at Sources and People.",
   "expected": "Titles end with an ellipsis or at a word, correct singulars, sensible sizes and file names.",
   "seen": "Titles stop mid-sentence ('...procurement director at'), '1 things saved across every area', 'Search 1 people', '1 were dropped', a 316-byte file shows '0.00 MB', and Brain files are named '*.md.md' and '*.csv.md'.",
   "picture": "$SCRATCH/use/brain/shots/13-sources.png",
   "where": "crates/crew-core/src/brain.rs:59-61 (heading clips at 90 characters); crates/crew-core/src/record_reading.rs:248-249; the Sources and People labels in apps/desktop/src/shell.",
   "repair": "Clip at a word with an ellipsis, add singular forms, show KB under 0.1 MB, and drop the old extension in Brain file names."
  }
 ],
 "ideas": [
  "Make one change of an item follow everywhere: title in every list, 'edited since' on its source, and the clicked record line marked, so a manager can trust a number in one click.",
  "Let the person correct Records by hand: add a person or company, set a role, and mark one decision as replaced by another; rules alone miss common titles and cannot see 'this replaces Frankfurt'.",
  "Give adding one forgiving path: several files or a folder at once with a summary of what arrived and what did not, then 'Keep all' in To review."
 ],
 "notTried": [
  "I08 and every connected app, including disconnecting an app and removing its copies: needs real sign-ins and internet.",
  "Importers ('Import from ChatGPT or Claude', 'Bring your old brain along') and whole-site websites with a schedule.",
  "What happens after allowing a web page, because Allow once does not work.",
  "Sharing to a team, room or second person (single local user); two real browser windows (the conflict was tried with an outside file edit instead).",
  "Meetings as a source of records and claims; locked notes in Records and Brain files.",
  "Real PDF, DOCX, XLSX and PPTX files (only md, txt, csv, a broken pdf and a png).",
  "Conclusions found by a model with 'Read with Mercury': the pretend model cannot produce them.",
  "Item panel and add windows at 390x844, and the originals in Sources/ when the Brain as files is on."
 ]
}
```

## cause

```json
{
 "checked": [
  {
   "title": "'Allow once' does nothing, so a web page can never be added while 'on this computer only' is on",
   "verdict": "real",
   "severity": "blocks",
   "seen": "Fresh workspace (the setting was already on): Add webpage opens the question box. 'Allow once', 'Cancel' and Enter leave it open and no request follows. Escape closes it and the question text becomes the form's error. The box has no padding. Closing it from script with close('yes') sends the request again and shows 'The site could not be reached.', so only the closing is broken.",
   "cause": "apps/desktop/src/shell/ui.js:201 `document.addEventListener('submit',event=>event.preventDefault())` cancels every submit, including the form method=dialog that apps/desktop/src/mercury/ask.ts:12-13 builds, so the dialog never closes. The same askOnce serves shell/api.js:32, mercury/api/client.ts:702 and mercury/audio.ts:109. Padding is 0 because shell/style.css:124 sets dialog{padding:0} and ask.ts sets none. test/ask-once.test.ts fakes the button click as a direct close(), so it never goes through a submit.",
   "repair": "ui.js:201: `document.addEventListener('submit',event=>{if(event.target.method!=='dialog')event.preventDefault()})`. ask.ts: add `box.style.padding = \"20px\"; words.style.margin = \"0 0 16px\";`.",
   "test": "apps/desktop/src/test/ask-once.test.ts: import ../shell/ui.js, dispatch a cancelable bubbling 'submit' on a form with method='dialog' and expect defaultPrevented false; on an ordinary form expect true. Fails today on the first."
  },
  {
   "title": "Forget leaves lines that use the other spelling of a person I joined, and the person comes back",
   "verdict": "real",
   "severity": "wrong",
   "seen": "Note with 'Sophie Laurent is the director of Umbrella Ltd.' and 'Mrs. Laurent wants the invoice split in two.', Join, Forget about Sophie Laurent, all places ticked. The second line stays in the .md file, Records shows a person 'Laurent' again, and record_joins still holds 'laurent|sophie laurent' in plain text although the window says only a salted mark stays.",
   "cause": "crates/crew-core/src/forgetting.rs:369 term() and workspace-core/src/forget.rs:27-45 build one phrase from the typed words only. forgetting.rs never reads or deletes record_joins (table at records.rs:44).",
   "repair": "Somewhat more than 'add the keys'. Let Term hold several phrases (Vec<Vec<String>>; found_in matches any, strip() already takes several lengths, mark() returns one Mark per phrase and each is stored). In forgetting.rs find and remove, add every key joined to the typed name from record_joins (same=1) and say so in the window ('Also looks for: Laurent, which you joined'). This matters because a bare surname can hit other people; 'Take apart' on the person's page is the way to leave it out. In remove(), DELETE every record_joins row (same or not) whose from_key or to_key holds the term.",
   "test": "crates/crew-core/tests/staying.rs (has the notes harness): note with both spellings, records.join, forget.find and forget.remove with all keys; assert the note no longer holds 'Laurent', records.list has no such person and count(*) FROM record_joins is 0."
  },
  {
   "title": "Looking at an earlier day can leave a person's page empty with no way back",
   "verdict": "real",
   "severity": "wrong",
   "seen": "Claire Martin, 'As known on' 2026-12-01: records.page answers 404, the page is only 'Records / Nothing is known under this name any more.' Going back and opening her again gives the same, also much later after other work; only a reload cured it.",
   "cause": "crates/crew-core/src/records.rs:942-960 page() resolves the id against the claims of the chosen day, so under() (936) returns 404 when nothing existed yet. apps/desktop/src/shell/known-records.js:19 keeps the day in a module variable for that record, and records() draws the date field only on success.",
   "repair": "records.rs page(): resolve key, name and kind from visible(ctx) (today), then take lines from visible_at(until), returning claims [] when that day has none (this also replaces the unreachable!). known-records.js: in record() show 'Nothing was known on this day.' for an empty list, and in afterDraw reset day={sub:'',on:''} when not on that record (day.sub!==s.sub or !wanted()).",
   "test": "crates/crew-core/tests/staying.rs: page(&c,\"Falcon\",\"2020-01-01\") returns the name, on and claims [] (today act() returns an error and the helper panics)."
  },
  {
   "title": "My own promises written in an uploaded document are not counted as promises",
   "verdict": "partly",
   "severity": "wrong",
   "seen": "Kept upload 'I will send Claire Martin the statement of work by 12 January 2027.' is under Records > Promises with no speaker, but not in 'Are we ready?' or Today. Worse than reported: a kept upload 'I will send the pricing sheet by 30 December 2026.' (6 days away) is nowhere on Today, not even under 'Dates nobody is on', while the plain date line in the same file (29 December) is there. Typed memories already count as 'You', so only files, pages and imports are affected.",
   "cause": "Not counting it as mine is on purpose: extract_claims.rs:353 blanks 'I/we' in text the reader did not write, and tests/records.rs a_promise_somebody_else_wrote_is_not_put_in_your_mouth asserts it (a file may be somebody else's). The fault is that recap.rs:153 drops speakerless promises while recap.rs:189-193 still treats them as 'handled', so their deadline disappears too.",
   "repair": "Do not claim the promise as the reader's. In recap.rs unattended(), count a promise as handled only when promises() would list it: `.filter(|c| c.kind == \"task\" || c.kind == \"promise\" && !c.speaker.is_empty())`. The line then shows under 'Dates nobody is on' with 'Add a task' once it is within 14 days. Listing it as 'who?' would be a new choice for the owner, not part of this repair.",
   "test": "crates/crew-core/tests/today.rs: add an imported or file record 'I will send the sheet by {day(3)}.', approve it, read today; expect the line in page[\"unattended\"]. Fails today."
  },
  {
   "title": "Ordinary job titles are not recognised, so the main contact never appears in Records",
   "verdict": "real",
   "severity": "wrong",
   "seen": "'Marie Dupont, procurement director at Acme Retail, ...' gives only a date line: no person, no company Acme Retail. A note with 'Paul Bernard is the procurement manager at Globex Ltd.' and 'Anna Weber, managing partner at Initech, ...' gives neither person and no Initech. 'Omar Haddad is the finance director at Hooli Ltd.' works.",
   "cause": "crates/crew-core/src/extract_claims.rs:53 ROLE accepts only finance|sales|marketing|technical|general before director or manager, and has no officer, partner, consultant, lead or VP. A company without a legal suffix is found only through a ROLE match.",
   "repair": "In ROLE, allow one or two words before director|manager|officer, and add 'managing partner', 'senior partner', 'consultant', 'vice president', 'VP', 'project lead'. Do not add bare 'partner' ('Globex Ltd is our partner' would become a person). Skip a match whose modifiers contain not/no/former/pas/ancien.",
   "test": "extract_claims.rs tests: names() on the procurement director and procurement manager sentences gives the person and the company; 'Paul Bernard is not the manager' and 'Globex Ltd is our partner' give no person."
  },
  {
   "title": "A note saved under People becomes a person whose name is the whole sentence",
   "verdict": "real",
   "severity": "wrong",
   "seen": "Memory in area People, no title: 'Zoë Ångström-Lefèvre 🌟 prefers e-mail.' Records > People lists that whole sentence as a name.",
   "cause": "crates/crew-core/src/records.rs:117 takes any People title of up to 60 characters as a name; with no title, brain.rs:59 heading() makes the title from the first line of the text.",
   "repair": "records.rs:117: also require the title to look like a name (1 to 5 words, each starting with a capital or being de/van/von/du/le/la, no digits, no . ! ?), or that the item carries contact fields.",
   "test": "crates/crew-core/tests/records.rs: add area People with that sentence, expect no person with it as name; a People item titled 'Claire Dubois' still makes the record."
  },
  {
   "title": "After renaming or changing an item, the source lists still show the old title and old words",
   "verdict": "partly",
   "severity": "annoying",
   "seen": "Memory renamed and fee changed 120,000 to 135,000. Business list shows the new title (row I02 holds there). Overview's Sources column, Sources > All documents and the source card keep 'Initech fee is EUR 120,000 for the first phase.', with no 'edited' mark.",
   "cause": "crates/crew-core/src/brain.rs edit() (from line 339) changes only the knowledge entry. Keeping the original text in the source is intended; the stale part is the source title, which for a typed memory is only the first line of that text.",
   "repair": "In edit(), when the source is type Memory, has exactly this one item and its title is still the automatic heading, set the source title to the item's new title and leave 'original' as it is. The 'Edited since' mark on the source card is a wish, not needed for the repair.",
   "test": "crates/crew-core/tests/knowledge.rs: add a memory, brain.edit with a new title; the source's title follows and its original is unchanged."
  },
  {
   "title": "Fixing a title on something I already approved silently takes it out of the Brain",
   "verdict": "not a fault",
   "severity": "cosmetic",
   "seen": "It does go back to To review, but not silently: the edit window says 'After an edit, this item returns to To review.' just above Save changes, and afterwards the card shows 'pending' with 'Keep it' on it.",
   "cause": "Intended: crates/crew-core/src/brain.rs:346-348 sends inferred items back to review, and apps/desktop/src/shell/knowledge.js (knowledge-edit, about line 172) warns about it for exactly those items.",
   "repair": "None. Exempting a title-only change would be a product choice for the owner.",
   "test": "None needed."
  },
  {
   "title": "One empty file stops a whole folder import",
   "verdict": "real",
   "severity": "annoying",
   "seen": "Folder with aaa-empty.txt and minutes.md, both ticked: 'Choose a nonempty file up to 50 MB.', minutes.md not imported, twice. The message does not name the file (only the progress line does). No 'select all'. Unticking the empty file lets the other one in.",
   "cause": "apps/desktop/src/shell/add-knowledge.js, folder-snapshot submit (loop from about line 260): try/finally with no catch per file, so the first failed upload ends the loop. eligible() (line 241) lets empty files into the list.",
   "repair": "Leave size 0 files out of the list and count them as skipped; catch per file, continue, and report 'name: reason' for the failures at the end; add a 'Select all' checkbox.",
   "test": "New test in apps/desktop/src/test: choose [empty, bad-answer, good], submit; the good one is uploaded and the failed name is shown."
  },
  {
   "title": "'Folders on this computer: 1 folder' opens the add window again, so I cannot reach what I imported",
   "verdict": "not a fault",
   "severity": "cosmetic",
   "seen": "The button does open 'Add a folder of files', but that window has 'Previously imported' with 'client / minutes.md' as a button that opens the source. The imported files can be reached from there.",
   "cause": "apps/desktop/src/shell/folders.js:21-24 opens the #brain/folders page only for connectable or connected folders; for snapshot copies it opens the add window, which lists them itself (add-knowledge.js folder-snapshot, 'Previously imported'). The reader expected the other page.",
   "repair": "None required. Optional polish: in folders.js also navigate when there are snapshot copies.",
   "test": "None needed."
  },
  {
   "title": "Pressing 'Read with Mercury' again raises 'An agent needs help' when there is simply nothing new",
   "verdict": "real",
   "severity": "annoying",
   "seen": "Second press with the pretend model: toast 'An agent needs help' and a job with status failed and error 'There is nothing new to read.'",
   "cause": "crates/crew-core/src/record_reading.rs:124 `valid(!new.is_empty() && ..., NOTHING)?` fails the queued run; shell/notifications.js:164 titles every failed run 'An agent needs help'; known-records.js:121-123 shows 'Mercury is reading' without looking at the outcome.",
   "repair": "record_reading.rs prepare(): if new is empty, finish(ctx, job, \"completed\", NOTHING)? and return Ok(Next::Rest); keep the failure for the LOCAL model case. Showing that sentence in place of the 'reading' toast is optional client polish.",
   "test": "crates/crew-core/tests/records.rs a_long_source_is_read_to_its_end...: on the third press also assert status == \"completed\" (today 'failed')."
  },
  {
   "title": "A person's page shows every sentence twice, and the number on their button counts both",
   "verdict": "real",
   "severity": "annoying",
   "seen": "Claire Martin's page: 5 rows for 3 sentences (the CFO line as Role and as Mention, the budget line as Promise and as Date); the button says 5.",
   "cause": "Two causes. extract_claims.rs:376-381: a role is added directly, not to `said`, so a 'mention' is added as well. records.rs:967 de-duplicates on (source,start,kind,value,says), so one line with two kinds is two rows, and records.rs:908 counts raw claims.",
   "repair": "extract_claims.rs:380: add 'mention' only if no role was added for that line. records.rs page(): group by (source,start,says) and join the labels into one row (the view needs a list of types, known-records.js:48 shows them). records.rs:908: count distinct (source,start).",
   "test": "crates/crew-core/tests/records.rs: note with a role line and a dated promise line; the page has 2 rows and the list's claims is 2."
  },
  {
   "title": "Opening a source from Records does not show which line was meant",
   "verdict": "real",
   "severity": "annoying",
   "seen": "From a record line, the note opens with cursor 0-0 and nothing selected; a Brain item opens with no <mark> element.",
   "cause": "apps/desktop/src/shell/known-records.js:42-52 passes only the source id. The mechanism exists (mark.ts markNext/takeMark, read by knowledge.js:119, NotesStudio.tsx and MeetingsView.tsx) but Records never calls markNext. Plan ticket B2 promises that a citation marks the passage.",
   "repair": "In known-records.js put data-source and data-passage=item.text on the source button, and add a capture-phase click listener on document that calls markNext(source, passage) before the data-cmd handler runs.",
   "test": "apps/desktop/src/test/records.test.ts: click the source of a knowledge line and expect a <mark> with that text in the dialog."
  },
  {
   "title": "The Forget window tells me to change 'company (company)' and its lines run together",
   "verdict": "real",
   "severity": "annoying",
   "seen": "'Change these yourself: company (company).'; titles glued to their explanations ('Northwind kickoffThe lines...'); browser-default boxed fieldsets; a long title runs past the box edge.",
   "cause": "crates/crew-core/src/forgetting.rs:197-200 heading() falls back to the raw kind and 187-195 entry_kind_of() has no name for 'company' (pushed at 286). apps/desktop/src/shell/forget.js show() draws unstyled fieldset/strong/small; .clip (style.css:96) cannot clip an inline <strong>.",
   "repair": "forgetting.rs: for kind 'company' push just 'Company profile'. CSS for this dialog: fieldset{border:0;padding:0;min-width:0} and .fill>strong,.fill>small{display:block}. The '2 waiting lines' link the tester expected is a wish, not part of the repair.",
   "test": "crates/crew-core/tests/staying.rs: with a waiting company line naming the person, forget.find's 'cannot' says 'Company profile' and not 'company (company)'. The layout is checked by eye."
  },
  {
   "title": "Small wrong words and cut-off titles across the Brain",
   "verdict": "real",
   "severity": "cosmetic",
   "seen": "Seen: titles cut mid-word ('...to renew fo', 'Falcon stat'), 'Search 1 people', '1 were dropped', '0.00 MB', Brain file 'renewal.md.md'. '1 things saved' not reproduced on screen (more than one item), but the code has no singular.",
   "cause": "brain.rs:59 heading() clips at 90 characters; sources.js:50; brain.js:132; record_reading.rs:249; add-knowledge.js:102 (MB with two decimals); workspace-core/src/brain_folder.rs:126 makes the stem from a title that still ends in .md or .csv.",
   "repair": "heading(): clip at a word and add an ellipsis; singular forms in the three strings; KB below 0.1 MB. For file names, strip a known extension in one helper used by BOTH brain_folder.rs:126 and crew-core/src/brain_files.rs named_after() (line 228); changing only the first would make Mercury think the person renamed the file.",
   "test": "crates/crew-core/tests/brain_files.rs: an approved item titled 'renewal.md' is written as renewal.md and a second sync changes neither title nor name; a unit test for heading() on a long line."
  }
 ],
 "alsoSeen": [
  {
   "title": "Records keeps showing the old list after I save a note, until the whole app is reloaded",
   "severity": "wrong",
   "steps": "Open Brain > Records, then Mercury mind > Notes, save a new note 'Kofi Mensah is the sales director of Vandelay Ltd.', go back to Brain > Records, to Overview and to Records again.",
   "expected": "Kofi Mensah is listed.",
   "seen": "Not listed after more than 20 seconds and two visits; there after a reload. Seen with two different notes.",
   "picture": "$SCRATCH/use/brain-d/shots/24-stale.png",
   "where": "apps/desktop/src/shell/known-records.js:23 and 38: what was read is reused while ws.revision is unchanged, and saving a note does not change it.",
   "repair": "In the afterDraw hook, set asked='' when the Records page is not shown, so every return reads again (the same place can reset the chosen day). Test in test/records.test.ts: leave the page and come back with the same revision; records.list is called again."
  }
 ]
}
```
