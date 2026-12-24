# Lane s-read

Read $SCRATCH/lanes/BRIEF-2.md first, completely: it holds the rules, the commands and how to finish. Read also "Who could do harm" in $SCRATCH/sec/BRIEF.md. Your weekly budget is small: read what you need, build rarely, write short notes.

Your worktree is target/swarm/apps (worktree name for the scripts: apps), your branch tony/s-read. It begins at the newest code. If it already holds commits or changes of this lane, an agent before you was cut off: read them first (git log, git status, git diff) and go on from there.

An independent security review of Mercury found real faults. You repair one part of them. The findings, each with the proof, the place and what two agents propose: _relay/plans/open-repairs/security/hostile-uploads.md. Also one fault a tester found: notes 7 (the 7th entry of "findings" in _relay/plans/open-repairs/use/notes.md: damaged and password-protected documents are accepted as if they had been read).

Work through them in the order of severity. For each: understand the cause in the code, look for the same cause in other places, write a test that does what the attacker did and see it fail, repair the cause with the smallest change that closes it everywhere, see the test pass. Prefer one check at the one place everything passes over several checks. Nothing that a person may do today may stop working: the pages keep their function, and what a page says stays true (change words where the behaviour changes). Refusals are plain American English sentences that say what to do. Update the plan and the guides (`_relay/plans/brain-and-backend`, `docs/`) where they promise something else.

Decided for you:
- Every foreign file that needs a parser (PDF, Word, Excel, PowerPoint, other packed formats) is read in a second process of the program itself, whatever way it came in: upload, attachment of a note, connected folder, index of the notes, preview, capture, import, something sent to a company, a file an agent reads. One function for all of them, in the lowest crate that needs it. The program starts itself with a hidden first argument; `local-brain` and the Mac app (apps/desktop/src-tauri) both answer it before they do anything else: no window, no Dock icon, no data folder, no Keychain, no network. Bytes go in on standard input, words come back on standard output.
- Limits: 30 seconds, 256 MB of memory on a server and 512 MB on a Mac, and not more words out than Mercury keeps. They hold on macOS and on Linux (macOS does not enforce RLIMIT_AS: a counting allocator that is only armed in the reading process is one way), and tests prove each with a real file: a form that calls itself, a small stream that unpacks to gigabytes, reading that takes too long. At most two such processes at a time.
- When the second process cannot be started, the file counts as not readable. Nothing is ever parsed in the main process instead. Tests need a program they can start: see how other tests find `local-brain`, and keep it simple.
- A file that could not be read is remembered by its content (and the version of Mercury) and is not tried again by every search. The person sees it at the file, in plain words with what to do: protected by a password, damaged, too large to read, or no words in it.
- Reading must stay quick: say what starting the process costs (measure), and that a folder with 300 small documents is not read more than a third slower than before.
- Pictures that go to Apple's text recognition stay as they are.

At the end run the complete test programs of the crates you changed, Clippy for them, and the interface tests if you changed the interface. Commit in logical steps.
