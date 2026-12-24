# artifacts

## use

```json
{
 "tried": [
  {
   "row": "O04",
   "what": "Asked the agent for a Word file, spreadsheet, slides, PDF, page, draft, slide page and comparison screen (make_file, save_page, save_draft, show_screen)",
   "result": "works",
   "seen": "All appeared under the reply and in Artifacts, opened in the preview, and were still there after a program restart. Pictures were not asked for."
  },
  {
   "row": "B7/O04",
   "what": "Downloaded the agent's Word file and checked it with unzip, textutil and a QuickLook thumbnail",
   "result": "works",
   "seen": "Valid XML; accents, Vietnamese, emoji, table, numbered and nested lists correct. Cosmetic: the title appears twice when the content has its own H1, right-aligned columns come out left, links are plain text."
  },
  {
   "row": "B7/O04",
   "what": "Checked the agent's PowerPoint (4 slides, notes, table, very long title, 14 bullets)",
   "result": "works",
   "seen": "Valid XML; long list split onto a 4th slide; speaker note kept; thumbnails of slides 1-3 fit on the slide."
  },
  {
   "row": "B7/O04",
   "what": "Checked the agent's Excel file (2 sheets, formulas, dates, codes with leading zeros)",
   "result": "partly",
   "seen": "Structure, dates and 00123 are right and formulas are stored, but no computed values, so QuickLook shows Total and TTC empty."
  },
  {
   "row": "B7/O04",
   "what": "Checked the agent's PDF",
   "result": "fails",
   "seen": "3 pages of plain Helvetica; Vietnamese names, minus sign, narrow spaces, arrows and emoji become '?'."
  },
  {
   "row": "O05/B7",
   "what": "Exported a page as Markdown, Plain text, PDF and Word, and a slide page as Word",
   "result": "fails",
   "seen": "All four files open. Word and PDF hold raw '##', '**', '|---|', '- [ ]'. Plain text is identical to Markdown."
  },
  {
   "row": "B5",
   "what": "Edited a page by hand, saved, undid, redid, plain-text mode, reload with unsaved text",
   "result": "works",
   "seen": "Versions counted up; after reload the typed block was still there, marked 'Not saved', with Save enabled."
  },
  {
   "row": "B5",
   "what": "Two windows on one page, one saving while the other had an unsaved block",
   "result": "works",
   "seen": "'This page changed after you started... nothing was overwritten' with 'Save mine as a copy', which made '(my copy)' holding the text."
  },
  {
   "row": "B5",
   "what": "Earlier versions: open, restore, compare",
   "result": "partly",
   "seen": "Restore works (new version). No compare. Time and author in the list are wrong."
  },
  {
   "row": "-",
   "what": "Comments on a page or file",
   "result": "not possible here",
   "seen": "No comment feature in the artifact pages or their code; the speech bubble only opens the chat that made the file."
  },
  {
   "row": "-",
   "what": "Find files by name and content",
   "result": "partly",
   "seen": "'lancement' and 'Éoliennes' find files (also inside Office files); 'eoliennes' and 'energie' give 'No matching files'."
  },
  {
   "row": "-",
   "what": "Rename (empty name, very long name with emoji, name without ending), make a copy",
   "result": "partly",
   "seen": "Empty name is not saved; long name accepted; copy works; a name without ending is downloaded without one."
  },
  {
   "row": "-",
   "what": "Folder with accents and emoji, move a page into it, check after restart",
   "result": "partly",
   "seen": "Page stays in the folder after restart. Word, Excel, PowerPoint and PDF files have no 'Move to folder'."
  },
  {
   "row": "A5",
   "what": "Delete a file and get it back; archive",
   "result": "fails",
   "seen": "Clear confirmation, then 'Deleted' with no undo, trash or archive."
  },
  {
   "row": "-",
   "what": "Drafts folder: open the saved draft after restart",
   "result": "works",
   "seen": "Artifacts > ... > Drafts lists 'Relance Nordlys' with Edit, Save as page, Download."
  },
  {
   "row": "-",
   "what": "Upload good, broken, odd-named, non-UTF-8, empty, 20,000-line and 106 MB files; preview them; download a picture",
   "result": "partly",
   "seen": "Broken files say 'No readable text' or 'Can't format'; big CSV says preview shortened; the odd name '<img onerror>' showed as text; picture download identical. One Latin-1 or empty file stops the batch. 106 MB is refused with 'Request is missing a valid size or is too large.'"
  },
  {
   "row": "-",
   "what": "Make an editable table from the agent's spreadsheet and export CSV",
   "result": "fails",
   "seen": "Says only the first sheet came over; totals show as formula text and CSV 'values only' holds '=SUM(D2:D4) with an apostrophe."
  },
  {
   "row": "B4",
   "what": "/collections and /collections over 30 days with 9 invented invoices",
   "result": "works",
   "seen": "Totals equal my own: over 30 days EUR 12750.60, BRL 8300.00, USD 1500.75; exclusions right; reminder is an unsent draft."
  },
  {
   "row": "B4",
   "what": "/month-close 2026-11",
   "result": "works",
   "seen": "EUR net 3800.25, cash 2300.25, 2 customers, USD 5000; equals my own calculation."
  },
  {
   "row": "B4",
   "what": "/weekly-numbers",
   "result": "works",
   "seen": "Week 14-20 Dec: net 1050.75, change +150.75, account changes -300.00, +250.50, +200.25; all equal."
  },
  {
   "row": "B4",
   "what": "/revenue and /revenue-report with payment and MRR files",
   "result": "partly",
   "seen": "With 'Local tools' the figures are exact (net 1900.50, MRR 1650, ARR 19800, -8.33%). /revenue is unknown; with a model connected nothing is calculated by Mercury."
  },
  {
   "row": "L2",
   "what": "Comparison screen with table, number and bar chart, then Keep on the Canvas",
   "result": "works",
   "seen": "Every figure marked 'no source'; a wrong form is refused; the kept screen is on the Canvas. Chart bars have no labels."
  },
  {
   "row": "S12",
   "what": "Share a page by link in a one-computer copy",
   "result": "not possible here",
   "seen": "No Public link button and no note about links; the menu offers only 'Just me' and 'Everyone in the workspace' (with a confirmation)."
  },
  {
   "row": "-",
   "what": "Slide page: next, Play, Escape",
   "result": "works",
   "seen": "Slides advance inside the preview window; there is no full-screen presentation."
  },
  {
   "row": "-",
   "what": "Layout at 1360x900, 900x700 and 390x844",
   "result": "partly",
   "seen": "1360 and 900 are tidy; at 390 the editor header is squeezed and table words break."
  },
  {
   "row": "-",
   "what": "How I ran it",
   "result": "works",
   "seen": "Start, restart, stop and QuickLook thumbnails had to run outside the command sandbox (nohup and qlmanage fail inside it). My program and both browser windows are stopped; I deleted my own 106 MB test file."
  }
 ],
 "findings": [
  {
   "title": "A PDF silently changes my figures: minus signs, French thousands spaces and many names turn into question marks.",
   "severity": "wrong",
   "steps": "Ask the agent: call make_file {\"kind\":\"pdf\",\"title\":\"Budget FR\",\"content\":\"Total : 1\\u202f250\\u202f000 €\\n\\nÉcart : \\u221212 500 €\\n\\nAlpha \\u2192 Bêta\"}. Download the PDF and open it.",
   "expected": "'1 250 000 €', '−12 500 €', 'Alpha → Bêta' and Vietnamese names as written.",
   "seen": "'1?250?000 €', '?12 500 €' (the minus is gone), 'Alpha ? Bêta'; in another file 'Nguy?n Th? Ánh' and emoji '?'. The agent's reply only says the file was made.",
   "picture": "$SCRATCH/use/artifacts/work/Compte rendu Nordlys.pdf.png",
   "where": "crates/crew-core/src/documents.rs:141-155 (built-in Helvetica with WinAnsi, anything else becomes '?')",
   "repair": "First map U+2212 to '-', U+202F/U+2009 to a space, arrows and >= <= to ASCII; then embed a Unicode font, and until then tell the agent in the tool result which characters were lost. Test: a PDF of U+202F, U+2212 and 'Nguyễn' contains no '?'."
  },
  {
   "title": "Exporting a page to Word or PDF gives the raw Markdown, not a document.",
   "severity": "wrong",
   "steps": "Ask the agent to save_page a page with headings, bold, a table and a checklist. Open it in Artifacts, Export > Word, then Export > PDF.",
   "expected": "A title, headings, bold text, a real table and tick boxes, as the page looks on screen.",
   "seen": "Both files show '# Plan de lancement Atlas', '**Hélène**', '|---|---|', '- [ ] Envoyer le devis', and the title twice. A #!slides page exports with '#!slides' and '---'. Nobody could send this to a customer.",
   "picture": "$SCRATCH/use/artifacts/work/Plan de lancement Atlas.docx.png",
   "where": "crates/crew-core/src/library.rs:497-502 calls documents::word(name,text) and documents::pdf(name,text) on the raw text; make_file already uses word::rich(markdown::blocks) (documents/make.rs:146-147)",
   "repair": "In export use word::rich and markdown::plain over markdown::blocks(text), without repeating a title that equals the first heading. Test: export a page with a table; document.xml has <w:tbl> and no '**' or '##'."
  },
  {
   "title": "Totals in a spreadsheet the agent made are blank in a Mac preview, and become dead text when I make it an editable table.",
   "severity": "wrong",
   "steps": "call make_file with kind spreadsheet, a table with =D2*(1+E2/100) and =SUM(D2:D4). Download and look with QuickLook (space bar). Then in Artifacts open it, 'Make an editable table', Export > CSV.",
   "expected": "Numbers in the total and computed cells, in the preview and in the editable table.",
   "seen": "QuickLook: 'Montant TTC' and the Total row are empty. Editable table: cells read '=SUM(D2:D4)' and never calculate; CSV 'values only' holds '=D2*(1+E2/100) with an apostrophe.",
   "picture": "$SCRATCH/use/artifacts/work/Ventes Q3 (brouillon).xlsx.png",
   "where": "crates/crew-core/src/documents/sheet.rs:117 writes <f> without a cached <v>; apps/desktop/src/shell/page-tools.js:62-77 asks for values, gets formulas and escapes them (fromOutside)",
   "repair": "Compute the allowed formulas when writing and store <v> beside <f>. Test: the sheet XML of =SUM(1,2) holds <v>3</v>, and the editable table made from it shows the number."
  },
  {
   "title": "A deleted file or page is gone for good: there is no undo, trash or archive.",
   "severity": "blocks",
   "steps": "Artifacts > open any file > the bin icon > Delete.",
   "expected": "An Undo in the 'Deleted' message or a place to get it back, as the test plan asks (row A5: deletes to trash and restores).",
   "seen": "The dialog says it removes the file and its saved versions; after Delete only 'Deleted'. Nothing anywhere brings it back.",
   "picture": "$SCRATCH/use/artifacts/shots/30-delete.png",
   "where": "crates/crew-core/src/library.rs:365-368 (ctx.delete at once)",
   "repair": "Mark the file deleted and keep it 30 days with a 'Recently deleted' view and an Undo in the message. Test: delete, restore, same text and versions."
  },
  {
   "title": "Search does not find accented words typed without accents.",
   "severity": "wrong",
   "steps": "Have files containing 'Éoliennes' and 'Nordlys Énergie'. Artifacts > ... > Search files; type 'eoliennes', then 'energie'.",
   "expected": "The same files as with the accents.",
   "seen": "'No matching files' both times, although 'Énergie' is in a file name; 'Éoliennes' finds the spreadsheet.",
   "picture": "$SCRATCH/use/artifacts/shots/27-search.png",
   "where": "crates/crew-core/src/library.rs:242-245 compares to_lowercase() only",
   "repair": "Fold accents (NFD, drop combining marks) on both sides. Test: 'energie' finds 'Énergie'."
  },
  {
   "title": "Renaming a file without typing '.pptx' or '.pdf' makes the download a file the computer cannot open by name.",
   "severity": "wrong",
   "steps": "Open 'Comité de pilotage Nordlys.pptx' > Rename > 'Comité janvier' > Save changes > Download.",
   "expected": "'Comité janvier.pptx'.",
   "seen": "Downloads 'Comité janvier' with no ending; the same with a renamed PDF.",
   "picture": "$SCRATCH/use/artifacts/shots/29-renamed.png",
   "where": "crates/crew-core/src/library.rs:262-265 (edit sets the typed name as it is)",
   "repair": "For a binary file keep the old ending when the new name lacks it. Test: rename a docx to 'x', the export is named 'x.docx'."
  },
  {
   "title": "The revenue report is only calculated when the chat runs on 'Local tools'; with a model the file is just handed to the model, and /revenue does not exist.",
   "severity": "wrong",
   "steps": "Attach payments.csv in Mercury's chat and send /revenue 2026-11, then /revenue-report 2026-11. Turn on the 'Revenue report' skill for Mercury and send it again with a model selected, then with 'Local tools'.",
   "expected": "Like /month-close and /collections: Mercury's own exact figures whatever model is chosen, or words saying what to switch on.",
   "seen": "/revenue and, without the skill, /revenue-report: 'Unknown tool. Use /help'. With the skill and LM Studio the pretend model received the raw CSV (seen twice), so the numbers would be the model's. Only with 'Local tools' is the exact report shown.",
   "picture": "$SCRATCH/use/artifacts/shots/49-skills.png",
   "where": "crates/crew-core/src/revenue.rs:20-24 and skills.rs:112-113 require model == LOCAL; statements.rs and invoices.rs set the model to LOCAL themselves",
   "repair": "Have the revenue skill set job model to LOCAL as the other money commands do, accept /revenue, and answer 'turn on the Revenue report skill' when it is off. Test: with a model connected the reply is the computed report."
  },
  {
   "title": "One file the upload does not like stops the whole batch, and the message does not say which file.",
   "severity": "annoying",
   "steps": "Upload files: pick notes.md, photo.png, a Latin-1 CSV (as French Excel saves it) or an empty txt, and others; press Upload.",
   "expected": "Good files go in, and each refused file is named with the reason; a Latin-1 CSV is read.",
   "seen": "'Use UTF-8 text.' or 'Choose a nonempty file up to 100 MB.' with no name; files after the bad one stay unsent in the dialog, earlier ones were silently added.",
   "picture": "$SCRATCH/use/artifacts/shots/34.png",
   "where": "apps/desktop/src/shell/artifacts.js:162 (submit loop); crates/crew-core/src/extract.rs:193",
   "repair": "Upload each file on its own, list refusals by name, and read Windows-1252 text. Test: [good, empty, good] stores two and names one."
  },
  {
   "title": "A French or Brazilian CSV (semicolons, decimal commas) is refused with a message that seems wrong to the person.",
   "severity": "annoying",
   "steps": "In the Collections chat attach a CSV 'id;account;email;due;amount;currency;status' with amount '1 250,50' and send /collections over 30 days.",
   "expected": "It is read, or the message says that commas must separate columns and amounts use a dot.",
   "seen": "'Use these CSV columns once each: id,account,email,due,amount,currency,status.' although the file has exactly those columns.",
   "picture": "$SCRATCH/use/artifacts/shots/45-attached.png",
   "where": "crates/crew-core/src/finance_csv.rs:236",
   "repair": "Accept ';' files with decimal commas, or detect the ';' header and say so. Test: a ';' header gets a message that names the separator."
  },
  {
   "title": "The list of earlier versions shows when and by whom a version was replaced, not written.",
   "severity": "wrong",
   "steps": "Let Mercury save a page (1:03 pm), edit and save it a few minutes later, open 'Earlier versions'.",
   "expected": "v1 · 1:03 pm · Mercury.",
   "seen": "'v1 · December 24 · 1:07 pm · You', while the page header had said 1:03 pm, made by Mercury.",
   "picture": "$SCRATCH/use/artifacts/shots/21-versions.png",
   "where": "crates/crew-core/src/store.rs:914-919 stores now() and the current actor with the old contents",
   "repair": "Store the old entry's own updated time and last writer. Test: the revision of an agent page edited by the owner names the agent and the first save time."
  },
  {
   "title": "Only written pages can go into folders; Word, Excel, PowerPoint and PDF files cannot be filed.",
   "severity": "annoying",
   "steps": "Create a folder, then open any .docx or .xlsx in Artifacts.",
   "expected": "'Move to folder' for every file, so a customer's material sits together.",
   "seen": "The button exists only on pages; documents have Rename, versions, Download, copy, delete.",
   "picture": "$SCRATCH/use/artifacts/shots/12-xlsx.png",
   "where": "apps/desktop/src/shell/preview.js:55 (page? only); crates/crew-core/src/page_folders.rs",
   "repair": "Allow any artifact in a folder. Test: move a docx, it shows in the folder after reload."
  },
  {
   "title": "Earlier versions cannot be compared, and show as raw Markdown.",
   "severity": "annoying",
   "steps": "Edit a page twice > Earlier versions > open v1.",
   "expected": "What changed, marked, against the current text.",
   "seen": "Only the old text with '##', '**' and '|' and a Restore button; I had to compare by eye.",
   "picture": "$SCRATCH/use/artifacts/shots/22-v1.png",
   "where": "Earlier versions dialog in apps/desktop/src/shell (data from crates/crew-core/src/library.rs:397-413)",
   "repair": "Show a line diff against the current version with the rendered text. Test: a changed line appears as removed and added."
  },
  {
   "title": "A PDF the agent makes looks like a text dump: tables as lines with bars and headings like any other line.",
   "severity": "annoying",
   "steps": "call make_file with kind pdf, two headings and a budget table; open the PDF.",
   "expected": "Larger headings and an aligned table, as in the Word file.",
   "seen": "One font size throughout; rows read 'Conseil | 120 000 €| 131 500 €| +11 500 €'.",
   "picture": "$SCRATCH/use/artifacts/work/Compte rendu Nordlys.pdf.png",
   "where": "crates/crew-core/src/documents/make.rs:147 (markdown::plain) and documents.rs:141-215",
   "repair": "Lay out blocks (heading sizes, table columns) in the PDF writer. Test: the heading uses a larger size than the body."
  },
  {
   "title": "Every time I attach the same CSV, another copy with the same name is added to Artifacts.",
   "severity": "annoying",
   "steps": "Run /revenue-report with payments.csv four times, attaching it each time; open Artifacts.",
   "expected": "One file, or chat attachments kept out of the main list.",
   "seen": "Four identical 'payments.csv', two 'mrr.csv', two 'ledger.csv' bury the documents the agents made.",
   "picture": "$SCRATCH/use/artifacts/shots/61-900-list.png",
   "where": "apps/desktop/src/shell/conversation.js:578-590 (every attachment is uploaded as a new artifact)",
   "repair": "Reuse an identical file (same name and bytes) or filter chat attachments from 'All files'. Test: attaching the same file twice leaves one."
  },
  {
   "title": "On a phone-size window the page editor squeezes the page name to four letters and breaks table words.",
   "severity": "cosmetic",
   "steps": "Window 390x844 > open a page with a four-column table > Edit.",
   "expected": "The name readable, a compact toolbar, a table that scrolls sideways.",
   "seen": "Name shows 'Plan', buttons take five rows before the text, 'Cadrag/e', 'Respo/nsable'.",
   "picture": "$SCRATCH/use/artifacts/shots/72-phone-edit.png",
   "where": "apps/desktop/src/shell/page-editor.css and the page view header",
   "repair": "Give the name its own line, move secondary buttons under '...', and let tables scroll instead of breaking words. Check at 390 px."
  }
 ],
 "ideas": [
  "Make what leaves Mercury send-ready: one renderer for page export and make_file that produces real headings, tables and every character in Word and PDF, with computed values in spreadsheets.",
  "Add 'Recently deleted' and a one-click 'What changed' between versions, so a busy person can trust agents and their own quick edits.",
  "Group files by customer or project: folders for every file type, chat attachments kept out of the main list, and accent-free search."
 ],
 "notTried": [
  "Opening the exports in Microsoft Word, Excel, PowerPoint, Numbers, Pages or Preview themselves (checked only with unzip, XML parsing, textutil and QuickLook thumbnails)",
  "Public link and webhooks (S12): they exist only on a server, which my task did not have",
  "Browser rows O01-O03 and arranging Canvas cards (O06), apart from keeping one screen on the Canvas",
  "Picture, video and audio artifacts made by an agent; slides with embedded pictures",
  "Drag-and-drop upload and dragging a page into a folder; renaming or deleting a folder",
  "Sharing a file with one agent only, and the Page chat ('Edit with agent', /append, /replace, /rewrite)",
  "Light theme; restarting the program in the middle of a running generation",
  "Money commands with very large or multi-file inputs, and the reminder 'Save locally' file"
 ]
}
```
