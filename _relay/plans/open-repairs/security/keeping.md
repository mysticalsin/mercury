# keeping

## 1. Any member can make every backup of the whole company impossible to restore by creating one very deep folder.

Verdict: confirmed, severity high

Who: 3, a normal member (also 7 or 8 wherever they can write that member's notes files). Needs only an account.

Proof: Ben: POST /api/step/folder {"folder":"<nested names of 'd', full disk path 1010 bytes>"} -> 200 {}. Ana: POST /api/admin/backup -> 200, problem "", missing []. Ana: POST /api/admin/backup/check -> 500 {"detail":"The file could not be written: File name too long (os error 63)"}. A new empty server on 47851: POST /api/door/restore with its real owner code, the right backup key and that file -> 500, same message, nothing restored. This Mac's path limit is 1024 bytes; on Linux (4096) the same follows from the code but was not run.

Where: crates/crew-core/src/keep/server.rs:369-389 (extract joins each path under check-*/opened or restore.next, which is longer than the source path) against :455-473 (the read-back after making a backup only checks the zip list and never unpacks). No length limit on the write: crates/local-brain-server/src/step_routes.rs:28, crates/workspace-core/src/sync/folder.rs:388.

Harm: From that night on, no backup of anybody can be restored, neither on this server nor on a new one. After a lost disk the company has nothing newer than the last good archive. Backups still report as made, the failed weekly check names no person or file, and the Mac copy (C3) passes too because it only checks the list.

Repair (first agent): In extract, a file that cannot be placed is skipped and listed, and the rest is restored; also refuse, at every write into a notes folder, a relative path that leaves no room for the longest staging prefix. Test: a member creates a path at the limit, then backup check and restore on a longer data path both succeed.

Second agent: Reproduced on keeping-v. Ben POST /api/step/folder (nested folders, full disk path 1010 bytes) -> 200. Ana POST /api/admin/backup -> 200, missing []. Ana POST /api/admin/backup/check -> 500 'File name too long (os error 63)'. An empty server with another secret on 47876, POST /api/door/restore with its owner code, the right key and that file -> 500 with the same message.

Code: extract (keep/server.rs:369-389) stages under a longer prefix (+28 bytes for check-*/opened, +13 for restore.next), and the read-back after making a backup (:455-473) only reads the zip. Nothing else stops it. Linux (PATH_MAX 4096) follows from the same arithmetic but was not run.

Limits on the harm: archives made before the folder still restore, and the last checked one is never pruned. The weekly check does show the failure (up to 7 days later), without naming the file.

Repair (second agent): Smaller than guarding every writer: in pack, leave out and list as lost any entry whose path relative to the data folder exceeds a fixed budget that leaves room for the staging prefixes and temp names. For archives already made, extract skips only 'name too long' and lists it. The counts==said check (server.rs, unpack) must then not count what was skipped, or a deep .md note still refuses the whole restore. Test: a member creates a path at the limit; backup, check and restore on a longer data path succeed and name what was left out. crates/crew-core/src/keep/server.rs:314-341 (pack) and :369-389 (extract); writer used: crates/local-brain-server/src/step_routes.rs:28, crates/workspace-core/src/sync/folder.rs:388

## 2. On a server, 'restore a database copy' (/api/backups/restore) brings back removed and switched-off people, their old sessions, passwords and AI keys.

Verdict: confirmed, severity medium

Who: The owner triggers it (for example to undo a mistake). Then 3, a person who was thrown out, 7, their AI key, or a thief of their old password or cookie gets back in.

Proof: On a copy of my box (port 47852): Cem signs in and makes an AI key; a restart makes the daily copy. Ana: people.remove Cem from Lab, /api/door/people/sign-out, /api/door/people/off -> Cem's cookie 401, password 401, AI key 401. Ana: GET /api/backups -> 200 ["...-daily.sqlite"]; POST /api/backups/restore {"database":"workspace","file":"...-daily.sqlite"} -> 200 {"restartNeeded":true}. After the next start: GET /api/session with Cem's OLD cookie -> 200; sign-in with the old password -> 200; he reads Lab -> 200; Ana's list shows him a member with disabled false; POST /mcp tools/list with his old key -> 200.

Where: crates/local-brain-server/src/crew/backups.rs:79-95, door/rules.rs:162-164, crates/crew-core/src/store.rs:258 (restore_planned puts the raw copy back). None of the steps of keep/server.rs ready() run: no session removal, no keys_ended, no delete_again.

Harm: Every cut-off since the copy is silently undone, and the removed person's browser is signed in again without doing anything. The plan's sentence 'A person who was deleted stays deleted after a restore' does not hold on this path (shown here for removal and switching off).

Repair (first agent): Make /api/backups, /restore and /cancel never() on a server, which has its own restore; or run the same ready() steps on the copy before it is used. Test: the sequence above ends in 401 for cookie, password and key.

Second agent: Reproduced. Cem made an AI key; a restart made the daily copy. Ana: people.remove, sign-out, off -> Cem's cookie, password and key all 401. GET /api/backups -> the daily copy; POST /api/backups/restore -> 200 {restartNeeded:true}. After the next start, the old cookie, the old password, reading Lab and POST /mcp all answered 200.

Severity lowered from high: the server window has no button for this (apps/desktop/src/shell/settings.js:199 shows backups only when offered('folderBackups'), false on a server; place.ts). The owner has to call the address by hand with a sign-in under ten minutes old. The route is listed on purpose in rules.rs:162-164, but the result contradicts SERVER.md:136. Deleted accounts do not come back this way, because account deletion removes these copies (backup.rs forget).

Repair (second agent): Make /api/backups, /api/backups/restore and /api/backups/cancel never() in the server's rule table. No server screen uses them, and the Mac door is separate. Update the address list in local-brain-server/tests/rules.rs if it expects them. Test: a server answers 404 to all three. crates/local-brain-server/src/door/rules.rs:162-164, crates/local-brain-server/src/crew/backups.rs:79-95, crates/crew-core/src/store.rs:258

## 3. A server restore re-applies 'switched off' and 'removed' by a shortcut, so the person's schedules run again, their private things are never purged, and colleagues lose shared rooms.

Verdict: confirmed, severity medium

Who: 3, a person who was switched off or removed after the backup was made; the owner only has to restore.

Proof: Switched off: Cem makes a once-only schedule; backup; Ana POST /api/door/people/off -> schedule enabled=0; `local-brain restore` of that backup -> account disabled=1 but schedule enabled=1 and departures is empty; at the due time a job owned by Cem was created and run (it ended 'failed' on the model's side). Removed: Cem owns a room shared with Ana, Ana has a page in it; backup; people.remove gives Ana the room; restore -> Ana's GET /api/w/{Lab} shows rooms [] and pages [], the database has the room owned by non-member Cem with shared=0 and members [], Ana's page is still inside it, departures count 0.

Where: crates/crew-core/src/keep/server.rs:688-700 ('member' calls only workspaces::remove_member) and :701-703 ('off' only sets disabled=1), instead of handover::remove (handover.rs:213) and handover::switched_off (handover.rs:287).

Harm: Work runs in the name of a switched-off person with the company's models (and whatever connected apps come back with them). The promised deletion after 30 days never happens. Shared rooms and what others wrote in them vanish for everybody else.

Repair (first agent): In delete_again call handover::remove (acting as the owner, who takes over) for 'member' and handover::switched_off for 'off'. Test: after a restore the schedule is off, a departures row exists and the shared room is still the taker's.

Second agent: Reproduced with one backup and `local-brain restore`. Switched off (Ben): afterwards disabled=1, schedule enabled=1, departures empty; after start a job owned by Ben was created by that schedule at its due time (it failed only because my box has no chat model). Removed (Cem, owner of a room shared with Ana, holding Ana's page): before restore Ana saw room and page; after restore she saw neither. The room was owned by non-member Cem, scope private, shared=0, members [], and departures was empty.

One correction: connected apps of a switched-off person are disconnected again at start (door/mod.rs end_apps), so that aside is wrong. Severity lowered from high: it needs an owner restore, and nobody gains access. Switching the person off again repairs the 'off' half, but nothing says so.

Repair (second agent): As proposed: in delete_again call handover::remove (ctx of the workspace owner after hand_over) for 'member' and handover::switched_off for 'off', passing the recorded time so the 30 days are not restarted. Test: after restore the schedule is off, a departures row exists, and the shared room and page belong to the taker. crates/crew-core/src/keep/server.rs:688-703 against crates/crew-core/src/handover.rs:213 and :287

## 4. Deleting an account leaves the person's whole notes folder on the server, and every later backup still contains it.

Verdict: confirmed, severity medium

Who: 9 (somebody with the data disk), and the server owner, who can open any backup with the backup key.

Proof: Ben writes Projects/hello.md with a marker (PUT /api/step/file -> 200). POST /api/account/removal -> 200 {"deleted":true}; signing in -> 401. data/people/<Ben's id>/notes/Projects/hello.md is still there with the marker. A backup made afterwards counts notes 3 (two are Ben's); restoring it said 'Left out because it was deleted since: 2'. After that restore, data/before-restore/<time>/people/<Ben's id>/ still held his files.

Where: crates/crew-core/src/account_removal.rs:347 and crates/local-brain-server/src/crew/people.rs:104-130 never remove data/people/<instance>; keep/server.rs:314 packs every folder under people/, account or not; keep/server.rs:864-869 keeps before-restore/ until the next restore.

Harm: Private notes, tasks, meetings and attachments of a deleted person stay readable and are copied again every night, without end.

Repair (first agent): On a server, remove people/<instance> (and that person's state folder) after the deletion commits, through the same note-and-retry as forget_later; pack only folders whose account exists; clear before-restore/ on account deletion. Test: after removal the folder is gone and the next backup's counts exclude it.

Second agent: Reproduced. Ben PUT /api/step/file with a marker; POST /api/account/removal -> {deleted:true}; sign-in 401; no account row. data/people/<Ben>/notes/Projects/hello.md was still there with the marker. A backup made afterwards counted notes 4 (two Ana's, two Ben's). Restore said 'Left out because it was deleted since: 2', and before-restore/<time>/people/<Ben>/ still held the marker file.

No plan sentence says notes stay, and the window's text promises that the account's private work is deleted.

Repair (second agent): On a server only (on a Mac the notes folder is the person's own), remove data/people/<instance> and that person's state after commit, using the forget_later note-and-retry; pack only folders whose account exists. In before-restore/, the old database also holds their rows, so either clear the whole folder (what forget() does with old copies on the Mac) or say that it stays. Note that clearing it lets any member remove the owner's pre-restore safety copy. crates/local-brain-server/src/crew/people.rs:104-130; crates/crew-core/src/account_removal.rs remove; crates/crew-core/src/keep/server.rs:314 (pack) and :864-869 (before-restore)

## 5. A restore brings back passwords that were revoked by 'Sign out everywhere'.

Verdict: confirmed, severity medium

Who: Somebody who knows a person's old password (the reason it was revoked), after the owner restores an older backup.

Proof: Backup; Ana POST /api/door/people/sign-out {"address":Cem} -> 200; Cem's old password -> 401. `local-brain restore` of the earlier backup, start the server; sign-in with the same old password -> 200.

Where: crates/crew-core/src/keep/server.rs:783-792 deletes sessions and links and ends AI keys, but leaves password hashes as the backup has them.

Harm: The thief signs in as that person again and can make new sessions and keys. Nobody is told that old passwords are valid again.

Repair (first agent): When the data folder still has a readable database, carry its current credentials over for accounts that exist in both; otherwise clear passwords other than the owner's and issue new links, or at least say so in the restore message. Test: revoke, restore, old password gets 401.

Second agent: Reproduced. Cem's password 200; backup; Ana POST /api/door/people/sign-out -> Cem's old password 401; `local-brain restore` of that backup and start -> the same old password 200. Code: sign_in.rs end_sessions clears method, hash and salt for one person (SERVER.md:113 promises a new password), and keep/server.rs:783-792 removes sessions, links and AI keys but leaves the hashes as archived. The same applies to a password the person changed after the backup (follows from the code).

Repair (second agent): When the data folder still has a readable database, copy the current method, rounds, salt and hash over the restored ones for accounts present in both. On a new server there is nothing to compare, so say in the restore result that old passwords are valid again. Clearing everybody's password there would get in the way of disaster recovery. Test: revoke, restore, old password 401. crates/crew-core/src/keep/server.rs:783-797

## 6. A backup, check or restore that is cut off leaves unsealed work folders with the database and all notes, and nothing ever removes them.

Verdict: confirmed, severity low

Who: 9, after a deploy, crash or power loss in the middle of a backup.

Proof: `local-brain backup now` stopped with SIGTERM while packing: backups/work-XXXX/workspace.sqlite (733 KB) and backups/work-XXXX/zip (the plain archive with all notes) remained. A later backup succeeded and both files were still there.

Where: crates/crew-core/src/keep/server.rs:458, :536, :729 (temporary folders that are removed only on a normal return); no clean-up at start.

Harm: Full plain copies pile up inside backups/, which people take to hold only encrypted archives. They keep things deleted since, and they use disk space that later backups need.

Repair (first agent): At start, and under the backup lock, remove backups/work-*, check-*, restore-*, .upload and *.partial. Test: plant a work folder, start the server, it is gone.

Second agent: Reproduced: `local-brain backup now` got SIGTERM while packing and left backups/work-ULjYjj/workspace.sqlite (733 KB, plain SQLite) and work-ULjYjj/zip (plain zip). A later successful backup and a server start left both in place. The parent folder is owner-only, and the live data beside it is plain too, so the extra harm is stale copies (deleted things persist) and disk space. check-* and restore-* are the same TempDir pattern (read, not run). restore.next is already cleared at the next start by apply.

Repair (second agent): As proposed: under the backup lock, at server start, remove backups/work-*, check-*, restore-* and *.partial. Remove backups/.upload only at server start, since the door's upload does not take that lock. crates/crew-core/src/keep/server.rs:458, :536, :729

## 7. Restoring onto a new server brings back people deleted or switched off after the backup, because the list of deletions lives only on the old disk.

Verdict: not judged yet, severity note

Who: 3, a person removed after the backup was made, when the owner restores onto a new machine (for example from the Mac copy).

Proof: By reading: keep/server.rs:778 takes gone(data) from the folder being restored into; on a new server there is no database and no backups/deletions.json. The deletion list inside the archive is only as new as the archive.

Where: crates/crew-core/src/keep/server.rs:571-578, :596-640, :778.

Harm: Up to a day of removals (more with an older archive) is undone in the main disaster case. The plan sentence 'A person who was deleted stays deleted after a restore' is only true on the same disk.

Repair (first agent): Say this in the guide and in the restore answer and ask the owner to check the people list; or let the Mac copy also fetch the sealed deletion list and apply it on restore.

Second agent: 

Repair (second agent):  

## Also: A server restore brings back connected apps of a deleted account, and apps a person had disconnected, with their sealed sign-ins.

Severity medium, shown: True

Who: The owner triggers it by restoring an older backup. Affects anyone who deleted their account or disconnected an app since that backup (a pasted key or unrevoked token is usable again).

Proof: I planted two connection records in data/.rain/connections (a real app needs the internet): one for Ana, one for Cem. Both were listed by GET /api/connections. Backup. Ana POST /api/connections/plantedana1/disconnect -> 200; Cem deleted his account -> {deleted:true}; the folder was empty. `local-brain restore` of the backup -> both files were back although Cem has no account row, and after start Ana's list showed the disconnected app again. That the sealed secret comes back usable is read, not run: .rain/*.json is resealed with the server key in keep/server.rs ready().

Where: crates/crew-core/src/keep/server.rs:670-712 (delete_again handles no connections) and :729-810 (ready); records at crates/app-directory/src/connections.rs:1568; the live deletion removes them only through hub.disconnect_all in crates/local-brain-server/src/crew/people.rs:127

Harm: A deleted person's access tokens to outside services are on the server again, with no account left that could list or remove them; SERVER.md:136 says deleted stays deleted. An app a person took away is connected again without their knowing.

Repair: In ready(), after delete_again, remove from the staged .rain/connections every record whose owner has no account. For disconnects, add them to the list of deletions (or drop restored records that the current server no longer has). Test: disconnect and delete after a backup, restore, neither record is there.
