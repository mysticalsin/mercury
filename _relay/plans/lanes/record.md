# Lane record

Branch `tony/fix2-record`, worktree `target/swarm/apps`.

YOUR LIST
1. Every finding in the review findings below.
2. F10 (a deleted account's address stays in old room proposals), F20 (a second department with the same skill name leaves a double skill).
Files: crates/crew-core/src/{actions.rs,account_removal.rs,backup.rs,store.rs}, crates/guard/src/secrets.rs, crates/local-brain-server/src/{enterprise.rs,crew/actions.rs,crew/hover/gate.rs}, apps/desktop/src/shell/actions.js.
Decisions: the screen never says that nothing was changed or removed when a check, restore or missing range is in the record, also after the person confirmed it; it says how many entries were missing, when it was noticed and who confirmed. A file lock beside the database covers comparing and pruning across processes. The row for a click, scroll, typing or app switch is written before the last safety check, so that the check is the last thing before the input. An unreadable Keychain is remembered as "not compared since row N" and is never later called tampering.
gate.rs is also touched by the lane "files" (only for F32): keep your change there small.

## Review findings for fix-record

### Cutting or rewriting the newest rows gives only a confirmable question, and after one click the app says nothing was changed or removed (yes, medium)
Where: crates/crew-core/src/actions.rs:376-379 (missing), :418 (row numbered after seen), :638-646 (checked), :649-663 (waiting); apps/desktop/src/shell/actions.js:73-78; tests/actions.rs:106-115
Why: Traced it. With rows 6..10 gone, anchor.last=10 is not found, so missing() takes the last arm and writes `check` after seq 10, and the anchor moves to the new head. A `check` row explains the gap. Once confirmed, problems and confirm are empty, notes hold only `restore` rows, so the UI prints 'Nothing was changed or removed'. The rewrite-and-keep-one-fewer case also lands there. The existing test asserts check.ok after confirming. Qualifications: the question itself names a hand change and the lost count, and the check and confirmed rows stay in the list. A plain cut cannot be told apart from a crash or a restore, so asking is reasonable; the false statement afterwards is the defect. Introduced by this change (the old code wrote a permanent `break`). Needs write access to the database.
Smallest fix: In checked(), push a note for every `check` row, confirmed or not (e.g. 'Entry N: <outcome> You confirmed it.'). In actions.js, do not print 'Nothing was changed or removed' when such a row exists; say entries were missing and were confirmed. Anchoring earlier heads, to detect the rewrite case as `break`, is optional hardening.

### A .stop-runs marker beside the database turns deleted rows into a 'backup was restored' note with no question (yes, low)
Where: crates/crew-core/src/actions.rs:404-407; crates/crew-core/src/store.rs:175-178; crates/crew-core/src/backup.rs:399-404
Why: The steps work: runs_to_stop() is mere file existence, opened(restored=true) takes the restore arm before missing(), check.ok is true, and the marker is then removed. It is not silent: the row and the Check note say 'N newer entries are not in it', but the headline still says nothing was removed. It was there before this change: the old settle() also gave `restore` whenever runs_to_stop() was true, and the old check then passed. The claim that a restore is meant to be confirmed is not shown by the code; a test asserts that a restore passes without confirmation. So this is lower than reported.
Smallest fix: Same headline change as above: when a restore or check row reports missing entries, do not say 'Nothing was changed or removed'. Optionally write `check` instead of `restore` when seen > before.

### Rows added while the Keychain is unreadable reuse the lost numbers and are later reported as tampering (yes, low)
Where: crates/crew-core/src/actions.rs:313, :389-399, :372
Why: Traced it. With Unknown, nothing is compared, append() numbers from the database tip (after=0), and once rows reach anchor.last a later reconcile finds a different chain at that seq with anchor.last <= before and writes `break`. The problem line stays until that row is pruned (a year by default), not strictly for ever. It needs both a database behind the anchor and an unreadable Keychain, with enough new rows before it reads again. The result is a false alarm; nothing is lost or exposed. The old code also could mislabel an unreadable Keychain, so this is a case the change did not finish fixing more than a new one.
Smallest fix: When reconcile gets Unknown, store the first unchecked seq in the database (a new named migration). When the Keychain reads again, treat a mismatch at or after that seq as `check`, not `break`, then clear it. A writer of the database could set the mark, but could already get `check` by cutting rows.

### The Hover row is written after the last checks and before the input, so input can follow a stale check (yes, low)
Where: crates/local-brain-server/src/crew/hover/gate.rs:626-643 (and :561-566 for scroll); hover.rs:205-218; crew-core/src/store.rs transaction -> actions::ended; hover/src-rust/src/platform/macos.rs:1083-1096
Why: Order confirmed: steady, same, may_press, clipboard comparison, acted(), dispatch. acted() is store.write (BEGIN IMMEDIATE, up to 8 s wait), then ended(), which takes the KEYCHAIN mutex, reads the Keychain synchronously and runs a second immediate transaction. dispatch() rechecks only lock.live and check_hit on the target rectangle, not focus, field values or clipboard. Stop or pause is still honoured. Normally milliseconds; it takes a busy database or a slow Keychain to widen. Introduced by this change.
Smallest fix: Move the acted() call above the final `let now = self.steady(...)` in send(), and above the second steady() in the scroll branch, so every check runs after the write. The row then means 'about to', which its comment already implies.

### A scroll can go out with no row, and an approved app switch is never recorded (yes, low)
Where: crates/local-brain-server/src/crew/hover/gate.rs:561-567 (scroll), :505-511 (once), :747-759 (focus)
Why: once() puts ("scroll", pid) into `allowed` before the second steady() and before acted(). The reported disk or busy failure works, and there is an easier trigger: if that second steady() fails (window moved, outdated, stopped read), the next scroll has asks=false and is dispatched with no row and no question. focus() calls once("front") and never calls acted(). Only scrolling and bringing a window forward are affected. Recording is new in this change, so the gap is in the new code.
Smallest fix: Keep a separate 'recorded' set of (what, pid), filled only after acted() succeeds, and call acted() while the pair is not in it, for both scroll and front.

### A stale Keychain item wins over a newer sealed file (partly, low)
Where: crates/crew-core/src/actions.rs:164-175 (one_copy ignores delete failure), :177-182 (kept prefers the item); crates/guard/src/secrets.rs delete_secret
Why: The code does this: delete_secret drops its error and kept() returns the item without looking at the file. But it needs the Keychain write AND delete to fail while a later or earlier read succeeds (access rules that allow read only, or a lock landing between calls), which is unusual. If it happens, rows can be cut back to the old anchor unnoticed, or a prune makes a false `break` (the new `first` goes to the file and the old one is read back). It was not made by this change: the old kept() also preferred the item and the old keep() never deleted it at all. This change narrowed it.
Smallest fix: In one_copy, after delete_secret, require keychain_item(account) to be Ok(None) and return an error otherwise. remove_old then stops before deleting rows. Preferring the file instead would let a replayed old sealed file override the item.

### The Keychain mutex covers one process only, so pruning can race the MCP process into a false break (yes, low)
Where: crates/crew-core/src/actions.rs:352, :389-391 (anchor read before BEGIN), :437-442 (anchor written after COMMIT), :537-558 (remove_old, outside a transaction); apps/desktop/src-tauri/src/main.rs:7
Why: MCP runs as a separate process (`mercury mcp`) and reaches reconcile through outside -> append_at -> ended. remove_old runs in autocommit: it saves the new anchor.first, then deletes. A reader holding the old anchor that begins after the delete sees first > anchor.first and writes `break`. There is a second ordering the report missed: the MCP process reads tip() after its COMMIT and writes it after the app's prune saved the new first, which restores the old `first` and gives the same false `break` later. The windows are milliseconds and need a prune to coincide with an MCP write, so it is rare. New with this change's `break` logic around anchor.first as written here.
Smallest fix: Take an exclusive file lock beside the database (std File::lock) for the whole of reconcile and remove_old, next to the in-process mutex. Re-reading the anchor before writing `break` would not cover the second ordering.
