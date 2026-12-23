# Lane pages

Branch `tony/x-pages`, worktree `target/swarm/start`.

LANE: pages and files. Goal: writing a page feels as good as a real editor, a table can calculate, and nothing an agent makes gets lost.
Files: crates/crew-core/src/{library.rs,documents.rs,page_edits.rs} and new modules, apps/desktop/src/shell/{artifacts,pages,document-view,preview,records}.js with new files page-editor.js and sheet.js and their style, docs/user.md.
DECISIONS
- "New page" asks for the kind: Document, Table, or one of the person's own templates. Any page can be saved as a template.
- Document editor: Markdown stays the stored form, so versions, agents, search and export keep working. The page is shown formatted, block by block. A click on a block turns it into an editing field with that block's own text; leaving it shows it formatted again. Enter makes the next block, Backspace at the start joins, arrow keys walk through blocks, "/" opens a menu (headings, lists, tasks, quote, code, table, divider, picture from Files, link to a page), the usual Markdown marks and Command-B, -I and -K work, blocks can be moved by drag and by keyboard. Only edited blocks are written anew: opening and saving without a change leaves the file the same byte for byte (test it with ugly input). What the editor does not know stays as it is. Paste from a browser or Word keeps headings, lists, links and tables and drops the rest. Undo and redo work across blocks. The plain-text view stays available.
- Two people or an agent changing the same page keep the present version check: nothing is overwritten silently.
- Table page: rows and columns with keyboard movement, add, delete and move rows and columns, widths, a heading row, copy and paste from Excel or Numbers. A cell that starts with "=" calculates: + - * / ( ), comparisons, SUM, AVERAGE, MIN, MAX, COUNT, ROUND and IF, with cells and ranges; clear messages for a wrong reference, division by zero and a circle. Written as a small parser of our own, never eval. At most 20,000 cells, and typing stays quick at that size. "Make an editable table" opens a CSV or Excel file as a new page. Export gives values, not formulas, and a text cell from outside that starts with = + - or @ is exported so that a spreadsheet does not run it.
- "Make an editable page" turns a text, Markdown, Word or HTML file into a document (text only, scripts dropped).
- Any file type up to 100 MB can be kept and downloaded. Unknown types are never opened, run or read by an agent, and the page says so.
- Folders for pages: create, rename, move by drag or menu, delete (what is inside moves up). Folders are personal order and change nobody's access.
- When an agent with folder access has made or changed files during its work, the end of the reply lists them with "Keep in Files"; an agent can also do it by a tool (copy only, same limits and permission as reading that folder). Agent commands stay switched off, so skip what only they would produce.

## Behaviours

### brain-137 (partly, size M)
Behaviour: Creating a page starts by choosing its type or a personal template.
Mercury today: New page is a single blank editor; no kind picker or templates.

### brain-138 (partly, size L)
Behaviour: Documents are edited in a block editor with a slash menu.
Mercury today: Pages are edited as raw marked-up text in a plain box.

### brain-140 (partly, size L)
Behaviour: Spreadsheet pages hold tables and simple calculations, and an uploaded CSV or Excel file becomes one.
Mercury today: CSV and Excel preview read-only; no editable spreadsheet or formulas.

### brain-143 (partly, size S)
Behaviour: Upload any other file type, up to 100 MB.
Mercury today: Unknown types are refused and the cap is 50 MB.

### brain-144 (partly, size M)
Behaviour: A file, or text copied from another AI tool, can be brought in as a page that can then be edited.
Mercury today: Text can be pasted into a new blank page, but an uploaded file cannot be turned into an editable page and there is no import action.

### brain-145 (missing, size M)
Behaviour: Pages can be organised into folders and dragged between them.
Mercury today: No page folders.

### changelog-176 (missing, size M)
Behaviour: Documents, pictures, media and archives an agent's work made are copied to Files when it ends; build output and source code stay put.
Mercury today: Command output files stay in the folder and never reach Artifacts.

### changelog-177 (missing, size M)
Behaviour: An agent can save a finished result from its folder to Files at once.
Mercury today: No tool to publish a file from the agent folder.

### mac-60 (missing, size M)
Behaviour: Files an agent makes with commands reach the person's Files (documents, images, media, archives at task end; build folders and code stay).
Mercury today: Command output stays in the hidden agent folder; nothing is copied into Artifacts.
