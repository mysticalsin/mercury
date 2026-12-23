# Lane files

Branch `tony/fix2-files`, worktree `target/swarm/hover`.

YOUR LIST
1. Every finding in the review findings below.
2. F3 (folder and tool permissions survive deleting the account), F4 (an "always allow" rule also covers work handed over by another agent), F32 (closing a Chrome tab asks twice), F33 (reading a page refuses Chromium and Firefox Nightly).
Files: crates/crew-core/src/computer/, crates/crew-core/src/account_removal.rs, crates/local-brain-server/src/crew/{computer.rs,hover.rs,hover/}, crates/hover/src-rust/, docs/security.md, docs/user.md.
Decisions: a file change commits an intent row before it writes and is settled at the next start, so there is never a changed file without a record; Undo is safe to repeat; old copies are private to the person (mode 0600) and are swept when no row names them or when their row is older than the record is kept. "Always" covers only work the person started themselves with that agent; anything handed over, scheduled or started by another agent asks. Agent commands stay switched off.

## Review findings for fix-files

### A connected local MCP program still gives agents commands and unrestricted file writes, while the docs say agents cannot run commands (partly, low)
Where: docs/security.md:68; docs/user.md:35; crates/crew-core/src/apps.rs:170-175, :428-443; crates/app-directory/src/mcp/mod.rs:438-448
Why: The path is real. The organisation allows programs by default, add_program starts one, and a reviewed tool that reports destructiveHint=false and openWorldHint=false (or read-only) is Write, which runs unasked on 'Just do it'. change_file's path rules do not apply to it. It is exaggerated as a security hole: it takes a deliberate connection with per-agent access, 'Only use models on this computer' must be off (add_program refuses otherwise, and it is on for new installs), and unannotated or destructive tools always ask. The risk is also disclosed: the Add program dialog says it runs with your own permissions (shell/directory.js:191), and docs/outbound.md:96 says it can reach whatever it likes. What remains is an unqualified doc sentence. That sentence was added by this change, so it is not pre-existing as claimed, although the program feature itself is older.
Smallest fix: Add one sentence to security.md and user.md: Mercury has no command tool of its own, but a program you connect runs with your full rights and can do whatever its tools offer, outside the file rules. Forcing every program tool to High is a separate product decision.

### Files that shell profiles or Git run are writable when their names have no leading dot (yes, low)
Where: crates/crew-core/src/computer/look.rs:89-108, :534-538; docs/security.md:71-73
Why: runs_by_itself and self_running test only path components. ~/dotfiles/zshrc (the target of a ~/.zshrc link), repo.git/config and githooks/pre-commit match no rule. Guard.project does not treat those folders as broad, and Place opens them because the target itself is a plain file with one name. put() keeps the executable mode. It still needs a High approval with the path and diff shown, plus an existing link, bare repository or core.hooksPath. It predates this change, which only widened the refusals. The docs' 'refuses shell profiles, Git data' is broader than the code.
Smallest fix: Refuse a target that equals the resolved target of a known profile in HOME (.zshrc, .zprofile, .zshenv, .bashrc, .bash_profile, .profile, .gitconfig). Refuse any ancestor that holds HEAD, objects and refs. Say in the docs that custom hook folders and other scripts can still run, so read the card.

### Undo is not put back if the commit itself fails (yes, low)
Where: crates/crew-core/src/computer/mod.rs:199-208; crates/crew-core/src/store.rs:298-311
Why: The action runs inside Store::write. look::undo changes the file, ctx.save succeeds and line 207 deletes the copy, all before the before_commit hooks and COMMIT. If those fail (for example disk full), the rows roll back to 'done' but the file is already undone and redo is never called. A later Undo refuses because the hash no longer matches. For an agent-created file, the file is gone although an error was reported. It needs a rare commit fault, and no words of the person's own are lost. It predates this change.
Smallest fix: Do not delete the copy inside the action; sweep it only once the row is committed as 'undone'. Let undo accept a file that already holds the copy's words (or is absent when copy is empty) and just record it, so a retry repairs the record.

### A crash or a cancelled run between the write and the commit leaves a change with no record and no Undo (yes, low)
Where: crates/crew-core/src/computer/mod.rs:145-176; crates/crew-core/src/agent_run.rs:353-370, :444-450
Why: The 'started' record row, the change row and the write share one transaction, so a kill after change.write() and before COMMIT leaves the new words with no row, and the copy sits unnamed in replaced/. Nothing reconciles it at start. Cancel alone is harmless because spawn_blocking still finishes and commits. The cancel variant also needs the closure to fail after the write, so there are two faults. The window is very small. It predates this change, which added the put-back for ordinary failures.
Smallest fix: Commit an intent row (target, copy path, after hash, status 'writing') in its own transaction before writing, mark it done afterwards, and settle leftover 'writing' rows at start.

### Old copies of changed files are kept with no expiry (yes, low)
Where: crates/crew-core/src/computer/mod.rs:179-187, :343-367
Why: keep() writes the old words to <data>/replaced/<uid>. The only removals are a successful undo, the failed-change put-back and end_all, which finds copies through change rows. forget_restored deletes those rows and leaves the files, and nothing prunes by age. Agents cannot reach the folder because the data folder is closed to them. Another program running as the same user can, as it could any of the user's files. The docs promise the copy for Undo but state no retention. It predates this change.
Smallest fix: Sweep replaced/ in tick: delete files that no change row names, and rows with their copies once they are older than the record retention period. Create the copies with mode 0600.

### The diff turns a literal \u{9} in a file into a tab (yes, low)
Where: crates/crew-core/src/computer/look.rs:516 (with visible() at :193-199)
Why: line() escapes a real tab to the six characters \u{9}, then replace() turns every such sequence into a tab, including ones that were literally in the file. A change between a tab and that text shows '-' and '+' lines that look identical. It affects only that exact sequence, which in many languages' strings means a tab anyway. differences() already did this before this change.
Smallest fix: Give visible() a mode that keeps tabs but escapes newlines, use it in differences(), and remove the replace().
