# guide-first

## use

```json
{
 "tried": [
  {
   "row": "README Render 1-2",
   "what": "New, Blueprint, Blueprint Path, Deploy Blueprint",
   "result": "not possible here",
   "seen": "No Render account. Ran the given server command instead. It answered on :48800. The sentences read clearly, but no button could be checked."
  },
  {
   "row": "README Render 3",
   "what": "Copy MERCURY_SECRET_KEY from Environment",
   "result": "not possible here",
   "seen": "I made the key with openssl, as the task said."
  },
  {
   "row": "README Render 4",
   "what": "Find the owner-link sentence in Logs, open the link, restart for a new link",
   "result": "partly",
   "seen": "The log held only {\"address\":…,\"link\":…}, never the sentence. Same after a restart and on two other new servers. The link worked, and a restart wrote a new one."
  },
  {
   "row": "README Render 5",
   "what": "Email, name, password, Join, Create workspace",
   "result": "works",
   "seen": "Owner made. The button reads 'Create a workspace', then a name window with 'Create workspace', then a 7-step setup I had to skip."
  },
  {
   "row": "README first hour 1",
   "what": "This server, Show the key once, Copy, Close",
   "result": "works",
   "seen": "Key copied to the clipboard. Afterwards only 'Make a new key' is offered."
  },
  {
   "row": "README first hour 2",
   "what": "Add key, Add a server, Open next to 'Leaving the server', switch off",
   "result": "partly",
   "seen": "All buttons found by the guide's words and the switch turned off. The added server showed 'Working', but Mercury still answered from Local tools until 'Yes, use it' was pressed."
  },
  {
   "row": "README first hour 3",
   "what": "Change limits, Stop all agents, let them work again",
   "result": "works",
   "seen": "Limit 40 survived leaving the page. Stop showed 'All agents are stopped' and 'Let agents work again' undid it."
  },
  {
   "row": "README first hour 4",
   "what": "Invite a second person and join with the link",
   "result": "works",
   "seen": "One-time link given. Ben joined from his own browser and got the accepted model."
  },
  {
   "row": "README first hour 5",
   "what": "Get a code on the server, Connect… on the Mac",
   "result": "partly",
   "seen": "Code shown. My Mac-like copy in the browser has no Connect…; it says 'For this Mercury has to run on a server'."
  },
  {
   "row": "README first hour 6",
   "what": "Copy of the backups on the Mac",
   "result": "not possible here",
   "seen": "Only in the Mac app."
  },
  {
   "row": "README first hour 7",
   "what": "Sign in on a phone-sized window",
   "result": "partly",
   "seen": "Signed in and the chat fits (500 px was the smallest window). Add to Home Screen needs a real iPhone."
  },
  {
   "row": "README new versions",
   "what": "Back up now; restore that backup if something is wrong",
   "result": "partly",
   "seen": "Back up now made a new backup with 2 people. This server has no Restore. Manual Deploy and Rollback need Render."
  },
  {
   "row": "README before real data",
   "what": "Download the backup, second empty server, Restore from a backup, key",
   "result": "works",
   "seen": "'Your backup is back: 2 people, 2 notes, 2 chats'. Old password worked, chat and limit 40 were there. Cloud models were asked about again."
  },
  {
   "row": "README before real data",
   "what": "questions.md and who can sign in at the host",
   "result": "not possible here",
   "seen": "Needs a data protection person and a host account. The app's 'How' window does not show questions.md."
  },
  {
   "row": "other-hosts commands",
   "what": "admin people, link, owner, disable, enable, sign-out-all; backup now, list, verify",
   "result": "works",
   "seen": "Each did what its line says. 'owner' refused on an owned server and printed a link on an empty running one. The binary here is not named local-brain."
  },
  {
   "row": "what-to-do forgot password",
   "what": "New link for Ben; admin link for the owner",
   "result": "works",
   "seen": "New password worked, Ben's old session went to sign-in, old password refused. The owner link worked too."
  },
  {
   "row": "what-to-do lost phone",
   "what": "Devices, Sign out next to the phone; Manage AI tools",
   "result": "partly",
   "seen": "The phone window went to sign-in after confirming. 'Manage AI tools' is not under Settings, Connections; it is under Connected agents."
  },
  {
   "row": "what-to-do leaves",
   "what": "Switch off, then remove from the workspace",
   "result": "works",
   "seen": "Ben was signed out at once and shown 'Switched off'. 'Remove from workspace' was in the menu by his name."
  },
  {
   "row": "what-to-do costs too much",
   "what": "Change limits to 1 run a day, send again",
   "result": "works",
   "seen": "'You have started all of your runs for today on this server.' Set back to 0 afterwards."
  },
  {
   "row": "what-to-do seen something",
   "what": "sign-out-all, change password, an AI tool key before and after",
   "result": "works",
   "seen": "'Sessions ended: 1', the sign-in page came up, the key 'Stolen laptop tool' was gone, and the password change saved."
  },
  {
   "row": "-",
   "what": "Test setup note",
   "result": "works",
   "seen": "nohup fails inside my command sandbox, so chrome.sh, start.sh and end.sh ran outside it. All my programs and browsers are stopped."
  }
 ],
 "findings": [
  {
   "title": "The sentence the guide tells you to look for in the Logs is not there",
   "severity": "wrong",
   "steps": "Start a new server with the given command and read its log. Restart it and read again.",
   "expected": "A line 'Open this link within one hour to become the owner of this server' followed by the link.",
   "seen": "Only {\"address\":\"http://localhost:48800\",\"link\":\"http://localhost:48800/join#…\"}. Seen on the first start, after a restart and on two other new servers. The sentence appeared only when I ran 'admin owner'. I could not run the container image a host would build, so check that too. I had to guess that 'link' was it.",
   "picture": "$SCRATCH/use/guide-first/log",
   "where": "docs/hosting/README.md line 34",
   "repair": "Have 'server' print that sentence and the link on their own lines while nobody owns it. Or write: 'Open Logs and find the line with \"link\": copy the address between the quotes.' Test: start an empty server and assert the log contains the sentence quoted in README.md."
  },
  {
   "title": "After adding a model as the guide says, the agent still does not answer",
   "severity": "wrong",
   "steps": "New server, Settings, Models and keys, Add a server, http://127.0.0.1:1234/v1, name it, Save ('Working'). Open Mercury's chat and send 'hello'. Send again.",
   "expected": "The agent answers with the model just added.",
   "seen": "Both times: 'Local tools found no matching knowledge… select a configured chat model.' It answered only after I chose the model under 'Give your agents a model?' and pressed 'Yes, use it', which the guide never mentions.",
   "picture": "$SCRATCH/use/guide-first/shots/21-chat-local-tools.png",
   "where": "docs/hosting/README.md line 42",
   "repair": "Add: 'Then, under \"Give your agents a model?\" at the top of that page, choose it and press Yes, use it. Send Mercury a message to see that it answers.' Test: follow step 2 on an empty server and assert the first reply comes from the added model."
  },
  {
   "title": "After a bad update the guide says to restore the backup, but the running server has no way to do it",
   "severity": "wrong",
   "steps": "Settings, This server, Back up now. Look for a way to restore that backup on the same server.",
   "expected": "A Restore button, or a sentence saying how.",
   "seen": "Only Refresh, Back up now, Check now, the key and Download. 'Restore from a backup' appears only on the owner link of an empty server. The program has a 'restore' command (server stopped) that no guide page mentions.",
   "picture": "$SCRATCH/use/guide-first/shots/30-backup.png",
   "where": "docs/hosting/README.md line 55",
   "repair": "Write: 'This server cannot restore over itself. Download the backup before the update. To get the data back, make a new, empty server and follow \"The server is gone\" in what-to-do.md.' Or document 'local-brain restore' for Fly and your own machine. Test: every restore instruction in the docs names a control or command that exists."
  },
  {
   "title": "'Manage AI tools' is not where the lost-phone page sends you",
   "severity": "wrong",
   "steps": "On the server open Settings, Connections and search for 'Manage AI tools'. Reload and search again.",
   "expected": "'Manage AI tools' on that page.",
   "seen": "Not there (apps, app directory and import only). It is under Settings, Connected agents, 'Your AI apps', button Open.",
   "picture": "$SCRATCH/use/guide-first/shots/33-connections.png",
   "where": "docs/hosting/what-to-do.md line 17",
   "repair": "Write: 'Settings, Connected agents, press Open next to Manage AI tools, and remove the key.' Test: check the named page holds the named control."
  },
  {
   "title": "A Render owner is told to run a command on the server but not how",
   "severity": "annoying",
   "steps": "Read 'I forgot my password' or 'Somebody may have seen something' in what-to-do.md, or in the app (Settings, Workspace, How, When something is wrong).",
   "expected": "Where to type the command.",
   "seen": "'on the server' and nothing more. The Shell hint is only in other-hosts.md, titled 'Other places for a Mercury server', which a Render user has no reason to open. The app's window shows neither that page nor questions.md, although README names them by file name.",
   "picture": "$SCRATCH/use/guide-first/mac/shots/05-wrong.png",
   "where": "docs/hosting/what-to-do.md lines 11 and 33; other-hosts.md line 38",
   "repair": "Move 'Commands on the server' into what-to-do.md and open it with 'At Render: open the service, press Shell, type the command there.' Show questions.md in the app too. Test: the in-app guide contains every page it names."
  },
  {
   "title": "The restore rehearsal leaves out the download, and not everything comes back as it was",
   "severity": "wrong",
   "steps": "Follow 'Before real company data': make a second empty server and press Restore from a backup.",
   "expected": "The guide says how to get the file, and 'Everything comes back as it was'.",
   "seen": "No sentence says where the file comes from; I had to guess This server, Download. The result screen says public pages and schedule web addresses do not come back, and the next sign-in asks to allow cloud models again. what-to-do.md also says keys must be entered again if the secret key differs.",
   "picture": "$SCRATCH/use/guide-first/second/shots/04-signed-in.png",
   "where": "docs/hosting/README.md line 59",
   "repair": "Write: 'On the first server, open Settings, This server, press Back up now, then Download. … People, chats, files and notes come back and everybody signs in again. Public pages, schedule web addresses, model keys and the cloud switch have to be set up again.'"
  },
  {
   "title": "'On the same page' points to the wrong page after you follow the step before",
   "severity": "annoying",
   "steps": "Models and keys, press Open next to 'Leaving the server', switch off, then look for 'Change limits' where you are.",
   "expected": "Change limits on the same page.",
   "seen": "Open moved me to Brain, Connections, Models, which has no Change limits. I had to go back to Settings.",
   "picture": "$SCRATCH/use/guide-first/shots/13-leaving.png",
   "where": "docs/hosting/README.md lines 42-43",
   "repair": "Write: 'Limits. Go back to Settings, Models and keys. Change limits says…'"
  },
  {
   "title": "The server talks about 'your keychain' and 'this Mac' when neither exists",
   "severity": "wrong",
   "steps": "Models and keys, Add key (Anthropic, then OpenAI). Separately, sign in to a restored server and reload.",
   "expected": "Words that fit a server: where the key is kept, and 'on this server'.",
   "seen": "'It is kept in your keychain' (this server runs with the keychain off), and 'Mercury now also needs your yes on this Mac… only models on this computer'. Both seen twice.",
   "picture": "$SCRATCH/use/guide-first/second/shots/04-signed-in.png",
   "where": "Window 'Add your Anthropic key'; window 'Allow cloud models again?'",
   "repair": "On a server say 'It is kept sealed on the server' and 'your yes on this server'. Test: in server mode, no visible text says keychain or this Mac."
  },
  {
   "title": "The page for a possible leak does not say where to do its own steps",
   "severity": "annoying",
   "steps": "Follow 'Somebody may have seen something', steps 2 to 4.",
   "expected": "Where to change the password and the keys, how to keep a backup from before, and whether public links stay open.",
   "seen": "I had to guess Settings, Devices, Change password. 'Replace' under Models and keys is not named. 'Keep a backup from before' does not say to Download it. Public pages and outside schedule links (Settings, Workspace) are not mentioned; I did not test whether signing out closes them.",
   "picture": "$SCRATCH/use/guide-first/shots/41-changepw.png",
   "where": "docs/hosting/what-to-do.md lines 33-37",
   "repair": "Add to each step: 'Settings, Devices, Change password'; 'Settings, Models and keys, Replace'; 'First: Settings, This server, Download. That is the before copy'; 'Settings, Workspace: switch off Public pages and Start schedules from outside.'"
  },
  {
   "title": "The notes folder of a person who left stays 'until you delete it', with no way to delete it",
   "severity": "annoying",
   "steps": "Switch a person off, then look for a delete on This server, in the workspace and in 'admin --help'.",
   "expected": "A way to delete the folder, or a sentence saying who can.",
   "seen": "This server offers only 'Switch on'. The admin commands have no delete. Removing them from the workspace says the folder stays.",
   "picture": "$SCRATCH/use/guide-first/shots/44-server-900.png",
   "where": "docs/hosting/what-to-do.md, 'Somebody leaves the company'",
   "repair": "Name the folder and the command that removes it, or add a button. Until then write 'Mercury cannot delete it yet; ask whoever can open the server's shell.'"
  },
  {
   "title": "The guide and the code window give two different ways to connect the Mac",
   "severity": "annoying",
   "steps": "Server: Settings, Devices, Get a code, and read the window. Compare with step 5 of the first hour.",
   "expected": "The same words.",
   "seen": "Guide: 'Settings, Workspace, press Connect…'. Window: 'choose Connect to a company in the list of workspaces instead'. My browser copy of the Mac showed neither, so I cannot say which is right.",
   "picture": "$SCRATCH/use/guide-first/shots/29-code.png",
   "where": "docs/hosting/README.md line 45",
   "repair": "Check in the Mac app and use one wording in both places."
  },
  {
   "title": "Choosing a new password is done with a button called Join that also asks your name",
   "severity": "cosmetic",
   "steps": "Open a New link (or an admin link) for somebody who already has an account.",
   "expected": "A password field and 'Save password'.",
   "seen": "Heading 'Choose your password', fields for email and name, button 'Join'. Seen for both people.",
   "picture": "$SCRATCH/use/guide-first/second/shots/08-choose-pw.png",
   "where": "/join page from a password link",
   "repair": "Hide the name field for an existing account and label the button 'Save password'."
  },
  {
   "title": "'Press Create workspace' skips a button, a name window and a setup of several steps",
   "severity": "cosmetic",
   "steps": "Join as owner and follow step 5.",
   "expected": "One button, then the app.",
   "seen": "'Create a workspace', then a window with 'My Workspace' and 'Create workspace', then 'About you, 1 of 7' covering part of the app.",
   "picture": "$SCRATCH/use/guide-first/shots/03-after-join.png",
   "where": "docs/hosting/README.md line 35",
   "repair": "Write: 'Press Create a workspace, give it a name, press Create workspace. A short setup follows; answer it or press Skip setup.'"
  }
 ],
 "ideas": [
  "Have a server with no owner print one plain sentence and the link in its log, and have a test compare that sentence with the one README.md quotes.",
  "After the owner joins, show the first hour as a checklist inside the server (backup key, a model the agents really use, limits, people, a downloaded backup), each with a button that goes there.",
  "Make 'When something is wrong' complete on its own: the Render Shell steps and the commands in it, and every action written as page then button."
 ],
 "notTried": [
  "Anything on Render itself: account, Blueprint, Deploy, Environment, Logs page, Custom Domains, Manual Deploy, Rollback, and whether the commands are called local-brain in its Shell.",
  "The Fly and own-machine steps (fly, docker compose, Caddy).",
  "A real cloud model key and whether the agent can use it after the switch is off (no internet).",
  "The Mac app parts: Connect… with the code, the copy of the backups on the Mac, Try a server on this Mac.",
  "Add to Home Screen on a real iPhone, and a window narrower than 500 px.",
  "Whether saved model keys survive a restore under a different secret key.",
  "Whether sign-out-all or a restore leaves public pages reachable (I made none).",
  "The what-to-do parts not named in my task: cannot reach the server, an agent does something, old backup, server gone, lost keys, regular checks."
 ]
}
```
