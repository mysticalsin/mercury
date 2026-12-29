# Lane locks

Branch `tony/fix2-notes`, worktree `target/swarm/tidy`.

YOUR LIST
1. Every finding in the review findings below.
2. F1 (a reply that read a note stays readable after a lock that gives the note a new id), F2 (the title of a locked note stays readable in tasks made by an assistant, an agent or Ask), F31 (locked notes lower the health score).
Files: crates/workspace-core/src/{lock.rs,lock/,trash.rs,vault.rs,graph.rs}, crates/crew-core/src/agent_tools.rs, crates/local-brain-server/src/vault_routes.rs, apps/desktop/src/mercury/views/NotesStudio.tsx.
Care: nothing may be lost or left readable. Accept unsealed content of a "*.locked" file only when its length equals the recorded size; otherwise it is an unopened file and the lock stays. The give-up tick must be cleared by every failure and must name the files it gives up, so that a file that starts failing later is not included. For F1 follow the note through the id change (the lock id), do not match by title.

## Review findings for fix-notes

### An empty or replaced file is taken as the plain original when the attachment's own name ends in .locked (yes, medium)
Where: crates/workspace-core/src/lock.rs:409-417 and 425-437, 455-480; lock/edit.rs:66-68; trash.rs:452
Why: Confirmed for unlock. named_so comes from the recorded was.path ending .locked, whatever the form of the note, and a current-version lock keeps that ending in was.path (lock.rs:199-226). If the neutral file is empty, under 11 bytes or foreign, lock.rs:417 returns it as good content. It is missing from 'unopened', it is written to the original path, forward() then removes the neutral file, and sealed_meta and lock_id are dropped. A sealed file that arrives later can no longer be opened by the app. Introduced by this change (the named_so arm).

Narrower than reported:
- A truncated copy of Mercury's own ciphertext still starts 'rain-lock-v', so it is refused. Only empty, very short or foreign content gets through.
- It needs a user attachment whose own name ends .locked.
- The foreign bytes are moved, not destroyed. The loss is the record, and unauthenticated content is accepted as the person's file.
- In trash.rs:452 only trash items with no 'was' qualify, so files deleted after a current lock are not affected.
- edit.rs can only overwrite on a first-form note.
Smallest fix: Accept unsealed content only if its length equals the recorded was.size_bytes (and it lacks the rain-lock-v prefix). Use one helper for lock.rs:417, edit.rs:66 and trash.rs:452. Otherwise treat the file as unopened. Do not gate on !is_bound alone: a second-form note can still hold a plain file that edit.rs:63 skipped, and it would then be wrongly reported as damaged.

### The give-up tick stays set after its checkbox disappears (partly, low)
Where: apps/desktop/src/mercury/views/NotesStudio.tsx:624, 634-637, 1501-1506; crates/local-brain-server/src/vault_routes.rs:253; crates/workspace-core/src/lock.rs:425
Why: The UI path is real. giveUpFiles is cleared only by closeLock (line 602). A wrong passphrase replaces lockProblem, which hides the box while the state stays true, and the next correct submit sends withoutDamaged=true. The server takes no file list, so every file unopened at that moment is given up. Introduced by this change.

Two corrections. A newly evicted file is not given up: read_unlinked errors for a .locked path and lock.rs:404 returns the error even when losing. Only a file that is present and does not decrypt is given up. Harm beyond what the person consented to also needs a second file B to fail between the tick and the retry. For file A the tick was given in the same dialog moments earlier.
Smallest fix: Call setGiveUpFiles(false) in the catch of submitLock, so any failure requires a fresh visible tick. Sending the shown file ids to unlock_losing would also close the window where B starts failing without any mistype.

### A deleted file that an earlier version left sealed on an unlocked note can no longer be restored, and the message leads into a loop (partly, low)
Where: crates/workspace-core/src/trash.rs:313-331, 400-432
Why: The refusal is real. An own-name first-form .locked item on an unlocked note makes trash_sealed true, so restore refuses. A new lock wraps it a second time, because lock_note passes earlier=false. After unlock the inner first-form ciphertext is left under .locked and restore refuses again. It needs an earlier version to have unlocked the note and left the item sealed (the 893eb25 code skipped own-name items).

The loop is not strict. After the second lock, restore is allowed while the note stays locked, but the file yields only the old ciphertext.

No ability was lost. Before this change restore returned that same ciphertext as x.pdf.locked, and no app path decrypted it. The bytes stay on disk. The new part is a refusal with misleading advice.
Smallest fix: In seal_trashed, pass earlier = true to unwrapped() for an own-name item (title != FILE and path ends .locked), computed before the title is overwritten. The next lock then removes the old layer instead of wrapping it. This works only if the new passphrase equals the old one. Otherwise restore needs a passphrase.

### Not every file the installed version left in clear is sealed on the next save (yes, low)
Where: crates/workspace-core/src/lock/edit.rs:60-71; lock/journal.rs:457-477
Why: Both paths follow from the code. (a) The loop covers only note.attachments, so a plain trashed file stays plain. (b) A read error hits 'continue', the note is written in the second form, and the !is_bound gate skips the file on every later save.

Not silent: exposed() lists the trashed file (item.was is None and the content is not sealed) and lists the live file once it is readable. Present before this change: 893eb25 sealed nothing on save. An unlock followed by a new lock seals them.
Smallest fix: Run the edit.rs loop on every save, not only for first-form notes, and trim '.locked' from was.path only when the content is first-form sealed (!is_bound). A second-form file sealed from plain must keep its ending. For trashed files, keeping the existing warning is enough, or seal them in save_locked.
