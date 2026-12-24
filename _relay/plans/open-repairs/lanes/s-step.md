# Lane s-step

Read $SCRATCH/lanes/BRIEF-2.md first, completely: it holds the rules, the commands and how to finish. Read also "Who could do harm" in $SCRATCH/sec/BRIEF.md. Your weekly budget is small: read what you need, build rarely, write short notes.

Your worktree is target/swarm/models (worktree name for the scripts: models), your branch tony/s-step. It begins at the newest code. If it already holds commits or changes of this lane, an agent before you was cut off: read them first (git log, git status, git diff) and go on from there.

An independent security review of Mercury found real faults. You repair one part of them. The findings, each with the proof, the place and what two agents propose: _relay/plans/open-repairs/security/mac-client.md. Of that file only the four entries that begin with "Also", plus: the entry "Also" in _relay/plans/open-repairs/security/agents.md (the "stop all agents" switch does not stop sleeping runs from fetching the pages they watch) and the entry "Also" in _relay/plans/open-repairs/security/getting-in.md (signing yourself out everywhere). The numbered findings were repaired by another lane, whose code is already in your branch: read it first (`git log`). Also two faults a tester found: mac-to-company 2 and 5 (the 2nd and 5th entry of "findings" in _relay/plans/open-repairs/use/mac-to-company.md).

Work through them in the order of severity. For each: understand the cause in the code, look for the same cause in other places, write a test that does what the attacker did and see it fail, repair the cause with the smallest change that closes it everywhere, see the test pass. Prefer one check at the one place everything passes over several checks. Nothing that a person may do today may stop working: the pages keep their function, and what a page says stays true (change words where the behaviour changes). Refusals are plain American English sentences that say what to do. Update the plan and the guides (`_relay/plans/brain-and-backend`, `docs/`) where they promise something else.

Decided for you:
- Notes in step: the word of a server never destroys words that exist only on this Mac. When an open note here is replaced by a locked one, nothing of it is changed or removed until the person says yes (the same waiting question as for many deletions, in one line for all such notes: they were locked on the server; remove the open words here too, or keep this copy out of step). A real lock made by the person on another computer therefore asks once on this Mac; say so on the page and in the plan.
- A rename (same words, or the same note id) travels as a rename: it leaves no copy in the other side's trash. When a note arrives locked, the open copies of the same note in the trash and in the versions of that side go. A rename that only changes capital letters or accents travels too, in both directions.
- The last words written on this Mac are never pushed out of the versions by versions that sync made.
- "Many deletions" counts what the server removed within 24 hours, against the size of the folder at the beginning of those hours.
- An attachment travels only when it belongs to the note that names it, and no note outside the chosen folder names it.
- The random test of notes in step (in_step_random) must stay green with 200,000 rounds; add these cases to its model where they fit.
- The stop switch stops everything that works by itself: sleeping runs look at nothing while it is on, and go on when it is off again.
- "Sign out everywhere" for your own address ends every other device and all keys for AI tools, and keeps this window and your password. The page says so before.

At the end run the complete test programs of the crates you changed, Clippy for them, and the interface tests if you changed the interface. Commit in logical steps.
