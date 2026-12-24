# Lane s-out

Read $SCRATCH/lanes/BRIEF-2.md first, completely: it holds the rules, the commands and how to finish. Read also "Who could do harm" in $SCRATCH/sec/BRIEF.md. Your weekly budget is small: read what you need, build rarely, write short notes.

Your worktree is target/swarm/audit (worktree name for the scripts: audit), your branch tony/s-out. It begins at the newest code. If it already holds commits or changes of this lane, an agent before you was cut off: read them first (git log, git status, git diff) and go on from there.

An independent security review of Mercury found real faults. You repair one part of them. The findings, each with the proof, the place and what two agents propose: _relay/plans/open-repairs/security/mac-outbound.md. Also five faults a tester found in the same code: mac-to-company 1 (the same as finding 6), 3, 4, 8 and 13 (entries of "findings" in _relay/plans/open-repairs/use/mac-to-company.md).

Work through them in the order of severity. For each: understand the cause in the code, look for the same cause in other places, write a test that does what the attacker did and see it fail, repair the cause with the smallest change that closes it everywhere, see the test pass. Prefer one check at the one place everything passes over several checks. Nothing that a person may do today may stop working: the pages keep their function, and what a page says stays true (change words where the behaviour changes). Refusals are plain American English sentences that say what to do. Update the plan and the guides (`_relay/plans/brain-and-backend`, `docs/`) where they promise something else.

Decided for you:
- Where the second agent corrects the first one, the second agent is right (whole files, marks of locked titles with the old and the new way of folding, no rewriting of a person's own chats, no "password = value" rule in what is stored).
- An item an agent wrote from a note that is locked now: "Send" says so in one sentence and wants a tick of its own before it sends; "Move" leaves it on the Mac and names it under what stays here.
- A whole file with a locked title or a key inside is refused with the reason and what to do. For formats that cannot be looked into, the page says that comments, hidden text and properties go too and were not checked.
- Sending something again starts with the place, the audience and the parts of last time and says where it is already. What is sent is filed by its kind, not always under Business.

At the end run the complete test programs of the crates you changed, Clippy for them, and the interface tests if you changed the interface. Commit in logical steps.
