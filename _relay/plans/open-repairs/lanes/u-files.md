# Lane u-files

Read $SCRATCH/use/wave2/BRIEF.md first, completely, and then what it names.

Your worktree is target/swarm/words (worktree name for the scripts: words), your lane and branch: u-files (tony/u-files). Your port: 49040 (the browser uses 49041). If the worktree already holds commits or changes of this lane, an agent before you was cut off: read them first (git log, git status, git diff) and go on from there.

Your faults: artifacts 1 to 3 and 5 to 15 (4, bringing deleted files back, belongs to another lane), notes 9, tools 7, two-people 3. Reading foreign files (extract.rs, the PDF and office readers) is being moved into a process of its own by another lane: change nothing in how files are read.

Decided for you:
- PDF: signs of typography (minus, thin and narrow spaces, dashes, bullets, arrows) become their nearest sign that the font has. For letters the built-in font does not have, embed a font only if one with a free license already lies in this repository and holds them; otherwise say in plain words which letters cannot be written and offer the Word file. Never a silent question mark.
- A page leaves as a document: Word and PDF are made from the same blocks as the page on screen (headings, lists, tables, links).
- A formula carries its value when Mercury can calculate it, and the file asks the spreadsheet program to calculate again when it opens.
- /revenue works like /invoices and the statements: Mercury calculates it itself, whatever model the chat uses.
- The same thing added again (a file in a chat, a document for the notes or the Brain, a web page) uses the one that is there and says so. A web page whose words changed becomes a new version of the same source.
- A file has the same control for who sees it as a page, in both directions.
- A version shows who wrote it and when. Older entries that do not know say nothing instead of something wrong.
- Search ignores accents everywhere the same way: use the function other searches use.

Repair them as the brief says. The budget is small. Faults marked "blocks" and "wrong" come first and are all repaired (or shown not to hold). "annoying" and "cosmetic" ones only where a few lines repair them; list the others in "left". Read only what you need, write the code and tests of several faults before you build, build rarely, keep notes short. At the end build your program and your interface, start your copy once and see the most important repairs work in it, then finish as the brief says.
