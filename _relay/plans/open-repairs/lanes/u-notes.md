# Lane u-notes

Read $SCRATCH/use/wave2/BRIEF.md first, completely, and then what it names.

Your worktree is target/swarm/ui (worktree name for the scripts: ui), your lane and branch: u-notes (tony/u-notes). Your port: 49060 (the browser uses 49061). If the worktree already holds commits or changes of this lane, an agent before you was cut off: read them first (git log, git status, git diff) and go on from there.

Your faults: notes 1 to 4, 8, 10, 11, 12, 14 and 15.

Decided for you:
- Nothing that grows with the size of the notes holds the database: reading is done before the write, in steps, and it stops at once when Mercury is told to quit. A note with 70,000 lines is read in under a second. While 20 MB of notes are read in, every page answers within a second. Prove it with a run in the real program.
- "Export the vault" carries every file the folder shows, the folders closed to agents and the smart folders; bringing it back into a new Mercury gives the same (a folder that is closed on one side stays closed). What still cannot travel is named in the export and on the page.
- A new note starts empty.
- Renaming a note changes only links that hold its old title. Links that use another name of it, or its id, keep their words and still work.
- A folder can be renamed (its closed state, its smart folders and links go with it) and deleted; the notes in it go to the Trash after a question that says how many. A folder that is kept in step with a company cannot be renamed or deleted until that is switched off: say so.
- Files that cannot be read are listed on the Vault page with the reason.

Repair them as the brief says. The budget is small. Faults marked "blocks" and "wrong" come first and are all repaired (or shown not to hold). "annoying" and "cosmetic" ones only where a few lines repair them; list the others in "left". Read only what you need, write the code and tests of several faults before you build, build rarely, keep notes short. At the end build your program and your interface, start your copy once and see the most important repairs work in it, then finish as the brief says.
