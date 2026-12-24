# Lane u-today

Read $SCRATCH/use/wave2/BRIEF.md first, completely, and then what it names.

Your worktree is target/swarm/money (worktree name for the scripts: money), your lane and branch: u-today (tony/u-today). Your port: 48960 (the browser uses 48961). If the worktree already holds commits or changes of this lane, an agent before you was cut off: read them first (git log, git status, git diff) and go on from there.

Your faults: today 1 to 8, 11, 14 and 15 (for 8 look first at what meetings/rules.rs can do now), first-hour 15, and from "alsoSeen" of today: "A meeting from my calendar file today" and "My own overdue promise is nowhere on Today".

Decided for you:
- A task can be opened and changed (title, day, owner, priority) on the board and on Today with the same small form; it saves when the person leaves the field or presses Enter, never in the middle of typing.
- What others owe me and is late stands on Today, whether it was a promise in a note or a task given to them.
- "/today" and a schedule that says "brief me on today" say the same as the Today page, made from the same data.
- "Wait until the next time is due" does what it says: a missed time is left out and the next one runs. Offer the other behavior as its own choice, "Run it once when Mercury is back". Saved schedules keep what they do today.
- The brief before a meeting says in one line when notes that are closed to agents or locked were left out (how many, not which).
- The heading "First" on Today becomes words that say what stands there.

Repair them as the brief says. The budget is small. Faults marked "blocks" and "wrong" come first and are all repaired (or shown not to hold). "annoying" and "cosmetic" ones only where a few lines repair them; list the others in "left". Read only what you need, write the code and tests of several faults before you build, build rarely, keep notes short. At the end build your program and your interface, start your copy once and see the most important repairs work in it, then finish as the brief says.
