# two-people

## use

```json
{
 "findings": [
  {
   "title": "Settings, This server, 'Sign out' deletes the person's password, while the dialog says they can sign in again with it",
   "severity": "blocks",
   "steps": "Ana: Settings > This server > Sign out on Ben, confirm. Repeated on Cem with the same result. Then sign in as Ben with his old password.",
   "expected": "As the dialog says: 'Every device of theirs loses access. They can sign in again with their password.'",
   "seen": "Both rows change to 'Not joined yet' and offer only New link. The server database shows no password hash for either, and Ben's sign-in is refused with 'That email and password don't match.' The owner is told the opposite, so nobody makes a new link and the colleague is locked out.",
   "picture": "$SCRATCH/use/two-people-ana/shots/a68.png and a69.png",
   "where": "apps/desktop/src/shell/server-people.js:49 (the sentence); crates/crew-core/src/sign_in.rs end_sessions, about lines 668-702, blanks the password on purpose (SERVER.md:113, lost device)",
   "repair": "Say what happens ('Sign out everywhere: their devices, AI tool keys and password stop working. Make them a new link.') and open the new-link dialog right after. Test: after POST /api/door/people/sign-out the old password gets 401, and a shell test that the dialog names the new link."
  },
  {
   "title": "Hire an agent on a server shows a raw code error to the owner",
   "severity": "wrong",
   "steps": "Ana: Agents > Hire an agent > describe a job > Draft. Then change 'Who can use it'. Seen in three separate drafts, in two fresh companies.",
   "expected": "The draft form with no error.",
   "seen": "A red box reads 'Cannot read properties of null (reading 'closest')'. It comes back on every change of 'Who can use it'. The rest of the editor's set-up after this line is skipped too. Hiring still succeeds.",
   "picture": "$SCRATCH/use/two-people-ana/shots/a04.png",
   "where": "apps/desktop/src/shell/editor.js:108-113 (privateOnly: there is no 'Mac' tool checkbox on a server, so box is null at line 111)",
   "repair": "if(!scope||!box)return. Test: render the hire form for an admin with offered('computer') false, switch the scope, expect no error."
  },
  {
   "title": "A file shared with everyone can never be taken back, only deleted",
   "severity": "wrong",
   "steps": "Ana: upload a CSV with 'Who can see this?' = Everyone, then open the file and look for a way back to Just me.",
   "expected": "The same audience control as on a page, so a wrongly shared file can be made private again.",
   "seen": "The preview shows only a label for who sees it. Ben keeps seeing and opening the file. The only way out is deleting it.",
   "picture": "$SCRATCH/use/two-people-ana/shots/a29.png",
   "where": "apps/desktop/src/shell/preview.js:47 (control only for pages); crates/crew-core/src/library.rs share(), about line 212 ('Only personal and workspace pages can be shared here.')",
   "repair": "Let share() accept files and show the same button. Test: upload to workspace, set private, the other member gets 'unavailable'."
  },
  {
   "title": "Knowledge added to the Brain is visible to the workspace by default and cannot be restricted afterwards",
   "severity": "wrong",
   "steps": "Ana: Brain > add knowledge, leave 'Who can use this?' as it stands, save, then open the item and try to limit it.",
   "expected": "A way to set it to Only me or a team. New pages and files start as 'Just me', so this should too.",
   "seen": "It is saved as 'Visible to your workspace' (the default) and the item offers no way back. Only items saved as private first can be shared and then taken back.",
   "picture": "$SCRATCH/use/two-people-ana/shots/a32b.png",
   "where": "apps/desktop/src/shell/team-share.js:14 (shareable() returns false unless scope is private); apps/desktop/src/shell/add-knowledge.js:41 (default choice)",
   "repair": "Offer 'Only me' on the author's own workspace items and default the dialog to private. Test: a workspace item set to private disappears for the other member."
  },
  {
   "title": "A room task says Completed while its board card says 'Came back' and returns to the assignee",
   "severity": "wrong",
   "steps": "Ana assigns Ben a task in the shared room. Ben adds progress and completes it. Open the room board and Ben's Today.",
   "expected": "One state for the work, and a plain reason if a check sends it back.",
   "seen": "The task reads Completed. The board shows 'Came back 1' and Ben's 'Needs you' shows the checker's raw reply. The FAIL came from the pretend model, which never answers PASS, but any real FAIL leaves the same contradiction.",
   "picture": "$SCRATCH/use/two-people-ben/shots/b43.png",
   "where": "crates/crew-core/src/board.rs follow_task (line 490) sets 'checking' for a person's completed task; judge (327) and the verdict at about 564-574 send it back without reopening the task",
   "repair": "Reopen the task when the card comes back, or do not send a person's own completion to an agent check. Test: complete a task, answer the check with FAIL, expect task and card to agree."
  },
  {
   "title": "The company server offers Mac things and speaks as if it were a Mac or a second server",
   "severity": "wrong",
   "steps": "As a new member on the server, look at the alerts, Mind > Notes, the Welcome note and Mind > Enterprise. Notes and Welcome note were checked again in a fresh company.",
   "expected": "Nothing that needs a Mac, and words that fit a server you reach by browser.",
   "seen": "Alerts 'Bring in Apple Notes, Reminders or Obsidian' and 'Connect Gmail'; a smart folder 'Synced from this Mac'; the Welcome note says 'Any editor can open them' about files on the server; Enterprise says no department server is set up and to do it 'in Mercury on a Mac' while you are on the company server.",
   "picture": "$SCRATCH/use/two-people-ben/shots/b24.png, b21.png, b-enterprise.png",
   "where": "crates/workspace-core/src/alerts.rs:342-343; gateway.rs:331; seed.rs:13; apps/desktop/src/mercury/views/EnterpriseGatewayView.tsx:278-287",
   "repair": "Skip the two nudges and the mac-synced folder when serving, give the server its own Welcome text and hide Enterprise there. Test: a server account's alerts, folders and seed text contain no 'Mac' or 'Apple'."
  },
  {
   "title": "'Runs at once, for each person' accepts 9 and shows 9, although it is never more than 3",
   "severity": "annoying",
   "steps": "Ana: Settings > Models and keys > Change limits, type 9 under 'Runs at once, for each person', Save, leave the page and come back.",
   "expected": "The field refuses more than 3, or shows 3.",
   "seen": "Saved and shown as 9. The hint under the field says 'Never more than 3.' and the queue still applies 3.",
   "picture": "$SCRATCH/use/two-people-ana/shots/a92.png",
   "where": "apps/desktop/src/shell/server-limits.js:32 (no max on the field); crates/crew-core/src/queueing.rs:109 clamps silently",
   "repair": "max=3 on the field and reject a larger value in company_limits.rs. Test: saving 9 returns an error."
  },
  {
   "title": "When somebody is signed out or switched off during a run, their browser asks 'Leave site?' and can stay stuck",
   "severity": "annoying",
   "steps": "Ben starts a long run with 'Ask before quitting' on (the default). Ana signs him out (also seen when she switched him off). Press Cancel on Ben's prompt.",
   "expected": "Ben lands on the sign-in page with no question.",
   "seen": "The browser raises the leave-page prompt, because the run still counts as active. After Cancel it asks again, and the tab stopped answering the test driver until it was replaced. Seen with a headless browser.",
   "where": "apps/desktop/src/place.ts:63 toSignIn() redirects without telling the guard at apps/desktop/src/shell/settings.js:207",
   "repair": "Mark the session as ending before the redirect and have the beforeunload guard skip it. Test: a 401 with an active job does not call preventDefault."
  },
  {
   "title": "On a phone the page title is squeezed to about five letters",
   "severity": "annoying",
   "steps": "Ben, window 390x844: open a page named 'Ben Übergabe Checklist'. Measured twice.",
   "expected": "The title readable and editable, on its own line if needed.",
   "seen": "Only 'Ben Ü' shows. The field is 59px wide for 179px of text, crowded by Working file, Plain text and Undo.",
   "picture": "$SCRATCH/use/two-people-ben/shots/p-page.png",
   "where": "apps/desktop/src/shell/phone.css:13 (min-width:44px for all inputs beats .page-name{min-width:180px} in page-editor.css:3)",
   "repair": "In the phone rules add .page-bar .page-name{min-width:100%}. Test: at 390px the field is at least 180px wide."
  },
  {
   "title": "Devices lists every sign-in as 'Browser' and has no 'Sign out everywhere' for yourself",
   "severity": "annoying",
   "steps": "Ana: Settings > Devices, after several sign-ins.",
   "expected": "Entries you can tell apart, and one button for a lost laptop, as the AI tools page implies ('Signing you out everywhere ends your keys').",
   "seen": "Seven entries all called 'Browser', told apart only by time, each signed out one at a time. No button signs out everywhere. A member can only get near it by changing the password.",
   "picture": "$SCRATCH/use/two-people-ana/shots/a65.png",
   "where": "apps/desktop/src/shell/local-session.js, signedIn() and the server device list; only the owner has /api/door/people/sign-out (crates/local-brain-server/src/door/accounts.rs:42)",
   "repair": "Name each entry from the browser and system, and add 'Sign out everywhere else' on the server. Test: after it, other cookies and keys get 401."
  },
  {
   "title": "New room preselects your private Mercury, so adding a colleague leaves 'Create room' disabled",
   "severity": "annoying",
   "steps": "Agents > New room, type a name, tick a person.",
   "expected": "A shared room can be created straight away.",
   "seen": "'Create room' stays disabled until you find the private-agents note and press 'Take out' for Mercury, or untick it.",
   "picture": "$SCRATCH/use/two-people-ana/shots/a07.png",
   "where": "apps/desktop/src/shell/room-editor.js:9 (initial = [lead().id])",
   "repair": "When a person is ticked in a new room, untick the private lead and say so. Test: name plus one person enables Create."
  }
 ],
 "tried": [
  {
   "row": "S3",
   "what": "Server start, two signed-in windows, shared room with Ana, Ben and an agent, both writing at the same moment",
   "result": "works",
   "seen": "The room appeared live for Ben, both messages and both runs landed, streaming was visible to both."
  },
  {
   "row": "S3",
   "what": "Invite a new person (empty, existing and new address) and the one-time link",
   "result": "partly",
   "seen": "Empty and already-member addresses are refused clearly; a new address gets a link and shows 'Not joined yet'. Joining through the link was not tried."
  },
  {
   "row": "S3",
   "what": "Restart the server while both had a run going",
   "result": "works",
   "seen": "Windows said Offline, then both runs read 'The model connection was interrupted by restart. Review and retry.' with Retry. Nothing ran twice."
  },
  {
   "row": "S5",
   "what": "Private things of each, searched by the other (Cmd+K, direct address, agent search_brain and list_files, mind graph)",
   "result": "works",
   "seen": "Ana's private page and Ben's private note were not found by the other in any of these ways. Ben's note is in his own notes folder."
  },
  {
   "row": "S5",
   "what": "Share a page with everyone and with a team, and take it back",
   "result": "works",
   "seen": "Ben saw it read-only and search found it; taking it back or removing him from the team ended access live."
  },
  {
   "row": "S5",
   "what": "File, Brain memory and meeting shared with everyone or a team, and taken back",
   "result": "partly",
   "seen": "Brain memory saved as private and meeting notes can be shared and taken back. A shared file and a memory saved for the workspace cannot (findings 3 and 4). Pages, files and meetings offer no 'one person'."
  },
  {
   "row": "S6",
   "what": "Runs per day limit, Stop all agents, Let agents work again, a schedule running with both pages closed",
   "result": "works",
   "seen": "The limit and the stop gave plain messages and ended Ben's running run; the one-time schedule ran at its minute with both windows on a blank page."
  },
  {
   "row": "S6",
   "what": "Per-person runs-at-once limit",
   "result": "partly",
   "seen": "Accepts 9 although capped at 3."
  },
  {
   "row": "S7",
   "what": "Switch Ben off during his run and on again",
   "result": "works",
   "seen": "The owner had to confirm with a password, Ben's run ended with 'Membership ended.', his note and history were there after switching on. The leave-page prompt is finding 8."
  },
  {
   "row": "S7",
   "what": "Sign a person out everywhere (This server)",
   "result": "fails",
   "seen": "Deletes the password although the dialog says otherwise."
  },
  {
   "row": "S7",
   "what": "Devices list and signing out one device",
   "result": "partly",
   "seen": "One device can be signed out; entries are indistinguishable."
  },
  {
   "row": "S7",
   "what": "Remove Ben from a workspace and hand over what he leaves",
   "result": "works",
   "seen": "The card listed his room and page, Ana took them over, the room history stayed and Ben's window lost the workspace at once."
  },
  {
   "row": "L6",
   "what": "Give Ben a seat for an agent, let it search for Ana's private page, take the seat away",
   "result": "works",
   "seen": "Refused clearly while the agent sat in a room; with the seat it answered 'No files' and 'I did not find this'; taking it back asked first and applied."
  },
  {
   "row": "L3",
   "what": "Rule 'Discounts up to 10%, Ben decides', Ben away and back",
   "result": "works",
   "seen": "Visible to both, the away date showed to Ana, 'I'm back' cleared it."
  },
  {
   "row": "S11",
   "what": "Make a read-only key and use it from a small script against /mcp (also covers R01 over HTTP)",
   "result": "works",
   "seen": "22 tools listed, company_search found the shared memory and not the private one or Ben's note; the page then showed last used and the read counts."
  },
  {
   "row": "H01",
   "what": "Room work: assign a task to a colleague, progress and completion",
   "result": "partly",
   "seen": "Visible to both; the board and task disagree after completion (finding 5). A lead splitting a job needs a real model."
  },
  {
   "row": "H05",
   "what": "One-time schedule written as a sentence, run by the clock",
   "result": "works",
   "seen": "Ran and showed 'Finished, Last completed'."
  },
  {
   "row": "H08",
   "what": "Needs you across both people",
   "result": "partly",
   "seen": "Assigned work appears there; a completed task can come back into it."
  },
  {
   "row": "Settings",
   "what": "Every Settings page as Ana and as Ben",
   "result": "works",
   "seen": "Ben has no Models and keys and no This server and is redirected from them. The wrong Mac wording found is outside Settings (finding 6)."
  },
  {
   "row": "Phone",
   "what": "Ben's room, Today, Artifacts, page, Devices, Brain, Connections, Tasks, Profile and Mercury chat at 390x844, plus a look at 900x700",
   "result": "partly",
   "seen": "No sideways overflow on any of them; the page title is squeezed. 900x700 was fine."
  },
  {
   "row": "Cleanup",
   "what": "Server and both browsers stopped with company-end.sh",
   "result": "works",
   "seen": "No process of mine left. The first company's data was moved, not deleted, to sec/two-people/first/ so a second company could be made after Ben lost his password."
  }
 ],
 "notTried": [
  "Password change: it means typing a password, which I do not do in this run.",
  "Joining through an invite or new link, and 'Get a code' for another device: both need a password or sign-in code typed. Only the making of the link was checked.",
  "Delete account, delete workspace, backup and restore, showing the backup key.",
  "AI tool keys with Can add or Can change, keys limited to a room, and whether 'Sign out everywhere' really ends a key.",
  "Room rules and their old versions, per-member room access, a schedule that needs approval (H02, H03, H06).",
  "Token limits and the all-people run limits.",
  "Anything needing a real model, real mail or online accounts, or a real phone."
 ],
 "ideas": [
  "After signing somebody out everywhere, show their new link straight away.",
  "One 'Who can see this' control (Just me, Team, Everyone, a person) on pages, files, meetings and Brain items, working in both directions.",
  "Name devices by browser and system in the Devices list."
 ]
}
```
