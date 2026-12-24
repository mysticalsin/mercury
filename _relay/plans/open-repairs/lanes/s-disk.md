# Lane s-disk

Read $SCRATCH/lanes/BRIEF-2.md first, completely: it holds the rules, the commands and how to finish. Read also "Who could do harm" in $SCRATCH/sec/BRIEF.md. Your weekly budget is small: read what you need, build rarely, write short notes.

Your worktree is target/swarm/meet (worktree name for the scripts: meet), your branch tony/s-disk. It begins at the newest code. If it already holds commits or changes of this lane, an agent before you was cut off: read them first (git log, git status, git diff) and go on from there.

An independent security review of Mercury found real faults. You repair one part of them. The findings, each with the proof, the place and what two agents propose: _relay/plans/open-repairs/security/disk-guard.md. Other lanes changed uploads, keys, backups and restore shortly before you: their code is already in your branch, read it first (`git log`).

Work through them in the order of severity. For each: understand the cause in the code, look for the same cause in other places, write a test that does what the attacker did and see it fail, repair the cause with the smallest change that closes it everywhere, see the test pass. Prefer one check at the one place everything passes over several checks. Nothing that a person may do today may stop working: the pages keep their function, and what a page says stays true (change words where the behaviour changes). Refusals are plain American English sentences that say what to do. Update the plan and the guides (`_relay/plans/brain-and-backend`, `docs/`) where they promise something else.

Decided for you:
- One question at one place for every way bytes come in (upload, copy, Brain file, attachment and duplicate of a note, import, notes in step, meeting sound, tools from outside): is there room? On a server it is refused with 507 and a plain sentence unless twice the new bytes and the reserve stay free. The reserve is what the next backup really needs plus 500 MB. Work out what a backup really needs (used pages of the database, the files, the check of the archive) instead of three times everything. On a person's own Mac the reserve is 1 GB.
- Under 200 MB free, everything that writes is refused with one plain banner, except: signing in and out, deleting, emptying the trash, settings, restore, and what the server itself needs to record.
- A database that cannot be written or read is never "signed out": noting the last use is best effort, and a failed lookup answers 503 with the reason. The health address stays 200 as long as the server answers (a host would otherwise restart it in a circle) and carries the word "disk low".
- The update keeps its rule (first a backup, else it does not start). The status page says early, before anybody presses Deploy, when the next update would have no room.
- Good backups are never removed to make room. The daily open copies of the database are made on a person's own Mac only; on a server the sealed backups replace them, and old open copies go after the next backup that was checked.
- The promised alert exists: `MERCURY_ALERT_URL`, set only in the host's environment, gets one short line without names, paths or numbers of the content when a backup or its check fails or when room runs short, at most once a day for each reason. The guide says how to use it.
- Large bodies: at most two uploads over 5 MB at the same time for the whole server; the turn is taken before the body is read, others wait up to 30 seconds and are then told to try again; a body that stands still for 30 seconds is dropped. The room a failed upload took is given back.
- The owner sees on the server's page how much room each person uses (no names of files) and can set a limit for each person beside the other limits (empty = none); it counts the notes folder too. Only the owner sees the free room of the disk.

At the end run the complete test programs of the crates you changed, Clippy for them, and the interface tests if you changed the interface. Commit in logical steps.
