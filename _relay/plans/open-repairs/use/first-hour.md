# first-hour

## use

```json
{
 "tried": [
  {
   "row": "D01",
   "what": "First screen, create a workspace (empty, spaces only, double click), finish all seven steps with invented answers",
   "result": "works",
   "seen": "Empty and spaces-only names are refused. Setup ends in a usable chat and the first message is answered. A double click on Create made one workspace."
  },
  {
   "row": "D01",
   "what": "Second fresh copy: Skip for now on steps, then Skip setup",
   "result": "works",
   "seen": "Lands in the Mercury chat with a greeting and a 'Give your agents LM Studio?' card. Today, Brain, Canvas, Artifacts, Notes and Meetings have plain empty states."
  },
  {
   "row": "D02",
   "what": "Restart the program at step 2 of setup",
   "result": "works",
   "seen": "Resumes at step 2."
  },
  {
   "row": "Step 2 website",
   "what": "Typed the site by hand, with and without https://",
   "result": "partly",
   "seen": "Only a full https:// address is accepted."
  },
  {
   "row": "D03",
   "what": "Rename (empty, long), second workspace, switch, delete",
   "result": "fails",
   "seen": "Rename, switch and delete work and delete asks for the exact name. Notes and tasks of the first workspace appear in the second."
  },
  {
   "row": "D04",
   "what": "Add a second local person",
   "result": "not possible here",
   "seen": "Inviting says it needs a server."
  },
  {
   "row": "D05",
   "what": "macOS permissions from setup",
   "result": "not possible here",
   "seen": "Mac app only."
  },
  {
   "row": "D06",
   "what": "Settings > Run setup again, walked and finished",
   "result": "partly",
   "seen": "Name, company, website and model are kept and all agents stay. Apps come back unticked and a new choice of apps is not saved."
  },
  {
   "row": "A1 (LIVE-TEST-PLAN)",
   "what": "Workspace and data after restarting the program",
   "result": "works",
   "seen": "Workspace, agents, chats and profile are still there."
  },
  {
   "row": "A2 (LIVE-TEST-PLAN)",
   "what": "Three agents (Research partner, Bookkeeper, Company writer) each sent its own message",
   "result": "works",
   "seen": "Each answered in its own chat, still there after a restart."
  },
  {
   "row": "Restart during a run",
   "what": "Restart while an agent run was in progress, then Retry",
   "result": "works",
   "seen": "Row shows Failed, the chat says the run was interrupted by restart, and Retry starts it again."
  },
  {
   "row": "Hire each kind",
   "what": "Ready-made, one-sentence hire with schedule, file import, team from marketplace, outside agent",
   "result": "partly",
   "seen": "Ready-made, sentence, import and team work (double-click Add agent made one). Outside agent cannot get past the consent box."
  },
  {
   "row": "Marketplace",
   "what": "Browse, Teams, Agents, Skills, Apps, Yours, team templates, Build a team",
   "result": "partly",
   "seen": "Tabs open. Build a team splits a role from its job only at an em dash."
  },
  {
   "row": "Lead agent",
   "what": "'tools', add_task, add_note, search_notes, receipt, approve with Command Enter, decline with Escape",
   "result": "works",
   "seen": "Files are written after approval; decline changes nothing."
  },
  {
   "row": "Profile",
   "what": "Name (empty, 80 characters with accents and emoji), photo (2.4 MB, a text file, small PNG)",
   "result": "partly",
   "seen": "Name and small photo persist across restart. A normal-sized photo is refused."
  },
  {
   "row": "Report a problem",
   "what": "Write text and save the report",
   "result": "partly",
   "seen": "Saves an HTML file and says nothing was sent. Cancelling the screenshot picker closes the window and loses the text."
  },
  {
   "row": "Help pages",
   "what": "'How' and 'When something is wrong' on the welcome page",
   "result": "works",
   "seen": "Open, read and close. Both are about running a server."
  },
  {
   "row": "C01",
   "what": "Opened the rail, Mercury pages and settings pages while collecting console errors",
   "result": "works",
   "seen": "No console errors or exceptions."
  },
  {
   "row": "C02",
   "what": "Command K: agent, chat, note, task, setting, action, question, accents",
   "result": "partly",
   "seen": "Agents, settings, actions and a question work, 'Ase' finds 'Åse'. Notes and tasks are buried under chat messages; 'report a problem' and 'rename' find nothing."
  },
  {
   "row": "C03",
   "what": "Typed 'dark' and 'language' in Command K",
   "result": "partly",
   "seen": "'dark' finds Look. 'language' finds nothing and I found no app language setting."
  },
  {
   "row": "C04",
   "what": "Every shortcut listed under Command /",
   "result": "partly",
   "seen": "All listed in-app shortcuts do what they say. Custom global keys exist only in the Mac app, so their survival across restart is not testable here."
  },
  {
   "row": "C05",
   "what": "Command backslash and Toggle sidebar with the agents list scrolled",
   "result": "fails",
   "seen": "The list hides and returns, but scrolled 200 comes back at 0."
  },
  {
   "row": "C06",
   "what": "Tab through Agents, Marketplace, Brain, Workspace settings and Tasks",
   "result": "works",
   "seen": "Focus had a visible outline or shadow on every stop checked (by script, first 140 stops at most), no trap."
  },
  {
   "row": "C07",
   "what": "Pressed the buttons met along my paths, not every one",
   "result": "partly",
   "seen": "Allow once and Cancel on the consent box do nothing."
  },
  {
   "row": "C08",
   "what": "Collapse the Mercury sidebar",
   "result": "not possible here",
   "seen": "Command backslash does nothing on Mercury pages and I saw no collapse control."
  },
  {
   "row": "C09",
   "what": "Clicked '1 working' in the bottom bar",
   "result": "works",
   "seen": "A list shows exactly the running agent."
  },
  {
   "row": "C10",
   "what": "mercury:// links",
   "result": "not possible here",
   "seen": "Mac only."
  },
  {
   "row": "Window sizes",
   "what": "1360x900, 900x700 and 390x844: chat, marketplace, settings, Command K, tasks, setup dialog",
   "result": "works",
   "seen": "Layouts fit with no sideways scroll."
  },
  {
   "row": "Back button, two windows",
   "what": "Browser back between pages and with search open; rename in one window while another is open",
   "result": "works",
   "seen": "Back goes to the previous page and closes the search; the other window shows the new name once in front."
  }
 ],
 "findings": [
  {
   "title": "'Allow once' and 'Cancel' on the consent box do nothing, so nothing can ever be allowed once",
   "severity": "blocks",
   "steps": "With On-device only on: Canvas > Site health > Check now (or Brain > Add knowledge > Webpage > Add webpage, or Settings > Connected agents > Add an outside agent > Continue > Yes, ask it). Press Allow once, then Cancel.",
   "expected": "The box closes; Allow once sends the request one time.",
   "seen": "Neither button does anything, by mouse, Enter or Space, and no second request is sent. Only Escape closes it, which means no. The box also has no padding and overlaps the dialog under it.",
   "picture": "$SCRATCH/use/first-hour/shots/63-check-stuck.png",
   "where": "apps/desktop/src/shell/ui.js:201 cancels every submit on the page, including the method=dialog form built in apps/desktop/src/mercury/ask.ts",
   "repair": "In ui.js:201 skip preventDefault when event.target.method==='dialog', and pad the box. Test: load shell/ui.js, open askOnce, submit its form and assert the event is not defaultPrevented (or click Allow once in a real browser). test/ask-once.test.ts fakes showModal and the click, so it never meets this."
  },
  {
   "title": "A second workspace shows the first workspace's notes and tasks, and its agent can read them",
   "severity": "wrong",
   "steps": "In workspace one add a task and a note naming a client. Create a second workspace. Press Command K or open Mind > Notes and Tasks, then send Mercury: call search_notes {\"query\":\"Fjordbank\"}.",
   "expected": "Nothing from workspace one; the create dialog says files and Brain stay separate.",
   "seen": "The note and task, with the contact's name, appear in the new workspace and in its agent's tool result.",
   "picture": "$SCRATCH/use/first-hour/shots/43-agentleak.png",
   "where": "crates/crew-core/src/store.rs:49-53 (one vault per program; see docs/rebuild/ontology/people-and-folders.md P3); promise at apps/desktop/src/shell/shell.js:130; delete text at people.js:185",
   "repair": "Bind a vault folder to each workspace. Until then say in the create and delete dialogs that notes, tasks and meetings are shared on this computer. Test: create a second workspace and assert search_notes there returns nothing."
  },
  {
   "title": "Cancelling a file picker closes the whole dialog and throws away what was typed",
   "severity": "wrong",
   "steps": "Report a problem, type a description, press the Screenshots file button, then Cancel in the file picker. Same in Import an agent after pasting instructions.",
   "expected": "The dialog stays open with the text.",
   "seen": "The dialog closes; reopening shows empty fields. The cancel event from the file input bubbles to the dialog.",
   "where": "apps/desktop/src/shell/ui.js:155-159 (dlg.oncancel does not check event.target)",
   "repair": "Start oncancel with: if(event.target!==dlg) return. Test: dispatch a bubbling cancel event from a file input inside a dialog and assert the dialog is still open."
  },
  {
   "title": "Command K hides notes and tasks behind chat messages",
   "severity": "wrong",
   "steps": "Have one note titled 'Fjordbank kickoff', one task with 'Fjordbank', and 42 chat messages containing the word. Press Command K and type Fjordbank.",
   "expected": "The note with that title and the task come first.",
   "seen": "'First 40 of 50 results' with no Note or Task row at all. With only a few chats the exact-title note still ranks below them.",
   "picture": "$SCRATCH/use/first-hour/shots/38-buried.png",
   "where": "apps/desktop/src/shell/shell.js:195 (vault hits appended after everything, then slice(0,40))",
   "repair": "Rank title matches from the vault together with other name matches, before message matches. Test: more than 40 matching messages plus one note; the note is in the list."
  },
  {
   "title": "'Run setup again' ignores the apps you choose and forgets the earlier ones",
   "severity": "wrong",
   "steps": "Finish setup with three apps. Settings > Mercury > Run setup again, go to Apps: none are ticked. Tick Gmail and Slack, continue, Finish, run setup again.",
   "expected": "Earlier apps are ticked and the new choice is saved ('Choose models, apps and agents again').",
   "seen": "'0 of 12 selected' both times; the stored welcome entry still lists Outlook, Salesforce and LinkedIn.",
   "where": "apps/desktop/src/shell/first-run.js:45 and :58 (repeat starts empty), :545 apply() never saves apps",
   "repair": "Prefill the ticks from the stored apps and save them in apply() (needs an ordinary action for apps); otherwise drop the step from a repeat. Test: repeat setup with Slack ticked, reopen, Slack is still ticked."
  },
  {
   "title": "Team card says 'Local tools' although the hired agents get the real model",
   "severity": "wrong",
   "steps": "With LM Studio as the workspace model, Marketplace > Sales team or Content studio > Build with Mercury.",
   "expected": "The card names the model the team will use.",
   "seen": "'Local tools · Ask me first · No app access yet' on both; after hiring Sales team, all its agents were on LM Studio.",
   "picture": "$SCRATCH/use/first-hour/shots/55-card.png",
   "where": "apps/desktop/src/shell/teams.js:36 (text is hardcoded)",
   "repair": "Print the model the hire will actually assign. Test: with a model set, the proposal card contains its name."
  },
  {
   "title": "New workspace name is prefilled with the caret at the start, so typing gives 'Client XMy Workspace'",
   "severity": "annoying",
   "steps": "Workspace menu > New workspace, type a name, Create workspace.",
   "expected": "Typing replaces the suggestion.",
   "seen": "The typed text is put in front of 'My Workspace' (selectionStart and End are 0). Happened twice.",
   "where": "apps/desktop/src/shell/shell.js:130",
   "repair": "Use a placeholder instead of a value, or select() the field on open. Test: type into the freshly opened dialog and assert the value equals what was typed."
  },
  {
   "title": "Edit dialogs put the focus on the Close button",
   "severity": "annoying",
   "steps": "Settings > Profile > Edit name (also Company website, Delete workspace) and start typing.",
   "expected": "The caret is in the first field.",
   "seen": "Focus is on Close: typing goes nowhere and Enter closes without saving. Seen on three dialogs.",
   "where": "apps/desktop/src/shell/ui.js:163 (querySelector returns the header Close button first)",
   "repair": "Look for a field in the dialog body first, then fall back to buttons. Test: open an edit dialog and assert activeElement is its input."
  },
  {
   "title": "Company website is refused unless it starts with https://",
   "severity": "annoying",
   "steps": "Setup step 2 or Settings > Workspace > Company website: enter www.nordlys-advisory.com.",
   "expected": "Mercury adds https:// itself.",
   "seen": "'Choose a public HTTPS address without sign-in details or parameters.' in setup; the browser's URL refusal in settings.",
   "picture": "$SCRATCH/use/first-hour/shots/03-nohttps.png",
   "where": "apps/desktop/src/shell/first-run.js:303 and the url field in settings",
   "repair": "Prefix https:// when there is no scheme, before validating. Test: a bare domain is saved as https://domain."
  },
  {
   "title": "A normal photo is refused: 215 KB limit and no resizing",
   "severity": "annoying",
   "steps": "Settings > Profile > Choose photo with a 2.4 MB PNG.",
   "expected": "The picture is scaled down and saved.",
   "seen": "'Use a PNG, JPEG or WebP file up to 215 KB.' Happened twice.",
   "where": "apps/desktop/src/shell/settings-ui.js:97",
   "repair": "Downscale on a canvas before the size check. Test: a 2 MB image ends up saved under the limit."
  },
  {
   "title": "Build a team needs an em dash, which keyboards do not have",
   "severity": "annoying",
   "steps": "Marketplace > Teams > Build a team; roles 'Bid lead - runs the plan' and 'Writer: drafts answers'; Review roles.",
   "expected": "Name and job are separated.",
   "seen": "The whole line becomes the agent name in both cases.",
   "picture": "$SCRATCH/use/first-hour/skip/shots/62-team.png",
   "where": "apps/desktop/src/shell/teams.js:188",
   "repair": "Split on em dash, en dash, ' - ' or ':', and name the simple form in the hint. Test: 'Lead - plans' gives name Lead."
  },
  {
   "title": "Command K cannot find 'Report a problem', 'rename' or 'language'",
   "severity": "annoying",
   "steps": "Command K, type report, then rename workspace, then language.",
   "expected": "The action or setting appears.",
   "seen": "Only 'Ask Mercury about ...' and 'Add it to the Brain'.",
   "where": "apps/desktop/src/shell/shell.js:163-190 (searchable list)",
   "repair": "Add Report a problem, Rename workspace and Run setup again as searchable actions. Test: each query returns its action."
  },
  {
   "title": "Choosing Outlook, Salesforce or LinkedIn in setup changes no agent suggestion",
   "severity": "annoying",
   "steps": "Setup step 5: tick Outlook, Salesforce, LinkedIn; continue to Your first agents. Also search 'teams' on the Apps step.",
   "expected": "Agents that work with those apps come first.",
   "seen": "Every suggestion says 'A general starting point'; Gmail and Slack do match. Teams is not listed at all.",
   "where": "crates/crew-core/src/catalog.rs:113-324 (templates name only Gmail, Google Calendar, HubSpot, Notion, Linear, Slack, Stripe)",
   "repair": "Declare apps by kind (mail, calendar, CRM) so Outlook and Salesforce match. Test: with Outlook chosen, at least one suggestion says it uses Outlook."
  },
  {
   "title": "Hiding and showing the agents list loses its scroll position",
   "severity": "cosmetic",
   "steps": "Scroll the agents list down, press Command backslash twice.",
   "expected": "Same position (C05).",
   "seen": "Back at the top. Happened twice.",
   "where": "apps/desktop/src/shell/shell.js:206-209 (scroll kept only when the list is kept)",
   "repair": "Store the list's scrollTop when collapsing and restore it. Test: collapse and expand, scrollTop unchanged."
  },
  {
   "title": "The one-sentence field in New schedule is squeezed and cuts its example",
   "severity": "cosmetic",
   "steps": "Open an agent > New schedule.",
   "expected": "The sentence field spans the dialog.",
   "seen": "170 px wide in a 510 px dialog; the example reads 'Every weekday at 9 chec'.",
   "picture": "$SCRATCH/use/first-hour/shots/56-sched.png",
   "where": "apps/desktop/src/shell/schedules.js:97 (.schedule-describe)",
   "repair": "Give the field's wrapper flex:1. Test: visual check that the input is wider than half the dialog."
  }
 ],
 "ideas": [
  "After setup, keep a short 'Start here' list in the Mercury chat (hire, ask, add knowledge), mainly for people who pressed Skip setup.",
  "Let Command K list every button that lives only in settings, including Report a problem and Run setup again.",
  "On the New workspace dialog, show what is shared and what is separate as two short lines."
 ],
 "notTried": [
  "Anything under 'On this Mac' (Sync/Import) and 'See what they suggest' in setup: they would read this Mac's real data.",
  "Real sign-ins, connecting apps, a real AI model, internet (so website reading and outside-agent answers were never seen).",
  "Mac app only: permissions, menu bar, notch, Touch ID, global and custom keys, dictation, mercury:// links.",
  "D04 roles and anything needing a server (invites, joining).",
  "D07 to D13: ACCEPTANCE.md stops at D06.",
  "C07 exhaustively (every button and menu item), C06 inside every dialog, choosing a workspace logo, and a broken notes or database file."
 ]
}
```
