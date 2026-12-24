# Lane u-settings

Read $SCRATCH/use/wave2/BRIEF.md first, completely, and then what it names.

Your worktree is target/swarm/web (worktree name for the scripts: web), your lane and branch: u-settings (tony/u-settings). Your port: 49100 (the browser uses 49101). If the worktree already holds commits or changes of this lane, an agent before you was cut off: read them first (git log, git status, git diff) and go on from there.

Your faults: settings 2 to 15 (1 is repaired).

Decided for you:
- A window that must be answered cannot be closed with Escape, however often it is pressed (one place in shell/ui.js; look for every close:false).
- One name everywhere: "On-device only". The switch stands on Models and keys, and every message about it leads there.
- Dates are days in the time zone of the person's profile, worked out in one place.
- About shows the version and the build.
- One service that is reachable under two names (LM Studio and an "Another server" with the same address) is listed once.
- The Canvas: two hour labels never lie over each other ("10 am" and "9:36 am").

Repair them as the brief says. The budget is small. Faults marked "blocks" and "wrong" come first and are all repaired (or shown not to hold). "annoying" and "cosmetic" ones only where a few lines repair them; list the others in "left". Read only what you need, write the code and tests of several faults before you build, build rarely, keep notes short. At the end build your program and your interface, start your copy once and see the most important repairs work in it, then finish as the brief says.
