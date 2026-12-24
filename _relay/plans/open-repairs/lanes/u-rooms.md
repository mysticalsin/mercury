# Lane u-rooms

Read $SCRATCH/use/wave2/BRIEF.md first, completely, and then what it names.

Your worktree is target/swarm/rooms (worktree name for the scripts: rooms), your lane and branch: u-rooms (tony/u-rooms). Your port: 49000 (the browser uses 49001). If the worktree already holds commits or changes of this lane, an agent before you was cut off: read them first (git log, git status, git diff) and go on from there.

Your faults: rooms 1 to 12, two-people 5 and 11.

Decided for you:
- A step that is a person's yes is done when that person says yes. No model judges it. Who may not accept their own work stays as it is for everything else.
- The verdict of a checker is read tolerantly (PASS, Pass., **PASS**), and an answer that is neither is a new question to the checker once, then a person decides.
- A task in a room and its card on the board are one state: when a check sends the work back, the task is open again with the reason in plain words. What a person completed themselves is not judged by a model.
- A new room with a colleague in it takes the private lead out by itself and says so.

Repair them as the brief says. The budget is small. Faults marked "blocks" and "wrong" come first and are all repaired (or shown not to hold). "annoying" and "cosmetic" ones only where a few lines repair them; list the others in "left". Read only what you need, write the code and tests of several faults before you build, build rarely, keep notes short. At the end build your program and your interface, start your copy once and see the most important repairs work in it, then finish as the brief says.
