# mac-to-company

## use

```json
{
 "tried": [
  {
   "row": "-",
   "what": "Method: company server with Ana's and Ben's windows, plus Ana's own copy. A browser copy hides the company controls, so a helper in my own folder told that window it was the Mac app (companies ability only, no source change).",
   "result": "works",
   "seen": "Connect to a company, Send to, Notes in step, Move and Keep a copy then all showed and worked through the pages."
  },
  {
   "row": "C1",
   "what": "Code from Settings, Devices; connect with empty fields, a wrong code, then the real code typed lower case without dash and address without http",
   "result": "works",
   "seen": "Empty fields stay put; 'That code doesn't work...'; then 'Connected to localhost:48780'. Disconnect removed the Mac from the server's device list."
  },
  {
   "row": "C2",
   "what": "Send a note with accents, emoji, a private line, a health line, a token, and one line unticked",
   "result": "works",
   "seen": "Company Original text held exactly the ticked lines; cut lines and the unticked line were absent; token showed as redacted."
  },
  {
   "row": "C2",
   "what": "Send a new version; then change both sides and send again; then a third version",
   "result": "partly",
   "seen": "Unticked line stayed unticked; 'both are kept' said; third version updated the Mac copy and left the server edit. The two copies have identical titles."
  },
  {
   "row": "C2",
   "what": "Take back the note after both sides had changed",
   "result": "partly",
   "seen": "'Removed from localhost:48780'. Both copies went, including the one edited on the server (seen once; the source does this on purpose)."
  },
  {
   "row": "C2",
   "what": "Send a meeting with transcript to Lab, Only you",
   "result": "works",
   "seen": "Arrived in Lab as 'Just me'; health lines gone. An empty '## Summary' heading stayed because its only line was cut."
  },
  {
   "row": "C2",
   "what": "Open Send again on an item already sent as Only you to Lab",
   "result": "fails",
   "seen": "Offers Studio and Everyone; sending made a second copy visible to everyone there (meeting and note)."
  },
  {
   "row": "C2",
   "what": "Send a Brain record (Business, Customers) and a page; send twice and double-click",
   "result": "partly",
   "seen": "Sent twice is one item. The Customers record landed in Business. The page arrived as 'Proposal Orbéo v1.md' in Text and code."
  },
  {
   "row": "C2",
   "what": "Send an agent on its own",
   "result": "not possible here",
   "seen": "No send control for an agent; only note, meeting, Brain item and file. An agent goes only with a workspace move."
  },
  {
   "row": "C2",
   "what": "Send while the server is stopped",
   "result": "works",
   "seen": "At once: 'Offline: localhost:48780 can't be reached.'"
  },
  {
   "row": "C5",
   "what": "Move a workspace with 2 agents, chats, a schedule, a record and a file",
   "result": "works",
   "seen": "On the server: workspace, both agents' chats, the file (Just me), the Customers record, schedule Paused. Here: writing refused with 'can only be read'."
  },
  {
   "row": "C5",
   "what": "Change it here again, add a record, move again",
   "result": "fails",
   "seen": "'The local database could not complete this request.' twice; server log: UNIQUE constraint failed: chart_changes.workspace."
  },
  {
   "row": "C6",
   "what": "First sync of 211 files: accents (NFC and NFD), emoji, folder in folder, 200 notes, txt, csv, png, empty file",
   "result": "works",
   "seen": "211 = 211, byte for byte, same name forms. Took about 50 s with no progress shown."
  },
  {
   "row": "C6",
   "what": "Change here, change there, change both, rename, delete here, delete there, restore from Trash",
   "result": "works",
   "seen": "All sides equal after Check now; my copy saved beside as '(from <computer name>, date)'; deletions went to the trash; Restore travelled back."
  },
  {
   "row": "C6",
   "what": "Lock a synced note",
   "result": "partly",
   "seen": "Travels as 'Locked xxxx.md' with no words. If it had been renamed earlier, the old words stay readable in the server's Trash."
  },
  {
   "row": "C6",
   "what": "Server stopped, edit and add files, start again",
   "result": "works",
   "seen": "Dialog said Offline; after restart 213 = 213, no difference."
  },
  {
   "row": "C6",
   "what": "Remove 60 of 213 files, answer Keep them; move the whole folder away and back",
   "result": "works",
   "seen": "Waited for a yes and listed them; all came back. Missing folder: 'nothing is changed or deleted', server kept 213."
  },
  {
   "row": "C6",
   "what": "Keep a note on this Mac, then edit it",
   "result": "works",
   "seen": "Server copy unchanged."
  },
  {
   "row": "C6",
   "what": "Capital-only renames (Plain.txt to plain.txt, Empty.md, data.csv) and a folder rename",
   "result": "partly",
   "seen": "Folder rename arrived (an empty old folder stays on the server). Capital-only renames never arrived, status 'In step'."
  },
  {
   "row": "C6",
   "what": "Restart own program during a 150-file first sync; then Stop keeping the folder",
   "result": "works",
   "seen": "Resumed by itself, 150 identical, no doubles. After Stop, later edits stayed here and nothing was deleted."
  },
  {
   "row": "C3",
   "what": "Keep a copy of the backups: wrong password, missing folder, wrong key, correct; as member Ben; Switch off",
   "result": "works",
   "seen": "Copied file is identical to the server's; each error said plainly; Ben: 'Only the owner of that server can keep a copy'; switching off kept the file."
  },
  {
   "row": "C1",
   "what": "Disconnect, connect again; connect the same Mac as Ben",
   "result": "partly",
   "seen": "Reconnect merged Clients with one conflict copy. Notes in step is silently switched off by Disconnect. Ana's Mac was signed out when Ben's code replaced it; her folder choice was not carried to Ben."
  },
  {
   "row": "C4",
   "what": "Company pages at 390x844 with touch emulation: chat, Today with Needs you, notes, tasks, meetings, Quick capture",
   "result": "partly",
   "seen": "Capture saved 'Saved, and searchable.' to Notes/Inbox. The notes Library is squeezed into a tiny scroll box."
  },
  {
   "row": "S11",
   "what": "Make a read-only key, use it over HTTP MCP, try to add a note, search for locked words, remove the key",
   "result": "works",
   "seen": "Search found notes and Studio knowledge; add_note did not exist; locked words not found; after Remove: 401 at once. Usage shown only after a page reload."
  }
 ],
 "findings": [
  {
   "title": "A workspace that was moved once cannot be moved to the company a second time",
   "severity": "blocks",
   "steps": "Own copy: workspace with Mercury plus one hired agent. Settings, Workspace, Move to <company>, Copy and move. Then 'Change it here again', add a Brain record, Move again, Copy and move.",
   "expected": "The server copy is brought up to date, as the source comments promise.",
   "seen": "502 and 'The local database could not complete this request.' (both tries). Server log: 'database: UNIQUE constraint failed: chart_changes.workspace'. The wording also says local when it is the server's database.",
   "where": "crates/crew-core/src/keep/moving.rs:387 (INSERT ... ON CONFLICT DO UPDATE) together with crates/crew-core/migrations/003_org.sql:21 (trigger chart_edit uses INSERT OR IGNORE, which SQLite overrides inside an upsert). Reproduced in a scratch sqlite3 database.",
   "repair": "In take_in, UPDATE the existing entry and INSERT only when no row changed (or change the triggers in a new migration to 'ON CONFLICT DO NOTHING'). Test: move, move back, move again with two agents."
  },
  {
   "title": "After locking a note that was renamed before, its words are still readable in the company server's Trash",
   "severity": "wrong",
   "steps": "Keep folder Clients in step. Put Clients/Salary talk.md with a secret sentence, Check now. Change its title to 'Talk with Marie', Save, Check now. Lock the note (passphrase), Check now. In the company window open Mind, Notes, Trash.",
   "expected": "Locked notes travel locked and no open copy of them is left on the server.",
   "seen": "Server Trash lists 'Salary talk' (Clients/Salary talk.md) with Restore; its file holds the secret sentence in the open. The Mac has no such copy. Seen with two notes (also 'Rename me').",
   "picture": "$SCRATCH/use/mac-to-company-ana/shots/server-trash.png",
   "where": "crates/workspace-core/src/sync.rs:34 (decide/plan treat a rename as a new file plus a deletion) and crates/local-brain-server/src/company_link/step.rs:211 (the old name is put into the server's trash).",
   "repair": "Apply a rename (same bytes, or same note id) as a move with no trash entry, and when a locked note arrives purge trash entries with its note id. Test: sync, rename, sync, lock, sync, then search every server file for the words."
  },
  {
   "title": "Sending something again offers 'Everyone' in the first workspace, even if it was sent as 'Only you' somewhere else",
   "severity": "wrong",
   "steps": "Open a meeting or note on the Mac, Send to <company>, choose Lab and Only you, Send. Press the same Send button again.",
   "expected": "The earlier workspace, audience and parts are preselected, and the dialog says it was sent already.",
   "seen": "Workspace Studio, 'Everyone in that workspace', transcript off, no hint. Pressing Send made a second copy that everyone in Studio sees, while the private one stays in Lab.",
   "picture": "$SCRATCH/use/mac-to-company-own/shots/resend-default.png",
   "where": "apps/desktop/src/shell/company-send.js:35 (share=asked.share||'workspace'; the button beside the item passes only kind, id, workspace).",
   "repair": "In send(), when no place is given, look the item up in company/sent and prefill place, share and parts, with a line 'Sent to Lab, only you'. Test: send private, reopen, expect Lab and Only you."
  },
  {
   "title": "Everything sent to the company is filed under Business, also a customer record or a meeting",
   "severity": "wrong",
   "steps": "Own copy: Brain, Customers, add a memory under 'Who we target', open it, Send to <company>. On the company: Brain, Business and Brain, Customers.",
   "expected": "It arrives under Customers; a meeting or note is not presented as what the company sells.",
   "seen": "It is under Business ('What Studio sells... Agents read it before they write anything about you'); Customers says 'Nothing saved yet'. Notes and meetings land there too.",
   "picture": "$SCRATCH/use/mac-to-company-ana/shots/business-area.png",
   "where": "crates/crew-core/src/sent.rs:161 (area: \"Business\".into()).",
   "repair": "Send the record's area and section with a Brain item and use them on the server; let the person pick the area for notes and meetings. Test: a Customers record arrives in Customers."
  },
  {
   "title": "A rename that changes only capital letters never reaches the other side, and the folder says it is in step",
   "severity": "wrong",
   "steps": "In a folder kept in step rename Plain.txt to plain.txt (also Empty.md to EMPTY.md), Check now twice, compare both folders.",
   "expected": "Same names on both sides.",
   "seen": "Mac: plain.txt, EMPTY.md, Data.csv. Server: Plain.txt, Empty.md, data.csv. 'In step since ...', also after stop, reconnect and keep again.",
   "where": "crates/workspace-core/src/sync.rs:71 (paths matched by a case-folded key) and :34 (decide compares content only, never the spelling).",
   "repair": "When the key matches but the spelling differs from the last agreed one, rename on the other side. Test: capital-only rename in both directions."
  },
  {
   "title": "Disconnect silently switches off Notes in step",
   "severity": "annoying",
   "steps": "Keep a folder in step. Settings, Workspace, Disconnect, confirm. Connect again with a new code, open Notes in step.",
   "expected": "The confirmation says folders stop being kept in step, or the choice comes back after reconnecting.",
   "seen": "The dialog speaks of the key, window storage and backups only. After reconnecting no folder is kept; edits made meanwhile would not travel until the person notices.",
   "picture": "$SCRATCH/use/mac-to-company-own/shots/disconnect-900.png",
   "where": "apps/desktop/src/shell/company-connect.js:103 (dialog text); crates/local-brain-server/src/company_link.rs disconnect handler calls forget_in_step (about line 407).",
   "repair": "Name the folders in the confirmation ('Clients will no longer be kept in step'). Test: disconnect with a kept folder shows its name."
  },
  {
   "title": "The first sync of a folder shows only a greyed button for a long time",
   "severity": "annoying",
   "steps": "Keep in step a folder with about 210 small notes and confirm.",
   "expected": "A count such as '81 of 211 sent', and the dialog can be closed.",
   "seen": "About 50 s (roughly 4 files a second) with the confirm dialog unchanged and 'Keep in step' greyed. 'Keep them' for 60 files also took over 20 s with the old text still shown.",
   "picture": "$SCRATCH/use/mac-to-company-own/shots/step-on.png",
   "where": "apps/desktop/src/shell/in-step.js:71-73 (the dialog waits for the whole round).",
   "repair": "Return at once, show the folder as 'Sending, N of M' and poll. Test: the dialog shows progress before the round ends."
  },
  {
   "title": "When both versions are kept, the company shows two items with the same title and date",
   "severity": "annoying",
   "steps": "Send a note, edit it in the company Brain, change it on the Mac, Send the new version. Open Brain, Business on the company.",
   "expected": "One is marked, for example 'from your Mac, newer' and 'edited here'.",
   "seen": "Two identical rows 'Comité Orbéo - décisions, December 24'; only opening both tells them apart. A later Take back removes both, the server edit too, and the dialog does not say so.",
   "picture": "$SCRATCH/use/mac-to-company-ana/shots/both-kept.png",
   "where": "crates/crew-core/src/sent.rs:120-156 (the older record is kept with its title unchanged).",
   "repair": "Label the kept version ('(edited here)') and have Take back say when an edited copy will go too. Test: titles differ after 'both'."
  },
  {
   "title": "A moved workspace looks completely normal until you try to type",
   "severity": "annoying",
   "steps": "Move a workspace to the company, then open its Agents page and the workspace switcher.",
   "expected": "A line 'Moved to <company>, read only' and a mark in the switcher, with a way to open it there.",
   "seen": "Same composer, same buttons, no mark. Only after sending a message comes the notice 'can only be read here'. Only Settings, Workspace says it moved.",
   "picture": "$SCRATCH/use/mac-to-company-own/shots/moved-switch.png",
   "where": "The moved flag is drawn only in apps/desktop/src/shell/company-send.js sendingSettings().",
   "repair": "Show a banner over a moved workspace and disable the composer. Test: moved workspace renders the banner."
  },
  {
   "title": "After Disconnect or Connect, the list 'Sent from this Mac' keeps the old buttons until the page is reloaded",
   "severity": "cosmetic",
   "steps": "With Settings, Workspace open, Disconnect. Press 'Take back' on a listed item and confirm. (Also: connect while on the page.)",
   "expected": "The list updates with the connection.",
   "seen": "After disconnect the Take back buttons stay; confirming gives 'This connection no longer exists.'. After connecting, the buttons are missing until reload.",
   "picture": "$SCRATCH/use/mac-to-company-own/shots/takeback-404.png",
   "where": "apps/desktop/src/shell/company-connect.js:99-114 and connect(): call list() but never reload `sent` in company-send.js.",
   "repair": "Fire mercury:companies after connect and disconnect and reload sent/moved on it. Test: after disconnect no Take back button."
  },
  {
   "title": "On the phone the notes Library is squeezed so that Locked, Trash and folders are hidden",
   "severity": "cosmetic",
   "steps": "Company pages at 390x844, Mind, Notes.",
   "expected": "Folders and Trash are visible or behind an obvious menu.",
   "seen": "Only 'All notes' and 'Pinned' show; the rest is inside a 166 px box that scrolls (630 px of content), with no sign that it does. The note list is a similar small box.",
   "picture": "$SCRATCH/use/mac-to-company-ana/shots/phone-notes.png",
   "where": "aside.apple-pane-folders in the notes three-pane layout (narrow-width CSS).",
   "repair": "At narrow width collapse the Library into a folder picker. Test: Trash is visible at 390 px."
  },
  {
   "title": "The Refresh button on AI apps does not update when a key was last used",
   "severity": "cosmetic",
   "steps": "Connections, AI apps, Add a tool, use the key from outside, press Refresh.",
   "expected": "'Last used' and the read count update.",
   "seen": "Stayed 'Never used' (and later the old time) after Refresh; a page reload showed 'Read in the last 7 days: 3 searches'.",
   "picture": "$SCRATCH/use/mac-to-company-ana/shots/key-list.png",
   "where": "The Connections view's Refresh reloads accounts only (#mind/connections/mcp).",
   "repair": "Refresh the key list too. Test: Refresh calls the keys endpoint."
  },
  {
   "title": "The move dialog says to send tasks one by one, but a task cannot be sent",
   "severity": "cosmetic",
   "steps": "Settings, Workspace, Move; read 'Stays on this Mac'. Then look for Send on a task.",
   "expected": "The sentence names only what can be sent.",
   "seen": "'Notes, tasks and meetings in your notes folder: send them one by one'. Sending exists for note, meeting, Brain item and file only.",
   "where": "crates/crew-core/src/keep/moving.rs:203; Kind in crates/local-brain-server/src/company_link/sending.rs.",
   "repair": "Say 'notes and meetings can be sent one by one; tasks stay'."
  }
 ],
 "ideas": [
  "Make every send remember and show where an item already is (workspace, who sees it, which parts), on the item itself, so nothing private is widened by habit.",
  "Give Notes in step a plain status line on the main screen (in step, sending N of M, offline, waiting for you, switched off), so a busy person need not open Settings to know whether their notes travelled.",
  "Before a Move, Lock or Disconnect, say in one sentence what will exist where afterwards, including trash copies and folders that stop syncing."
 ],
 "notTried": [
  "The real Mac app: the company's own window and its narrow rights, Keychain storage, notifications, the icon number, the folder picker, wrong certificate and redirect refusal.",
  "A second Mac syncing the same folder; only one Mac plus the server.",
  "Attachments inside synced notes, unlocking a travelled locked note on the server, and renames made on the server side.",
  "The daily run of the backup copy over more than one day, a cut-off download, a full disk, and restoring a server from the copied file.",
  "Sending an uploaded binary file such as a PDF or Word document (only text pages), and taking back a meeting or a file.",
  "Breaking off a workspace move half way; schedules on the server after the move beyond 'Paused'.",
  "Phone: answering a yes or no in Needs you, taking a photo, search and Ask, light theme.",
  "AI tool keys with 'Can add' or 'Can change', and keys limited to rooms."
 ]
}
```
