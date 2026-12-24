# Lane s-words

Read $SCRATCH/lanes/BRIEF-2.md first, completely: it holds the rules, the commands and how to finish. Read also "Who could do harm" in $SCRATCH/sec/BRIEF.md. Your weekly budget is small: read what you need, build rarely, write short notes.

Your worktree is target/swarm/vault (worktree name for the scripts: vault), your branch tony/s-words. It begins at the newest code. If it already holds commits or changes of this lane, an agent before you was cut off: read them first (git log, git status, git diff) and go on from there.

An independent security review of Mercury found real faults. You repair one part of them. The findings, each with the proof, the place and what two agents propose: _relay/plans/open-repairs/security/colleague-words.md, _relay/plans/open-repairs/security/model-written-runs.md. The numbered findings of _relay/plans/open-repairs/security/agents.md were repaired by another lane, whose code is already in your branch: read it first (`git log`) and build on its marks and helpers instead of making new ones. The entry "Also" about "Stop all agents" belongs to another lane.

Work through them in the order of severity. For each: understand the cause in the code, look for the same cause in other places, write a test that does what the attacker did and see it fail, repair the cause with the smallest change that closes it everywhere, see the test pass. Prefer one check at the one place everything passes over several checks. Nothing that a person may do today may stop working: the pages keep their function, and what a page says stays true (change words where the behaviour changes). Refusals are plain American English sentences that say what to do. Update the plan and the guides (`_relay/plans/brain-and-backend`, `docs/`) where they promise something else.

Decided for you:
- Where the second agent corrects the first one, the second agent is right.
- One mark on a run says that its words were composed (by a model, from a colleague's or an outside text) and not typed by the person; it is set where such runs are made and is carried by retry, hand-over, threads, take-over and waking. Everything that treats words as the person's own asks this one helper. Schedules keep the words the person saved.
- Words of somebody else that no admin approved for the workspace count as outside words for the run that reads them, with the writer's name at the source. While a run holds outside words, everything above reading asks first, also with "Just do it".
- Sending always shows the card with the exact message, whatever the agent's level is (the plan says so). Say it where the level is chosen.
- What a person shared with a team ends with that person: removed or switched off, nobody's search, chat or agent finds it, and running work that used it stops. It is back when they come back.
- In a shared room the model is told who wrote what.
- A person who is removed or switched off gets no new runs in any way, also not after the 30 days.
- A colleague's agent whose instructions changed since the person last used it says so on its page and once above the message box.

At the end run the complete test programs of the crates you changed, Clippy for them, and the interface tests if you changed the interface. Commit in logical steps.
