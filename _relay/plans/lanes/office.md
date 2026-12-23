# Lane office

Not started when this was written. Base it on the newest `tony/integration`.

LANE: real files on request. Goal: "make me a Word file, a spreadsheet or slides of this" gives a clean file that opens without a complaint.
Files: crates/crew-core/src/documents.rs with new modules for each format, crates/crew-core/src/{library.rs,local_tools.rs} (few lines), apps/desktop/src/shell/{document-view,local-tools}.js, docs/user.md.
DECISIONS
- No new dependency: Word and PDF are written today; write Excel (values, formulas from table pages as formulas, column widths, a bold heading row, dates and numbers as such) and PowerPoint (title, text with bullet levels, table, picture, speaker notes, one plain layout of our own) as small XML writers with what the workspace already has for ZIP and XML.
- One tool for agents, "make a file": kind, title, content as Markdown or table. It saves into Files, private to the person, and shows the file in the reply. The description tells the model the slide format that the app's own slide page already understands, so that agents can make slides that can be played.
- Text from outside never becomes a formula, a macro or a link that runs something.
- Test each file by reading it back with the app's own reader and by checking its parts against the format's rules (content types, relations, valid XML, no duplicate ids). If /usr/bin/qlmanage or textutil can open it in a test on a Mac, use that as an extra check, skipped elsewhere.

## Behaviours

### brain-139 (partly, size S)
Behaviour: Agents build slide presentations that you can step through or autoplay.
Mercury today: The app can step through and autoplay a slide page, but agents are never told the slide format (the save tool only asks for Markdown), so it works when the person types the markers.

### brain-142 (partly, size L, needs new dependency)
Behaviour: On request agents produce sendable office files: documents, spreadsheets, slide decks and PDFs.
Mercury today: Pages export to PDF or Word and /save writes a PDF or Word file into a connected folder; no agent tool makes these on request, and there is no Excel or PowerPoint output.

### agents-105 (partly, size L, needs outside service)
Behaviour: Built-in skills carry full step-by-step method and pull live data from their apps; say so if unreachable.
Mercury today: One-line instructions; revenue report reads an attached CSV, not billing.
