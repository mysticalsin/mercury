# Lane u-guide

Read $SCRATCH/use/wave2/BRIEF.md first, completely, and then what it names.

Your worktree is target/swarm/meet (worktree name for the scripts: meet), your lane and branch: u-guide (tony/u-guide). Your port: 49140 (the browser uses 49141). If the worktree already holds commits or changes of this lane, an agent before you was cut off: read them first (git log, git status, git diff) and go on from there.

Your faults: guide-first 1 to 13 and guide-restore 1 to 13.

Decided for you:
- The person who follows docs/hosting never ran a server. Every step names the page and the button as they are; every sentence the guide quotes is really shown (the test hosting-guide.test.ts checks it: extend it).
- The log of a server that nobody owns yet says the sentence of the guide and the link, each on a line of its own.
- After the first working model was added, the same window asks whether the agents should use it. The guide says so.
- After a restore the backup key that opened the file is the key of the new server.
- After a restore nothing starts by itself: schedules and waiting work rest until the owner presses "Start the schedules". One card on "This server" (and on Today for the owner) leads through what is left: who can sign in (with "Switch off" beside each name, because people who left after the backup are back), start the schedules, and what has to be made again (keys for AI tools, public pages, web addresses of schedules, links and codes). The guide says the same. This also makes the practice restore safe.
- Saved keys of model providers are inside the backup and come back; the guide says so, and that a backup and its key must be kept apart.
- The guide says how to restore with the command, where to type commands at each host, what to do when a restore is refused, what happens to the address, Macs and phones, and that a running server is never restored over itself.
- The first hour ends with "Back up now" and a download.
- Words: "backup key" everywhere, never "recovery key" on a server; nothing about the Keychain or "this Mac" there.

Repair them as the brief says. The budget is small. Faults marked "blocks" and "wrong" come first and are all repaired (or shown not to hold). "annoying" and "cosmetic" ones only where a few lines repair them; list the others in "left". Read only what you need, write the code and tests of several faults before you build, build rarely, keep notes short. At the end build your program and your interface, start your copy once and see the most important repairs work in it, then finish as the brief says.
