# Connecting: your Mac, your phone, your team

Once a server runs (see [SERVER.md](SERVER.md)), these make it useful from everywhere. The rule: a workspace has one home, so nothing is ever mixed. What moves between Mac and server moves because the person said so.

## How it feels

1. On the Mac: the workspace switcher shows "This Mac" and "Connect to a company". You enter the address and a short code from the server's page. That is all.
2. The company workspace opens in a window of its own. It is the same Mercury, delivered by the server, so window and server always fit together.
3. Beside a note, a meeting or a Brain item on your Mac there is "Send to <company>". It shows the exact text that will leave, and you can cut lines. A file that goes whole (such as a Word file) cannot be cut: it shows what could be read in it and says what was not checked.
4. On the phone you open the same address in the browser and add it to the home screen.
5. Without network your Mac works as before. The company window says "Offline" and takes nothing, so nothing gets lost in between.

## Tickets

### C1 The Mac opens the company workspace (M)
- **Do:** connect with address and code; the key is kept in the Keychain together with the address and is never sent to another one; the code is made on a device that is signed in (Settings, Devices, Connect a Mac), works once and for ten minutes; a window for that one address with its own narrow rights: notifications, opening a link in the browser, the number on the icon, nothing else. The program hands the key over once and gets a cookie for that window; the key is never in an address and the page cannot read it. Program, files, screen, microphone and the local server are out of reach for that window. Too old or too new: one sentence that says which side to update. Disconnect removes the key, signs the device out and clears what the window stored.
- **Files:** `src-tauri/src/{server,windows,lib}.rs`, new `capabilities/company.json`, `local-brain-server/src/company_link.rs` (after the example of `enterprise.rs`), `shell/{shell,local-session}.js`.
- **Tests:** no command of the Mac app can be called from that window; a redirect to another address is refused; wrong certificate refused; a removed device is out at once.
- **Needs:** S3, S4, S7. **Lane:** `connect`.

### C2 Send to the company (M)
- **Do:** note, meeting (parts can be chosen, transcript off at first), Brain item, file. Preview, then send. Sent twice is one item. When it changes later, "Send the new version"; when the other side changed too, both are kept. "Take back" removes it from the server. The list of what left is in the record. The old "department server" screens lead here. Sent again, it starts with the place, the audience and the parts of last time and says where it is already. A Brain record keeps its area there; a note or meeting goes under Learnings. A whole file with a key or the name of a locked note anywhere inside (zip parts are unpacked) is refused. What an agent wrote from a note that is locked now takes a tick of its own.
- **Tests:** locked notes are never sent; private lines and keys are cut and shown as cut; a line that looks like it gives a password away starts unticked; no network: said at once, nothing is waiting in secret.
- **Needs:** C1, S5. **Lane:** `connect`.

### C3 Your Mac keeps the server's backup (S)
- **Do:** the owner switches it on; once a day the Mac fetches the newest encrypted archive, checks it, keeps seven in a folder the owner chooses, and says since when it is out of date.
- **Why:** a second place for backups without another account.
- **Tests:** cut-off download, full disk, wrong key; only the owner's device may fetch it. **Needs:** S10, C1. **Lane:** `connect`.

### C4 Mercury on the phone, in the browser (M)
- **Do:** the company pages work at 375 points: chats, Needs you with yes and no, search, Ask, quick capture with photo, tasks, today's meetings. Can be put on the home screen. No message on the locked phone in this version: that needs an Apple account or web push, which is a step of its own.
- **Tests:** each of these flows at phone size, by touch, light and dark. **Needs:** S3, S5. **Lane:** `phone`.

### C5 Move a workspace to the server (M)
- **Do:** choose a workspace on this Mac, see what goes along and what cannot (folders, own programs, plans, connections must be made again), copy it, compare the counts, then the old one becomes read-only here. Schedules arrive paused. The saved conversations of runs never go. What an agent wrote from a note that is locked now stays on the Mac and is named. What the person typed in chats and schedules goes as it is.
- **Tests:** broken off in the middle and started again gives no doubles; private items of agents stay private. **Needs:** S5, B4. **Lane:** `connect`.

### C6 Notes in step (L)
- **Do:** chosen folders are kept the same on several Macs and the server. Each file has an id and a version. Both sides changed: the server keeps its copy and yours is saved beside it with its date, nothing is overwritten. Deleting moves to the trash and can be brought back. A step that would delete more than 20 files and more than a quarter of a folder waits for a yes; deletions taken from the server count over 24 hours. A rename (same words, or the same note id), also one of capitals or accents only, travels as a rename and leaves no copy in a trash; a lock is no deletion. Locked notes travel locked, the password never. The server's word never destroys words that exist only on this Mac: where an open note would be replaced or removed by a locked one, nothing changes until the person says yes, in one question for all such notes (also for a real lock made by the person on another computer). Then the open copies of that note in the trash and in its history go. Replaced text stays 30 days in the history, and the last words written on this Mac are never pushed out of it by what arrived. "Keep on this Mac" for a folder or note.
- **Files:** new `workspace-core/src/sync.rs`, `door/sync.rs`, `local-brain-server/src/company_link.rs`.
- **Tests:** thousands of random edits, renames and deletes on two Macs with cut connections: in the end all sides are equal and no text is lost. A folder that is not there (a disk not plugged in) deletes nothing. Nobody should use this before that test runs green for a night.
- **Needs:** B1 (ids), S5, C1. **Lane:** `in-step`.
