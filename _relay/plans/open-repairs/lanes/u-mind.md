# Lane u-mind

Read $SCRATCH/use/wave2/BRIEF.md first, completely, and then what it names.

Your worktree is target/swarm/folders (worktree name for the scripts: folders), your lane and branch: u-mind (tony/u-mind). Your port: 48940 (the browser uses 48941). If the worktree already holds commits or changes of this lane, an agent before you was cut off: read them first (git log, git status, git diff) and go on from there.

Your faults: mind 1, 2, 3 and 5 to 15 (12 is the same as today 13), today 12, meetings 5, notes 6, and everything in "alsoSeen" of mind.

Decided for you:
- "I did not find this" is the right answer when no source holds what the question names. Search quality is guarded by the existing tests with the hard questions: they must stay green; add the new cases to them.
- Words inside attached files are found by search, Ask and the agents' search. Look first at the table "attached" in workspace-core/src/search.rs and at the readers for office files, PDF and pictures: use what is there.
- "Save as note" on an answer (question, text, links to its sources). "Keep as brief": stores the question and shows the newest answer with its day and an Update button; it asks a model again only when the person presses Update.
- The three views of the brain show the same items with the same filters.

Repair them as the brief says. The budget is small. Faults marked "blocks" and "wrong" come first and are all repaired (or shown not to hold). "annoying" and "cosmetic" ones only where a few lines repair them; list the others in "left". Read only what you need, write the code and tests of several faults before you build, build rarely, keep notes short. At the end build your program and your interface, start your copy once and see the most important repairs work in it, then finish as the brief says.
