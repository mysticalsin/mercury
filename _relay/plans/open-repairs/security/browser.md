# browser

## 1. The CSV export leaves a formula live when it follows a semicolon, which spreadsheets in French, Portuguese or German settings treat as a column break.

Verdict: confirmed, severity low

Who: 3 (a member against colleagues who download a shared table), 6 (outside words copied into a table)

Proof: As ana: artifact.create a table page with text 'name,value\nx;=1+1,a;@SUM(1)\n...', then GET /api/w/{wid}/files/{id} -> 200 text/csv, body contains 'x;=1+1,a;@SUM(1)' with no apostrophe and no quotes. A cell that starts with = was guarded as expected. That a spreadsheet then runs it was not tried (no spreadsheet used).

Where: crates/crew-core/src/tables.rs:30-35 (guarded); same gap in the browser export: apps/desktop/src/shell/sheet.js:31 and :321, used at apps/desktop/src/shell/preview.js:139

Harm: With ';' as list separator, the text after the semicolon becomes its own cell and runs as a formula when a colleague opens the file, against the code's promise that no formula leaves. A formula without commas or quotes, such as one that calls a web function with a cell reference, can pass this way; the spreadsheet may warn first.

Repair (first agent): Also wrap a cell in quotes when it contains ';' or a tab, in tables.rs guarded and in sheet.js writeCsv/exportRows. Test: exporting the cells 'x;=1+1' and 'a\t=1' yields quoted fields, in both exporters.

Second agent: Own box. As Ana: POST /api/w/{Studio}/action/artifact.create {type:Pages, table:{widths:[],heading:false}, scope:workspace, text:'name,value\nx;=1+1,a;@SUM(1)\n=2+2,y;=A1\nz;=WEBSERVICE(A1),a\t=1\n'} -> 200. GET /api/w/{Studio}/files/{id} as Ana and as Ben -> 200 text/csv, 'name,value\nx;=1+1,a;@SUM(1)\n'=2+2,y;=A1\nz;=WEBSERVICE(A1),a\t=1\n'. Only the cell that starts with '=' is guarded. The frozen sheet.js run in node (writeCsv(exportRows(parseCsv(text)))) also leaves x;=1+1, a;@SUM(1) and y;=A1 bare. Python's csv reader with delimiter ';' splits the first data line into ['x','=1+1,a','@SUM(1)']. No spreadsheet was run, so execution rests on how spreadsheets read ';' files. The zip export goes through the same library::export (exports.rs:274). The plan files say nothing about CSV; the promise broken is in code comments (tables.rs:37, library.rs:481-482, sheet.js:322).

Repair (second agent): The proposed repair (quote cells holding ';' or a tab) does NOT close the cause. A reader splitting at ';' honors a quote only at the start of a field, so it protects the first column only. With ';', the line name,"x;=1+1;" reads as ['name,"x', '=1+1', ...], and a line break inside a quoted cell of a later column also starts a row with a live formula. In a random test of the server rule (200,000 small tables, read with ';', tab and ','), fields starting with = or @ appeared in 39,641 outputs today, 35,353 with the quoting repair, and 0 with this one: in both guarded functions, after every ';', tab, CR or LF inside a cell, if the rest (skipping spaces and double quotes) starts with = + - @, insert an apostrophe right after that separator; then quote as today. In JS: value.replace(/([;\t\r\n])(?=[ "]*[=+\-@])/g, "$1'"). Cost: a visible apostrophe in text such as 'a; -5' or dash bullets on the lines of one cell. One edge not tried: a negative number cell followed by a cell starting with * or / reads as one field. Test, in both exporters: put 'x;=1+1;', 'x\n=1+1' and 'a\t=1' in the SECOND column, split the output at ';' and tab, and expect no field to start with = + - @. A test that only checks for quotes, or uses the first column, would pass the broken repair. crates/crew-core/src/tables.rs:30-35 (guarded); apps/desktop/src/shell/sheet.js:321 (guarded) and :31 (writeCsv quote), used at apps/desktop/src/shell/preview.js:139

## 2. A note line with thousands of '>' characters crashes the note preview and blanks the Notes view.

Verdict: confirmed, severity low

Who: 6 (a file or page from outside that ends up as a note)

Proof: As ben: POST /api/notes {"title":"deeper quote","body":"<20000 times '>'> x"} -> 201. In headless Chrome open Mind, Notes, that note, Preview: console 'RangeError: Maximum call stack size exceeded', and the Notes view content disappears. Other views work after navigating away. Whether web capture or import keeps such a line unchanged was not tried; the note was made through the API.

Where: apps/desktop/src/mercury/components/NoteText.tsx:181-204 (quote calls blocks calls quote with no depth limit)

Harm: The person cannot read that note in preview, and each try blanks the Notes view. Only their own window is affected; no data is lost.

Repair (first agent): Stop nesting after a small depth (for example 20) and show the rest as plain text. Test: render NoteText with '>'.repeat(100000) and expect no throw.

Second agent: Own box and own headless Chrome. As Ben: POST /api/notes with body '>'*20000+' x' -> 201, body kept (20003 chars); GET as Ana and as Cem -> 404, so it is Ben's alone. Mind, Notes, open it, press Preview: 'RangeError: Maximum call stack size exceeded', note list and editor both gone (main text 19 characters). The threshold is lower than the title says: 800 levels draw, 1500 and 3000 crash. The stack shows the app's own blocks/quote recursion. Going to Brain and back to Mind restores the list, in Edit mode (the view mode is not kept), so the note can still be read and edited there and nothing is lost. A grep found no error boundary in apps/desktop/src. By reading only: agent add_note (agent_tools.rs:555-567) and the saved-link page reader (capture.rs read_page) write outside text into a note as it is; whether the page text extractor keeps a long '>' run was not tried. The page renderer (shell/markdown.js) does not nest quotes, so shared and public pages are not affected.

Repair (second agent): As proposed: carry a depth in Env and, past about 20 levels, show the remaining words as plain text instead of calling blocks(). Test: render NoteText with '>'.repeat(100000)+' x' and with a deep callout ('>'.repeat(5000)+' [!note] t') and expect no throw. list() (line 121) also calls itself; 800 nested list levels drew, while 1000 and 1500 did not finish within my time limit (cause not determined, not shown as a crash), so capping its depth in the same change is cheap. apps/desktop/src/mercury/components/NoteText.tsx:181-202 (quote) and :204 (blocks), which call each other with no depth limit; only NotesStudio.tsx renders it

## 3. Mercury sends no Cross-Origin-Opener-Policy, so a website that opens it keeps a handle on that tab.

Verdict: not judged yet, severity note

Who: 5 (a website open in the same browser)

Proof: Header dump from the box for /, /sign-in, /join and /api/session: no cross-origin-opener-policy. By reading, the Connections page also acts on a 'mercury:oauth:complete' message without checking its origin (it only reloads lists). Replacing the tab from another site was not tried.

Where: crates/local-brain-server/src/crew/guard.rs:19 (HEADERS); apps/desktop/src/mercury/views/ConnectionsView.tsx:164

Harm: A page that opened Mercury can later point that same tab at a look-alike sign-in page. It cannot read anything from Mercury.

Repair (first agent): Add 'cross-origin-opener-policy: same-origin' to HEADERS (connection windows are already opened with noopener) and assert it in the header test; check event.origin in the message listener.

Second agent: 

Repair (second agent):
