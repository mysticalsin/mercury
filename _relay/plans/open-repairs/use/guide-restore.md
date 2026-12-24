# guide-restore

## use

```json
{
 "tried": [
  {
   "row": "setup",
   "what": "company.sh guide-restore 48820; headless Chrome failed inside the command sandbox, so browser starts and stopping my own processes ran outside it",
   "result": "works",
   "seen": "Ana, Ben and Cem on http://localhost:48820. No source or plan was read."
  },
  {
   "row": "-",
   "what": "Let the company live: a note each, shared room with messages, attached CSV, room task, page saved by an agent, a Brain memory, a hired agent, a schedule, a model server with a made-up key, an AI tool key, a Dana invite, a device code",
   "result": "partly",
   "seen": "All were there before the backup. Outside my area: New room with only Ben ticked keeps 'Create room' disabled with no reason given."
  },
  {
   "row": "README first hour 1",
   "what": "Settings, This server, Show the key once, Copy",
   "result": "works",
   "seen": "32-character key shown; clipboard held exactly that key."
  },
  {
   "row": "README first hour 2-5",
   "what": "Add a server with a key, Open next to 'Leaving the server', Invite, Get a code",
   "result": "works",
   "seen": "'Office model box, Working, ends in 7777'; a one-time link and a code appeared. No cloud key was added (no internet)."
  },
  {
   "row": "README first hour 6",
   "what": "Copy at home, with a fresh local Mercury standing in for the Mac",
   "result": "not possible here",
   "seen": "The browser copy has no 'Connect...' button: 'For this Mercury has to run on a server'. Its 'How' button does show this guide."
  },
  {
   "row": "README first hour 7",
   "what": "Phone, Add to Home Screen",
   "result": "not possible here",
   "seen": "No phone."
  },
  {
   "row": "what-to-do last backup",
   "what": "Back up now, Check now, Download",
   "result": "works",
   "seen": "'31 KB, 4 people, 4 notes, 6 chats, 1 file', check 'restored and counted'; .mercurybackup file downloaded."
  },
  {
   "row": "-",
   "what": "Changes after the backup: note, room message, Ben's new password, Cem switched off, AI tool key removed; then stopped the server for good",
   "result": "works",
   "seen": "Old data folder never opened again."
  },
  {
   "row": "what-to-do server gone",
   "what": "Empty server with a new secret key, owner link, Restore from a backup, file and key",
   "result": "works",
   "seen": "'Your backup is back: 4 people, 4 notes, 6 chats, 1 file', server started itself again, Ana signed in with her password."
  },
  {
   "row": "what-to-do step 5",
   "what": "Looked at chat, file, note, page, knowledge, room task, agent, schedule, Ben's note; messaged the agent",
   "result": "works",
   "seen": "All back and the agent answered; schedule 'Next run Dec 25 9:00 am', switched on; changes made after the backup are absent. Ana does not see Ben's note."
  },
  {
   "row": "saved model keys",
   "what": "Test of the saved key after restore under a new secret key, then repeated with a logging model server of my own",
   "result": "works",
   "seen": "'Working, Saved'; the logger received 'Bearer madeup-logger-key-4242' from the server with a different secret key. Restored servers needed MERCURY_INSIDE, as company.sh sets it, to reach the pretend model."
  },
  {
   "row": "AI tool key",
   "what": "Old AI tool key and the AI apps list after restore (new secret key, and again with the old one)",
   "result": "fails",
   "seen": "401 'This key is not known. Make one in Mercury.'; list empty on both."
  },
  {
   "row": "links and codes",
   "what": "Old Dana invite and old device code (before its expiry) on the restored server",
   "result": "works",
   "seen": "'This link has been used or has run out'; 'That code doesn't work'."
  },
  {
   "row": "wrong backup key",
   "what": "Wrong key in the browser and by command line",
   "result": "works",
   "seen": "'That recovery key does not open this backup.' Nothing restored."
  },
  {
   "row": "damaged file",
   "what": "One byte flipped (middle, start, end), cut in half, empty, a text file",
   "result": "works",
   "seen": "'This backup is damaged or was changed, so nothing was taken from it.' or 'This file is not a backup of a Mercury server, or it was cut off.'"
  },
  {
   "row": "newer file",
   "what": "Backup restored by two older server builds (b4fcd38 command line and browser, aaef4ad command line)",
   "result": "works",
   "seen": "Refused: 'This workspace was opened by a newer version of Mercury.' The older server stayed empty and usable."
  },
  {
   "row": "command line restore",
   "what": "The guide names no command; found 'restore' in the program's --help and used it with the server stopped",
   "result": "partly",
   "seen": "Restored the same counts; accepts the key in lower case without dashes; refuses while a server is running."
  },
  {
   "row": "backup now/list/verify",
   "what": "other-hosts.md commands on a restored server",
   "result": "works",
   "seen": "Backup made, listed, verified with the same counts."
  },
  {
   "row": "-",
   "what": "Old backup key against backups made by the restored servers (two different servers)",
   "result": "fails",
   "seen": "'That recovery key does not open this backup.' on both."
  }
 ],
 "findings": [
  {
   "title": "After I get everything back, the backup key in my password manager no longer opens any new backup, and nothing tells me.",
   "severity": "blocks",
   "steps": "1. Show the key once, keep it, Back up now, Download. 2. Restore that file on an empty server. 3. On the restored server press Back up now, Download (or `local-brain backup now --data DIR`). 4. Restore the new file with the key you kept.",
   "expected": "The kept key still opens the backups, or the restore page and the guide tell me to save the new one at once.",
   "seen": "'That recovery key does not open this backup.' Reproduced on two restored servers (one browser restore, one command line restore). This server shows 'Show the key once' again, with no warning. The restore success page says nothing. If this server is lost too, every backup since the restore is unreadable.",
   "picture": "$SCRATCH/use/guide-restore-2/shots/server2.png",
   "where": "docs/hosting/what-to-do.md:45-53 ('The server is gone' ends without the key). Code cause not read (blind test).",
   "repair": "Best: restore keeps the key that opened the file as the server's backup key. Otherwise the restore page and This server must force 'show and save the new key', and the guide gets step 6: 'The new server has a new backup key. Open Settings, This server, press Show the key once and save it next to the old one. The old key only opens the old backups.' Test: back up, restore, back up again, open the new file with the old key (or assert the warning is shown)."
  },
  {
   "title": "Restoring gives somebody I had switched off their access again, and the guide never tells me to check.",
   "severity": "wrong",
   "steps": "1. Back up. 2. This server, Switch off Cem. Ben changes his password. 3. Lose the server and restore the backup. 4. Sign in as Cem with his password; sign in as Ben with the new and then the old password.",
   "expected": "The guide warns that switch-offs, removals and password changes made after the backup are undone, and lists what to do again.",
   "seen": "Cem signs in (HTTP 200) and This server shows him as a normal person with 'Switch off'. Ben's new password gets 401 and the old one 200. Cem's sign-in was seen on both restored servers. The guide says only 'What happened after that backup is lost.'",
   "where": "docs/hosting/what-to-do.md:50 and :53",
   "repair": "Replace step 4 with: 'Sign in with the password you had when the backup was made. Then open Settings, This server, and switch off again everybody who left since that night. A password changed since then is back to the old one: change it again.' Better still, the restore page lists the people who can sign in and asks the owner to confirm. Test: switch a person off after a backup, restore, and assert the warning or the list appears."
  },
  {
   "title": "The guide says saved model keys are lost without the old secret key, but they come back and work under any new one.",
   "severity": "wrong",
   "steps": "1. Settings, Models and keys, Add a server with a key. 2. Back up. 3. Restore on an empty server started with a different MERCURY_SECRET_KEY. 4. Press Test on that entry and watch what the model server receives.",
   "expected": "As written: 'the keys of model providers and apps have to be entered again'.",
   "seen": "'Working, Saved, ends in 4242', and my logging server received 'Bearer madeup-logger-key-4242' from the restored server. So a backup file plus its key carries usable provider keys. Tested with 'Another server' keys only, not cloud providers or app sign-ins. 'The server is gone' also never says whether to put the old secret key into the new server, and 'the host still has it: look under Environment' contradicts the Fly page ('cannot be read again at Fly').",
   "where": "docs/hosting/what-to-do.md:61, README.md:33, other-hosts.md:13",
   "repair": "Decide which behaviour is meant and make both agree. If today's is meant: 'Saved model keys are inside the backup and come back with it, whatever secret key the new server has. Whoever has a backup and its key can use them: if either may have been seen, make new keys at your providers.' In step 1 of 'The server is gone' add: 'If you kept MERCURY_SECRET_KEY, set it on the new server before restoring.' only if something really needs it, and name that thing. Test: restore under a new secret and assert what happens to each kind of key."
  },
  {
   "title": "'Everything comes back as it was' is not true: AI tool keys, public pages and schedule web addresses do not.",
   "severity": "wrong",
   "steps": "1. Brain, Connect another AI, Open, Add a tool, Make the key. 2. Back up. 3. Restore on an empty server. 4. Use the key against /mcp and look at the AI apps list.",
   "expected": "The guide lists what has to be made again.",
   "seen": "401 'This key is not known. Make one in Mercury.' and an empty list on both restored servers. The restore page itself says 'Public pages and web addresses for schedules do not come back', which the guide never mentions, and nothing mentions AI tool keys.",
   "picture": "$SCRATCH/use/guide-restore-2/shots/restored.png",
   "where": "docs/hosting/README.md:59 and what-to-do.md:50",
   "repair": "'People, chats, files, notes, pages, agents and schedules come back. Not these, make them again: keys for AI tools (Settings, Connected agents, Manage AI tools), public page links, web addresses of schedules, invite links and codes.' Say the same on the restore page. Test: restore page and guide name AI tool keys."
  },
  {
   "title": "If I make the new server exactly like the first one, I end up with no way to restore.",
   "severity": "wrong",
   "steps": "1. 'Make a new, empty server the way you made the first one' means README steps 1-5, and step 5 says to press Join and Create workspace. 2. After Join, look for Restore (This server page).",
   "expected": "The guide says to stop before Join.",
   "seen": "Restore from a backup is only on the owner link page, next to Join. This server has no restore control (checked on the original and a restored server).",
   "picture": "$SCRATCH/use/guide-restore-2/shots/join.png",
   "where": "docs/hosting/what-to-do.md:47-48 with README.md:35",
   "repair": "'1. Make a new server with steps 1 to 4 of At a host, with a new empty disk. Do not press Join: on the owner page press Restore from a backup. If somebody already pressed Join, delete that server and make another.'"
  },
  {
   "title": "The guide gives no command for restoring, although the program has one.",
   "severity": "wrong",
   "steps": "Read all four pages for a command line restore; then run `local-brain restore --help`.",
   "expected": "Fly and own-machine users find the command next to backup now, list and verify.",
   "seen": "other-hosts.md lists admin and backup commands only. `restore --data <DIR> <FILE>` exists, asks 'Type the backup key and press Return:', needs the server stopped and MERCURY_SECRET_KEY set, and moves what was there to before-restore/. I only found it through --help. How to stop only the server but keep a shell at Fly or in Docker is also not said.",
   "where": "docs/hosting/other-hosts.md:36-45",
   "repair": "Add: 'Restore with the server stopped: `local-brain restore --data /data FILE`; it asks for the backup key. On your own machine: `docker compose stop mercury`, then `docker compose run --rm -v \"$PWD:/in\" mercury local-brain restore --data /data /in/FILE`, then `docker compose up -d`.' The Docker line is a proposal I could not run; try it before publishing."
  },
  {
   "title": "The log has no 'Open this link within one hour...' line for me to look for.",
   "severity": "annoying",
   "steps": "Start an empty server and read its whole output (the stand-in for the host's Logs page).",
   "expected": "The line the guide quotes.",
   "seen": "Only {\"address\":\"http://localhost:48824\",\"link\":\"http://localhost:48824/join#...\"}, with nothing about an hour or an owner. Same on every server started. A wrapper in the real container image might print the sentence; I could not check that.",
   "where": "docs/hosting/README.md:34 (also other-hosts.md:11 and :30)",
   "repair": "Print that sentence with the link when no owner exists, or change the guide to: 'Open Logs, find the line with \"link\": and open the address after it, which contains /join#.' Test: start an empty server and assert the quoted sentence is in its output."
  },
  {
   "title": "'Manage AI tools' is not under Settings, Connections, so I cannot remove a lost laptop's key where the guide sends me.",
   "severity": "wrong",
   "steps": "As owner open Settings, Connections and look for 'Manage AI tools'; then open Settings, Connected agents.",
   "expected": "'Manage AI tools' is where the guide says.",
   "seen": "Not on Connections (checked on two servers). It is on Settings, Connected agents, under 'Your AI apps'.",
   "picture": "$SCRATCH/use/guide-restore-2/shots/connections.png",
   "where": "docs/hosting/what-to-do.md:17",
   "repair": "'Remove that key too: Settings, Connected agents, Manage AI tools, Open, then Remove next to the tool.' Test: a check that each menu path named in docs/hosting exists."
  },
  {
   "title": "The first hour never has me take a backup, so without a Mac I can finish it holding nothing that contains my company.",
   "severity": "annoying",
   "steps": "Follow the seven steps of 'The first hour on a new server' and look at This server.",
   "expected": "The last step is Back up now, then Download or the copy on the Mac, then check the file is there.",
   "seen": "None of the seven steps says Back up now or Download. The only backup was the automatic one from the start (1 note, 0 files) until I pressed it myself. 'In the same place' for the copy at home does not name the place, or say what to do without a Mac.",
   "picture": "$SCRATCH/use/guide-restore-ana/shots/server.png",
   "where": "docs/hosting/README.md:39-47",
   "repair": "Add: '8. When your first things are in, open Settings, This server, press Back up now, then Download, and keep the file away from the server.' Step 6: 'On your Mac, in Settings, Workspace, under the connected company, switch on ...' with the real control name."
  },
  {
   "title": "The practice restore leaves a second copy of the company with its schedules switched on.",
   "severity": "annoying",
   "steps": "Make a schedule, back up, restore on a second server as 'Before real company data' says, open the agent's Schedules.",
   "expected": "The guide or the restore says to stop agents and schedules on the practice server, or they arrive paused.",
   "seen": "The schedule is on with 'Next run at Dec 25 9:00 am' on the restored server. I did not wait for it to fire. With the real server still running, the same work would run twice with the same saved keys. The guide says only 'Then delete the second server.'",
   "where": "docs/hosting/README.md:59 and what-to-do.md:68",
   "repair": "'On the practice server, first press Stop all agents (Settings, Models and keys) and switch each schedule off; delete the server the same day.' Better: a 'this is only a test' tick on the restore page that leaves schedules paused. Test: restore with that tick and assert no schedule is due."
  },
  {
   "title": "When a restore is refused, the guide has no word on what to do, and the newer-version message does not help.",
   "severity": "annoying",
   "steps": "Restore with a wrong key, a file with one byte changed, and a current backup on an older build.",
   "expected": "A short section: check the key, take an older file, update the server first.",
   "seen": "The refusals are correct and nothing is taken. But the guide says only 'You need the newest backup'. The older server says 'This workspace was opened by a newer version of Mercury' (about a file, HTTP 500, no next step). Errors say 'recovery key' while page and guide say 'backup key'. By command line a missing file is reported only after I typed the key.",
   "picture": "$SCRATCH/use/guide-restore-2/shots/newer.png",
   "where": "docs/hosting/what-to-do.md:43-53",
   "repair": "Add: 'Restore refused? Does not open: check the key, or a newer key was made after this file. Damaged or cut off: take the file from the day before. Newer version: deploy the latest version of Mercury on the new server, then restore.' Message: 'This backup was made by a newer version of Mercury. Update this server, then restore again.' Use 'backup key' everywhere."
  },
  {
   "title": "The guide does not say what happens to the address, my Macs and my phones when the new server is a different one.",
   "severity": "annoying",
   "steps": "Follow 'The server is gone' with a server at another address (here another port).",
   "expected": "One line on the domain, MERCURY_PUBLIC_URL, and what to connect again.",
   "seen": "I had to guess. The guide says only 'Then connect your Mac again'. A home screen icon, saved bookmarks and an own domain would still point at the old server. Not seen on a real host.",
   "where": "docs/hosting/what-to-do.md:47-51",
   "repair": "'The new server may have a new address. With your own domain, point it at the new service and set MERCURY_PUBLIC_URL. Then everybody connects their Mac again, adds the phone icon again, and you switch the copy of the backups on again.'"
  },
  {
   "title": "The guide and the device code window tell me two different ways to connect my Mac.",
   "severity": "cosmetic",
   "steps": "Settings, Devices, Get a code; compare the window's words with README step 5.",
   "expected": "The same path in both.",
   "seen": "Window: 'In Mercury on a Mac, choose Connect to a company in the list of workspaces'. Guide: 'On your Mac, open Settings, Workspace, press Connect...'. I could not check the Mac app, so both may exist.",
   "where": "docs/hosting/README.md:45",
   "repair": "'On your Mac, choose Connect to a company in the list of workspaces (or Settings, Workspace, Connect...)', keeping only the paths that exist in the Mac app."
  }
 ],
 "ideas": [
  "Make a restore keep the backup key that opened the file, or end it on a screen that does not let the owner continue until the new key is saved.",
  "End every restore with an owner checklist on one screen: who can sign in now (switch off again who left), schedules paused until confirmed, and what to make again (AI tool keys, public links, schedule addresses).",
  "Give the guide a one-page recovery sheet to print on day one: where the newest file is, which keys are kept, the exact steps for browser and command line, and what each refusal message means."
 ],
 "notTried": [
  "Render, Fly, Docker and a machine of my own: no account and no internet, so none of the host steps, Rollback or the own-domain steps.",
  "The Mac app: Connect..., the daily copy of backups, and whether that copy keeps older files.",
  "The phone, the one-hour expiry of the owner link, and a schedule actually firing after a restore.",
  "Cloud model provider keys and connected app sign-ins under a new secret key (only 'Another server' keys tested).",
  "'I lost the backup key' (Make a new key), 'I forgot my password', and switching off Only use models on this server.",
  "A meeting, and a personal task on the Tasks page (my click did not add one, so only the room task was checked).",
  "A backup dated later than the server clock: I read 'newer' as made by a newer version and used older builds.",
  "Cutting the connection or restarting the server in the middle of a restore."
 ]
}
```
