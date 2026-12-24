# Lane u-meetings

Read $SCRATCH/use/wave2/BRIEF.md first, completely, and then what it names.

Your worktree is target/swarm/gaps (worktree name for the scripts: gaps), your lane and branch: u-meetings (tony/u-meetings). Your port: 48900 (the browser uses 48901). If the worktree already holds commits or changes of this lane, an agent before you was cut off: read them first (git log, git status, git diff) and go on from there.

Your faults: meetings 3, 4, 6 to 9 and 11 to 15 (5 belongs to another lane; 1, 2 and 10 are repaired already in the newest code: look at crates/workspace-core/src/meetings/rules.rs and views/MeetingsView.tsx).

Decided for you:
- A series is worked out in one place for every reader (overview, list, page, search).
- What a person typed for a meeting (title, notes, agenda, the open editor) stays until it is saved or thrown away by them, also after a reload; the chosen language and speech model are remembered for good. Nothing of a locked note is kept there.
- A finished action looks finished everywhere (page, lists, copy, Word, PDF, follow-up mail).
- "Add a calendar file" stands beside "Before the meeting" where no Mac calendar can be read.

Repair them as the brief says. The budget is small. Faults marked "blocks" and "wrong" come first and are all repaired (or shown not to hold). "annoying" and "cosmetic" ones only where a few lines repair them; list the others in "left". Read only what you need, write the code and tests of several faults before you build, build rarely, keep notes short. At the end build your program and your interface, start your copy once and see the most important repairs work in it, then finish as the brief says.
