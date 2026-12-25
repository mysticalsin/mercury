# Used by hand, area by area

Testers used Mercury the way its owner would, each with a fresh copy of the program and a real browser window, invented data and a pretend AI model.
The first round used the commit `fe29200` (24 December 2026).

| Area | Works | Partly | Fails | Not possible here | Faults found |
| --- | --- | --- | --- | --- | --- |
| The first hour | 13 | 10 | 2 | 4 | 15 |
| Agents and chat | 10 | 11 | 3 | 0 | 15 |
| Notes | 9 | 7 | 3 | 1 | 15 |
| Brain and records | 14 | 5 | 4 | 1 | 15 |
| Ask, search, the brain's views | 6 | 12 | 4 | 0 | 15 |
| Meetings | 16 | 8 | 3 | 1 | 15 |
| Today, tasks, schedules | 11 | 11 | 4 | 2 | 15 |
| Rooms and the board | 10 | 5 | 0 | 1 | 12 |
| Pages, tables, files | 12 | 8 | 4 | 2 | 15 |
| Tools and apps | 6 | 7 | 1 | 1 | 14 |
| Settings | 6 | 10 | 1 | 0 | 15 |
| Two people on a server | 13 | 7 | 1 | 0 | 11 |
| A Mac with a company server | 14 | 7 | 2 | 1 | 13 |
| The guide: the first hour, by somebody who had nothing else | 11 | 6 | 0 | 4 | 13 |
| The guide: getting everything back, by somebody who had nothing else | 13 | 2 | 2 | 2 | 13 |

211 faults, 207 repaired or shown not to hold, 4 open (`_relay/plans/open-repairs/README.md`).

## The first hour

| Row | What was tried | Result | What was seen |
| --- | --- | --- | --- |
| D01 | First screen, create a workspace (empty, spaces only, double click), finish all seven steps with invented answers | works | Empty and spaces-only names are refused. Setup ends in a usable chat and the first message is answered. A double click on Create made one workspace. |
| D01 | Second fresh copy: Skip for now on steps, then Skip setup | works | Lands in the Mercury chat with a greeting and a 'Give your agents LM Studio?' card. Today, Brain, Canvas, Artifacts, Notes and Meetings have plain empty states. |
| D02 | Restart the program at step 2 of setup | works | Resumes at step 2. |
| Step 2 website | Typed the site by hand, with and without https:// | partly | Only a full https:// address is accepted. |
| D03 | Rename (empty, long), second workspace, switch, delete | fails | Rename, switch and delete work and delete asks for the exact name. Notes and tasks of the first workspace appear in the second. |
| D04 | Add a second local person | not possible here | Inviting says it needs a server. |
| D05 | macOS permissions from setup | not possible here | Mac app only. |
| D06 | Settings > Run setup again, walked and finished | partly | Name, company, website and model are kept and all agents stay. Apps come back unticked and a new choice of apps is not saved. |
| A1 (LIVE-TEST-PLAN) | Workspace and data after restarting the program | works | Workspace, agents, chats and profile are still there. |
| A2 (LIVE-TEST-PLAN) | Three agents (Research partner, Bookkeeper, Company writer) each sent its own message | works | Each answered in its own chat, still there after a restart. |
| Restart during a run | Restart while an agent run was in progress, then Retry | works | Row shows Failed, the chat says the run was interrupted by restart, and Retry starts it again. |
| Hire each kind | Ready-made, one-sentence hire with schedule, file import, team from marketplace, outside agent | partly | Ready-made, sentence, import and team work (double-click Add agent made one). Outside agent cannot get past the consent box. |
| Marketplace | Browse, Teams, Agents, Skills, Apps, Yours, team templates, Build a team | partly | Tabs open. Build a team splits a role from its job only at an em dash. |
| Lead agent | 'tools', add_task, add_note, search_notes, receipt, approve with Command Enter, decline with Escape | works | Files are written after approval; decline changes nothing. |
| Profile | Name (empty, 80 characters with accents and emoji), photo (2.4 MB, a text file, small PNG) | partly | Name and small photo persist across restart. A normal-sized photo is refused. |
| Report a problem | Write text and save the report | partly | Saves an HTML file and says nothing was sent. Cancelling the screenshot picker closes the window and loses the text. |
| Help pages | 'How' and 'When something is wrong' on the welcome page | works | Open, read and close. Both are about running a server. |
| C01 | Opened the rail, Mercury pages and settings pages while collecting console errors | works | No console errors or exceptions. |
| C02 | Command K: agent, chat, note, task, setting, action, question, accents | partly | Agents, settings, actions and a question work, 'Ase' finds 'Åse'. Notes and tasks are buried under chat messages; 'report a problem' and 'rename' find nothing. |
| C03 | Typed 'dark' and 'language' in Command K | partly | 'dark' finds Look. 'language' finds nothing and I found no app language setting. |
| C04 | Every shortcut listed under Command / | partly | All listed in-app shortcuts do what they say. Custom global keys exist only in the Mac app, so their survival across restart is not testable here. |
| C05 | Command backslash and Toggle sidebar with the agents list scrolled | fails | The list hides and returns, but scrolled 200 comes back at 0. |
| C06 | Tab through Agents, Marketplace, Brain, Workspace settings and Tasks | works | Focus had a visible outline or shadow on every stop checked (by script, first 140 stops at most), no trap. |
| C07 | Pressed the buttons met along my paths, not every one | partly | Allow once and Cancel on the consent box do nothing. |
| C08 | Collapse the Mercury sidebar | not possible here | Command backslash does nothing on Mercury pages and I saw no collapse control. |
| C09 | Clicked '1 working' in the bottom bar | works | A list shows exactly the running agent. |
| C10 | mercury:// links | not possible here | Mac only. |
| Window sizes | 1360x900, 900x700 and 390x844: chat, marketplace, settings, Command K, tasks, setup dialog | works | Layouts fit with no sideways scroll. |
| Back button, two windows | Browser back between pages and with search open; rename in one window while another is open | works | Back goes to the previous page and closes the search; the other window shows the new name once in front. |

Faults:

1. 'Allow once' and 'Cancel' on the consent box do nothing, so nothing can ever be allowed once (blocks). Afterwards: repaired. The shell cancelled every form; the box has none now (c21c08cc)
2. A second workspace shows the first workspace's notes and tasks, and its agent can read them (wrong). Afterwards: repaired. Design kept. The create dialog, switcher menu, delete dialog and Danger zone now say notes, tasks and meetings are shared and not deleted with a workspace (shell.js, people.js).
3. Cancelling a file picker closes the whole dialog and throws away what was typed (wrong). Afterwards: repaired. ui.js ignores cancel events whose target is not the dialog.
4. Command K hides notes and tasks behind chat messages (wrong). Afterwards: repaired. shell.js ranks all kinds by name fit (exact, start, word start, contains), then contents, then chat messages.
5. 'Run setup again' ignores the apps you choose and forgets the earlier ones (wrong). Afterwards: repaired. New member setting 'apps', written by setup.finish and by a repeat. A repeat prefills from it, or from the start-page card for people who set up earlier (first_run.rs, settings.rs, first-run.js).
6. Team card says 'Local tools' although the hired agents get the real model (wrong). Afterwards: repaired. teams.js names the workspace's model, or else the member's own.
7. New workspace name is prefilled with the caret at the start, so typing gives 'Client XMy Workspace' (annoying). Afterwards: repaired. The dialog selects it on open.
8. Edit dialogs put the focus on the Close button (annoying). Afterwards: repaired. ui.js looks for a field first, then a button, so dialogs with no field behave as before.
9. Company website is refused unless it starts with https:// (annoying). Afterwards: repaired. A change listener in ui.js adds https:// to website fields; setup re-checks on change.
10. A normal photo is refused: 215 KB limit and no resizing (annoying). Afterwards: repaired. A large picture is scaled to at most 512 px before sending (PNG kept when it fits, else JPEG). Source limit 30 MB; the setting's text is updated.
11. Build a team needs an em dash, which keyboards do not have (annoying). Afterwards: repaired. Splits on colon, dash, tab, or hyphen with spaces; hint and placeholder updated.
12. Command K cannot find 'Report a problem', 'rename' or 'language' (annoying). Afterwards: repaired. Added Report a problem, Rename workspace (admins), Run setup again and Quick capture. No 'language' entry was added.
13. Choosing Outlook, Salesforce or LinkedIn in setup changes no agent suggestion (annoying). Afterwards: left out. None. Saying 'Uses Outlook' while the hired agent lists Gmail would be untrue; a real repair needs app kinds in the templates and in hiring.
14. Hiding and showing the agents list loses its scroll position (cosmetic). Afterwards: repaired. state.js remembers the roster's position while it is hidden.
15. The one-sentence field in New schedule is squeezed and cuts its example (cosmetic). Afterwards: repaired. schedules.css: the field takes the free width.

Not tried: Anything under 'On this Mac' (Sync/Import) and 'See what they suggest' in setup: they would read this Mac's real data.; Real sign-ins, connecting apps, a real AI model, internet (so website reading and outside-agent answers were never seen).; Mac app only: permissions, menu bar, notch, Touch ID, global and custom keys, dictation, mercury:// links.; D04 roles and anything needing a server (invites, joining).; D07 to D13: ACCEPTANCE.md stops at D06.; C07 exhaustively (every button and menu item), C06 inside every dialog, choosing a workspace logo, and a broken notes or database file.

## Agents and chat

| Row | What was tried | Result | What was seen |
| --- | --- | --- | --- |
| N1 | New workspace, skipped setup, accepted the offer to give agents the connected model | works | Offer named LM Studio / scripted-test; agents answered with it. |
| E01 | Hired from one sentence with a schedule; hired a second with a long accented and emoji name | works | Draft editable, schedule reviewed and created (07:00 Mon-Fri). Draft said it was made without a model (expected here); fallback name was cut to 'Chase late invoices and'. |
| F01/F04 | Send with streaming, Stop mid-reply, Retry, copy reply | works | Partial text kept, 'Stopped by you.', Retry worked. Copy of a stopped reply includes that line. |
| F07 | Attached txt, csv, png, pdf, an empty file and a broken pdf | partly | txt, csv, pdf text reached the model and previews opened; empty file refused; broken pdf attaches silently and then blocks the send. No Word file. |
| F08 | Table, code block, checkbox and raw HTML in messages | works | Rendered in replies; HTML stayed plain text. |
| F11 | Restarted the program during a 30 s run with a queued message; left to Brain and came back | works | Partial text kept, 'interrupted by restart' with Retry, queued message ran; live progress shown on return. |
| F06 | Changed the model of one chat | works | Saved and shown in the composer. |
| F14 | Thread under a reply; side chat create, send, rename, add reply to main chat, close, reopen | partly | All work, but a closed side chat leaves the list and is found only by search. |
| - | Edit or copy my own message; delete a chat | fails | Neither exists. Chats can only be closed. |
| E04 | Changed agent name, instructions, rule and permission; read memory, skills, apps panels | partly | Changes saved; effect of the rule not observable with the pretend model. No per-agent limits control found. Skills text offers to write a skill but shows only 'Add from Marketplace'. |
| E05 | Archived and restored an agent; pinned an agent to the dock | works | Chat returned intact; schedules resume one by one. |
| G | Ask me first: save page, add task, remember, add note; approve twice quickly; approve after a restart; No | works | Each write asked, reads did not; double click saved one page; card survived restart and was approved from Needs you; No changed nothing. |
| G | Read only and Just do it | partly | Read only removes write tools. Just do it saves notes and tasks too, which its confirmation does not list. Email draft card still asks. |
| G05 | Edit a card then approve | partly | Local tools draft card and email card can be edited (edited draft saved once). Model cards for page, note, task, memory have no Edit. |
| G11 | Changed mode with a card open | fails | No warning; approving then fails with 'Agent settings changed'. |
| L5/E | Lead proposes a hire (change, double approve), creates a schedule, delegates to two agents, asks a question | partly | Hire once, schedule card clear, two threads Done. The question takes typed text only, no choices. |
| L4 | Do this for every: listed 3, one example, started the rest with a double click | partly | Each item ran once and a result table appeared, but internal prompts fill the chat as if I had typed them. |
| L3/L8 | Who decides: add rules, bad values | partly | Rules saved, negative and missing currency refused; same kind and limit silently replaces the old rule; text reads 'You decides.' No decision card exercised. |
| N3 | Added my own local outside agent, sent a message, sent again with it stopped | partly | Consent card, preview, confirm and reply work; unreachable server is blamed on the address. |
| N6 | Opened Automations and the New automation form | partly | Agent schedules are listed with the automations; nothing created or run. Page states automations ask no model. |
| N8 | Opened Settings, Secrets | partly | Page and empty state only; no secret added. |
| - | Drafts, email draft card, memory, usage number | works | Draft opens, edits, downloads; email saved locally, 'Not sent'; '23 runs this week' matched my count. |
| - | Delete a draft and a file, then get them back | fails | Permanent after a confirm; no trash or undo (done twice). |
| - | Pages at 900x700 and 390x844 | works | Usable; only minor truncation in the phone top bar. |

Faults:

1. Changing an agent's mode while a card waits silently kills the card (wrong). Afterwards: repaired. agents.rs keep_waiting keeps the card for a level or thinking change and runs on under the stricter level. Read only drops an approval card, and the page says so first (chat menu dialog, hint in the edit form).
2. The Just do it warning does not say that notes and tasks will be saved without asking (wrong). Afterwards: repaired. rail.js wording names pages, files, notes, tasks, drafts and memory suggestions, plus connected apps, and says paying and deleting still ask.
3. I cannot correct a page, note, task or memory card before approving it (annoying)
4. A file Mercury cannot read attaches without warning and then blocks the message with advice I cannot follow (annoying). Afterwards: repaired. runner.rs names the file and says to send without it, the notice in extract.rs is reworded, and attaching shows the notice as a toast.
5. A closed side chat disappears and the list says there are none (annoying). Afterwards: repaired. They are listed with 'Closed' and open as a page with Reopen.
6. A deleted page, draft or file cannot be got back (wrong). Afterwards: repaired. deleted_files.rs keeps the record, its versions and its bytes for 30 days in a table of its own. The public link ends, Forget and account removal clean it, and the files page has 'Recently deleted' with Restore and Delete for good.
7. Do this for every fills my chat with internal instructions shown as if I had typed them (annoying). Afterwards: repaired. Only the label 'For every one' with the item name is drawn, on the left.
8. I cannot copy or edit a message I sent (annoying). Afterwards: repaired. 'Copy message' and 'Edit and send again' under own messages. Words already typed stay and the old message stays.
9. An agent's question can never offer choices to click (annoying)
10. When an outside agent is switched off, Mercury tells me to check the address (annoying). Afterwards: repaired. outside.rs has separate 'Could not reach' and 'did not answer' messages.
11. While an agent works, the status reads like internal logging (cosmetic). Afterwards: repaired. 'Writing a reply'.
12. The Add to message tooltip pops up over the menu it just opened (cosmetic). Afterwards: repaired. ui.js checks again when the timer fires.
13. Who decides says 'You decides.' (cosmetic). Afterwards: repaired. 'You decide.' and 'When you are away'.
14. The status bar says '1 need you' (cosmetic). Afterwards: repaired. '1 needs you' in the status bar, phone button and canvas.
15. In a thread the Back to main chat link crowds the first message (cosmetic). Afterwards: repaired. 16px bottom margin.

Not tried: E02 marketplace hire and team hire, E03 imports, E07 create, run and share a skill; F07 Word file, F09 four chats side by side, F10 network cut mid-reply, F15 editable plan; F12 and F13 real providers and plans (no internet or keys here); G01 folder listing, G02 change outside a folder, G06 Undo after a send (no mail connection), G07 payment, G08 password store refusal, whether a G10 decline reason is reused; L3 a decision card reaching a person and Away hand-over; L8 card with for and against; L4 stop at first surprise and restart mid-batch; N3 Disconnect and key sign-in (key storage needs the Keychain); N6 creating or running an automation; N8 adding and using a secret; Rooms, two windows at once, dictation, light theme

## Notes

| Row | What was tried | Result | What was seen |
| --- | --- | --- | --- |
| - | Start my copy, create a workspace, open Notes | works | Welcome note shown. nohup fails inside the command sandbox, so start.sh and the browser steps ran outside it. Extra copies ran only inside use/notes (empty: 48582, big: 48584); all are stopped. |
| K01 | Note with heading, checkboxes, [[link]], web link, table, code, callout, emoji title, attached PNG and three ways of embedding it; restart | works | All rendered in Preview and survived the restart. Ticking in Preview changed the file and showed on Tasks. Attaching a picture adds a chip only, not an embed in the text. |
| K02 | Folders (Test/Plans), move a note, tags, pin, template save and use, trash with confirm and restore, smart folder | partly | All worked, files moved on disk, pin survived restore. Folders cannot be renamed or deleted. Two smart folders may share a name. Cmd+S does nothing while the Tags field or Folder list has focus. |
| - | Older versions: preview and restore | works | Old text shown first; restoring wrote the file and kept the replaced state as a new version. |
| - | Daily note | not possible here | No daily-note control in the Notes page or its source; I found none promised in the plan either. |
| - | Rename a linked note; backlinks | partly | Wikilinks, Markdown link and canvas file card rewritten, count shown. Links written with an alias are rewritten too. |
| A4 | Lock a note, then search notes, state, search database and log for its words and title | works | No match for any of five words or the title after locking; still none while unlocked. Wrong passphrase refused in plain words. Cmd+K finds nothing. |
| B9 (ticket) | Close a folder to agents, then pretend agent: tools, search_notes, search_brain, list_files, read_note by id | works | 'Nothing found', 'I did not find this', 'No files', 'There is no note with this id that can be read'. Same for the locked note. An open note was found and read. I could still read the closed one. |
| - | Agent add_note with a folder, approve the card | fails | Card said 'Folder: Secret Clients' and later 'Test/Plans'; both notes landed in Notes. |
| B10 (live) | Tidy folders: preview, move, undo | works | Preview named the one file, it moved, Undo moved it back. |
| B2 | Add, edit, rename and delete files outside Mercury while open; edit the open note outside while typing | works | List updated within seconds. Conflict gave 'Save mine over it' / 'Discard mine'; the outside text was kept in Older versions. Saving back to a connected folder after approval not tried. |
| B5 (live) | Conflict with an outside change, history, unsaved text across navigation and reload | partly | 409 with clear choice; typed words survived page change and reload. /append /replace /rewrite and two browser windows not tried. |
| B1 (ticket) | Obsidian-like folder (properties, aliases, embeds, callout, canvas, nested list, CRLF, BOM, broken header, Latin-1) as notes folder; checksums before and after; edit, tick, pin | partly | 15 files byte-identical after opening; each edit changed only its own line. A Latin-1 file is silently missing; canvas words are not found in the search box; properties such as status or renewal are shown nowhere; ![[Note#heading]] shows as a link chip only. |
| K11 | Export the vault and import the zip into an empty copy; import it twice; broken zip | partly | Notes, task, template, attachment and locked note byte-identical; second import added nothing. Closed-folder setting and smart folders lost. Broken zip message is technical: 'invalid Zip archive: Could not find EOCD'. |
| - | Settings, Privacy, Export everything, Save everything to a folder | works | 137 files including notes/.rain/closed.json and smart_folders.json; the locked note's words appear only in my own chat message that quoted one. Bringing it back was not tried. |
| B1 (live) | Import txt, md, csv, docx, xlsx, pdf, html as Brain documents; twice; broken, empty and password files; zip | partly | All seven read with the right words. Twice gives duplicates. Broken and password files are accepted as 'No readable text'. ZIP refused in plain words. Empty file says 'Check the size of empty.txt.' File sizes show as '0.00 MB'. |
| B5 (ticket) | Bring your old brain along with a zip of Markdown: list, import, same again, undo; broken and password zip | works | '2 notes will come', then '0 notes will come. 2 notes already here.', Undo removed both. The .txt was left out ('1 files that no page shows'). Both bad zips: 'This ZIP could not be opened.' |
| K03 | Attach 9 MB, 12 MB, 60 MB; import a 20 MB zip | fails | 9 MB attached. 12 and 60 MB show 'Failed to buffer the request body: length limit exceeded'. The zip imports, then the program stays busy with database errors. |
| K04 | Press Cmd+N on several screens; phone quick capture | fails | Cmd+N opens 'Hire an agent'. Phone-width camera button saves text into Notes/Inbox ('Saved, and searchable'). The Mac global shortcut cannot be tried in a browser. |
| B10 | Notes at 1360x900, 900x700, 390x844 (emulated) | partly | No sideways scroll. The library panel is squeezed to 168 px so folders, tags and Trash are hidden. 90% and 130% text size not tried. |

Faults:

1. New does nothing when a locked note is at the top of the list (blocks). Afterwards: repaired. Repaired in the notes package (u-notes)
2. After importing a 20 MB zip of large notes the app answers with database errors for many minutes, also after a restart (blocks). Afterwards: repaired. Repaired in the notes package (u-notes)
3. 'Export the vault' leaves things out without saying: pictures in your own folders, the list of folders closed to agents, and smart folders (blocks). Afterwards: repaired. Repaired in the notes package (u-notes)
4. Every new note starts with a fake checklist item that turns into a real task (wrong). Afterwards: repaired. Repaired in the notes package (u-notes)
5. The approval card for an agent's note shows a folder that is then ignored (wrong). Afterwards: repaired. own_cards::unknown refuses an unknown field before a card is made and tells the model which fields exist.
6. The search box says 'I did not find this' for words that are on a canvas (wrong). Afterwards: repaired. Listed as 'Canvas file', opens a read-only dialog with the found passage.
7. Damaged and password-protected documents are accepted as if they had been read (wrong). Afterwards: repaired. A file that is damaged or has a password is refused with the reason (s-read)
8. Attaching a file over about 11 MB shows a programmer's error and never states the limit (wrong). Afterwards: repaired. Repaired in the notes package (u-notes)
9. Adding the same document twice creates two identical entries (wrong). Afterwards: repaired. The same bytes for the same audience return the entry that is there, and the window says '<name> is already in the Brain.' Typed words about a picture that differ still make their own entry.
10. Renaming a note rewrites links that used its other names, changing your wording (wrong). Afterwards: repaired. Repaired in the notes package (u-notes)
11. A file that cannot be read is silently missing from your notes (wrong). Afterwards: repaired. Repaired in the notes package (u-notes)
12. Moving a note to another folder leaves the old folder name written in the file (wrong). Afterwards: repaired. Repaired in the notes package (u-notes)
13. Command N hires an agent; there is no quick capture on the computer screen (wrong). Afterwards: repaired. Command N opens Quick capture (now with a Folder field); hiring is Command J. Updated the shortcut list, reserved keys (interface and server), user.md, PARITY.md and the old test's key. A shortcut chosen earlier is only checked when it changes.
14. In a smaller window folders, tags and Trash disappear inside a tiny box (annoying). Afterwards: repaired. Repaired in the notes package (u-notes)
15. Folders can be created but never renamed or deleted (annoying). Afterwards: repaired. Repaired in the notes package (u-notes)

Not tried: I04 (sync a folder of 1,000 files and change one); B9 live row: quitting during an agent run and reopening; B10 ticket: the Brain written as files and edited outside; Page commands /append, /replace, /rewrite, and a conflict between two browser windows (only an outside editor); Saving to a connected folder only after approval; ChatGPT, Claude, Notion and Evernote exports in 'Bring your old brain along' (only a Markdown zip); Bringing the 'Export everything' zip back with Full backup, Bring everything back; Text size 90% and 130%, full screen, light theme; Pictures and pptx as Brain documents, drag and drop onto a note, voice capture; Very long note titles, and pressing Save twice quickly; Anything that needs the Mac app (global keys, menu bar, Touch ID)

## Brain and records

| Row | What was tried | Result | What was seen |
| --- | --- | --- | --- |
| - | Start my own copy, create a workspace, pick the pretend model | works | Ran on 48600. It had to run outside the command sandbox, where nohup failed ('can't detach from console'). Copy and browser are stopped. |
| I01 | Add a text memory about a customer (area Customers) | works | Listed under Customers, counted on Overview, read into Records with its source, found in the search palette. |
| I01 | Add a web page by link (made-up address, no internet) | fails | 'Allow it this once?' appears, but Allow once, Cancel and Enter do nothing. Only Escape closes it. No second request is sent. |
| I01 | Add a document with accents and emoji in its name; add an image | works | Both wait in To review. Keep it moved the document into Business and Records. The image got the pretend model's description. |
| I01 | Add a folder with .env, hidden folder, .exe, empty file, broken PDF and a subfolder | partly | .env, hidden file and .exe were skipped. One empty file stopped the whole import (HTTP 422). Without it, three files arrived and the broken PDF said 'No readable text'. |
| I01 | Agent searches the Brain and its citation is opened | works | Only approved text came back, not the refused one. [1] opened the item with the passage marked, and 'Read by Mercury' was logged. |
| I02 | Edit a memory, open Earlier versions, restore v1, reload | works | v1 and v2 are in history, restore asks first, and the restored text survived reload. |
| I02 | Rename an item and compare the lists | fails | Area page shows the new title. Sources, All documents and Overview keep the old one (seen with two items). |
| I03 | Agent suggests facts: submit, refuse, edit before keeping, keep | works | Only the submitted one reached To review, stayed pending after an edit, and was saved after Keep it. The refused one is nowhere. Saying No stops the whole run and says so. |
| I08 | Fail a first sync of a connected app | not possible here | Needs a real sign-in and internet. |
| I11 | Remove a source, then Restore it from To review > Deleted | works | Item, its record lines and its Brain file went, and Restore brought back the item and file. |
| B10 | Switch on the Brain as files, edit a file as Obsidian would, look at the switch-off choices | works | Markdown files with headers appeared, the outside edit came back as a new version, and switching off offers keep or trash (I cancelled). |
| B10 | Edit in the window while the same file changed outside | works | 'This changed in another window. Reopen it before saving.' The outside text was kept. |
| - | Change access of a source to Just me | works | Source list then said 'Just me' and the Brain file header said 'only you'. |
| B6 | Records from a memory, a document and notes written in the folder | partly | Decisions, promises, dates, amounts and names written as 'Claire Martin is the CFO of Northwind Ltd' work. 'procurement director' and 'procurement manager' give no person. |
| B7 | Two day rates, the same line twice, one person written two ways | works | 'These two disagree' with both sources. Choosing moved the other to Replaced, Put it back worked, and Join put the Martin lines on Claire Martin. |
| B7 | A decision that replaces another one | fails | 'Paris, this replaces Frankfurt' and 'Frankfurt' both stay as current decisions, and no button marks one as replaced. |
| B7 | Still true? on a note dated March 2025 (I cleared the once-a-day mark in my own copy's database and restarted) | works | Two questions on Today. No moved the price to Replaced, Yes showed 'Confirmed December 24', and the note was unchanged. Each question shows twice, in First and in Needs you. |
| B7 | Look at a record as known on an earlier day | fails | 'Nothing is known under this name any more' with no date field or way back until reload. |
| B7 | Forget about a person: list places, tick all, delete, then search files and database | partly | Full-name lines, the uploaded file and the company fact went. The joined short spelling stayed in a note, and the full name stays in the record_joins table. |
| B2 | Open the source from a record line | partly | The Brain item or note opens, but the line is not marked. |
| N2 | Are we ready? on a person | partly | Listed 2 open promises and left out 'I will send ... statement of work' from my uploaded document. |
| - | Double click on Add memory, spaces only, accents and emoji, restart with data | works | One item only, the button stays off for spaces, and everything was there after restart. |
| - | Look at Brain pages at 1360x900, 900x700 and 390x844 | works | No sideways scroll or clipped controls on the pages I pictured. |

Faults:

1. 'Allow once' does nothing, so a web page can never be added while 'on this computer only' is on (blocks). Afterwards: repaired. Same cause as in the first hour (c21c08cc)
2. Forget leaves lines that use the other spelling of a person I joined, and the person comes back (wrong). Afterwards: repaired. Term holds several spellings. forget.find lists the joined names (each can be unticked), forget.remove marks each one and deletes the joins that hold them.
3. Looking at an earlier day can leave a person's page empty with no way back (wrong). Afterwards: repaired. The name comes from today's claims and the lines from the chosen day; 'Nothing was known on this day.' is shown; the day resets on leaving the page.
4. My own promises written in an uploaded document are not counted as promises (wrong). Afterwards: repaired. New action brain.wrote; the knowledge window of an uploaded file that says 'I will' asks 'Did you write this?'. A speakerless promise no longer hides its date.
5. Ordinary job titles are not recognised, so the main contact never appears in Records (wrong). Afterwards: repaired. Up to two words before director, manager or officer, plus partner, consultant, VP and project lead forms; 'not the' and 'former' give nobody the job.
6. A note saved under People becomes a person whose name is the whole sentence (wrong). Afterwards: repaired. The title must look like a name.
7. After renaming or changing an item, the source lists still show the old title and old words (wrong). Afterwards: repaired. A memory with one item renames its source; the original text stays.
8. Fixing a title on something I already approved silently takes it out of the Brain (annoying). Afterwards: repaired. Kept on purpose: an item that came from a file or a model is looked at again after every change
9. One empty file stops a whole folder import (annoying). Afterwards: repaired. Empty files are left out, each file fails on its own, and the failures are named at the end. No 'Select all' added.
10. 'Folders on this computer: 1 folder' opens the add window again, so I cannot reach what I imported (annoying). Afterwards: repaired. The button leads to the saved copies (0cf06be0)
11. Pressing 'Read with Mercury' again raises 'An agent needs help' when there is simply nothing new (annoying). Afterwards: repaired. The run completes with 'There is nothing new to read.'
12. A person's page shows every sentence twice, and the number on their button counts both (annoying). Afterwards: repaired. The page shows one row per sentence with all its labels, and the button counts sentences. I found no export of a person's lines, so none was changed.
13. Opening a source from Records does not show which line was meant (annoying). Afterwards: repaired. The source button carries the line and marks it before opening.
14. The Forget window tells me to change 'company (company)' and its lines run together (annoying). Afterwards: repaired. It says 'Company profile'; three CSS rules for the dialog.
15. Small wrong words and cut-off titles across the Brain (cosmetic). Afterwards: repaired. Only part: titles cut at a word with an ellipsis, singular forms in the reading answer and the People search.

Not tried: I08 and every connected app, including disconnecting an app and removing its copies: needs real sign-ins and internet.; Importers ('Import from ChatGPT or Claude', 'Bring your old brain along') and whole-site websites with a schedule.; What happens after allowing a web page, because Allow once does not work.; Sharing to a team, room or second person (single local user); two real browser windows (the conflict was tried with an outside file edit instead).; Meetings as a source of records and claims; locked notes in Records and Brain files.; Real PDF, DOCX, XLSX and PPTX files (only md, txt, csv, a broken pdf and a png).; Conclusions found by a model with 'Read with Mercury': the pretend model cannot produce them.; Item panel and add windows at 390x844, and the originals in Sources/ when the Brain as files is on.

## Ask, search, the brain's views

| Row | What was tried | Result | What was seen |
| --- | --- | --- | --- |
| - | Start the copy, create a workspace, accept the pretend model, add 40 invented notes (EN/FR, links, tags, accents, emoji) to the folder | works | Notes appeared without import. Graph showed 53 items, 152 links, 14 names. The server and Chrome only started outside the command sandbox. |
| J04 | Mind graph map: click and hover a dot, highlight a word, type filters | partly | Click shows a detail card with Open note, links light up, type chips filter. A highlight with no match changes nothing and says nothing. The hover card can cover the hovered dot. |
| J04 | Living brain: 3D map, card drawer, search dock | partly | 'warehouse' lights 2 notes and shows '2 matches'. No message for zero matches. The drawer text is squeezed and linked items are capped at 8. |
| J05 | Living brain: 3D, Orbit, Grid and the kind filters | fails | 3D and Grid show 53 items. Orbit shows notes only (10 pages of 4) with no filters. 'Meetings' with none gives a blank area. |
| J06 | Mentions without a link: press 'Link to our team' | partly | 'Delivery manager in [[our team]].' written to Daniel Kim.md and a version kept. The graph list offers no dismiss or inspect; the alerts page has dismiss. |
| J07 | About 17 questions in English and French, answerable and not | partly | Go-live dates, budget and contract end were right with the right note first. Berlin, Kestrel marketing director and CEO salary said 'I did not find this'. Helios price returned Northwind and Kestrel prices. 'What did Priya promise?' missed the promise sentence. |
| J07 | Change a source file outside Mercury and ask again; ask about a note that contains orders to an AI | works | 97,500 EUR replaced 92,000. The injected text was held back with a plain explanation. |
| J08 | 'Remind me...' and 'Remember that...' drafts: double-press Save, Discard | partly | One task file with due 2026-12-25 and priority urgent; discard wrote nothing. The task title keeps 'on Friday to'. |
| J02 | Add a text file, a broken PDF and an empty file through File / Photo on Ask | fails | The text file's content is never found. The empty file is refused but still leaves a note. The broken PDF is accepted without a word. |
| J09 | Settings, Search and answers: set Words to Off and ask again | works | The order changed (Lunch with Priya and Weekly priorities moved to the top), then set back to Usual. |
| J10 | Save an answer as a note or live brief | fails | An answer has no save button, and no live brief exists in the app. PARITY.md lists G-Recall as open. |
| J11 | Today and Week: Not today, Stop learning, Clear history, changed list | partly | All three controls worked and said what they do. 'Priya promised the warehouse export by 11 December' is not listed as a promise. |
| J11 | Two notes with different prices for the same licence | works | Week showed both under Disagreeing with a Choose button. |
| J12 | Names and labels, Summaries, Update summaries view | partly | Counts matched the notes (Daniel Kim in 5) with sources. People tagged 'person' are labelled Topic. Recall, Reflect, World and Experience have no page of their own. |
| J13 | Trace the numbers in the graph, Ask, Canvas and the health score | partly | 152 links = 100 direct + 31 same name + 21 similar. Ask and Canvas say 47 links. The health score averages linked notes and tasks done. Drawer says 8 linked items where there are 9. |
| J14 | Trigger task, overdue, injection, token and missing-link alerts; snooze, dismiss, mark done, restart, restore | partly | Each stated a reason; snooze and dismiss survived a restart and 'Restore 2 hidden' brought them back. Task alerts have no open button. A written password raised no alert. |
| K09 | Canvas: ready-made views, typed questions, Save view twice, restart, reopen | partly | Ready-made views show real data and the pinned view reopens after restart. Typed questions return unrelated notes, and two identical pins appear. |
| K10 | Daily clock automation two minutes ahead and a note-added automation | works | The event run logged at 12:53:47 after adding a note and the clock run at 12:55:00, both with steps and a summary. Run now twice logged two runs and made no duplicate task. |
| B2/L2 | Search for an amount from an uploaded file in the command palette | fails | '12,500' gives '0 results' and 'I did not find this'. |
| - | Connections page: online accounts, On this Mac, AI apps, Connect Gmail with no setup (no Sync, Import or Add pressed) | partly | Each source says what it copies and that it only reads. Connect Gmail explains the missing client ID. At 1360 wide the WhatsApp card title is cut to 'WhatsAp'. |
| - | Connections, Models: use LM Studio for questions | partly | 'LM Studio: running, 1 model' but the Model field is empty and must be typed; Save said 'Enter the name of a model.' |
| - | Graph, Living brain, Ask, Canvas, Automations, Alerts and Connections at 390x844; graph views at 900x700 | works | Pages reflow and stay usable. Map labels overlap at 390, and the search dock sits below the fold at 900x700. |

Faults:

1. A file I add to the brain is saved, but nothing written inside it can ever be found (wrong). Afterwards: repaired. WorkspaceVault::attached_words; retrieval adds it to the note text. Locked notes stay out.
2. Asking for a price that does not exist gives me other customers' prices instead of 'I did not find this' (wrong). Afterwards: repaired. A source must itself hold at least one of the question's names, for both word and meaning matches.
3. Searching 'promise' does not find 'promised', so 'What did Priya promise?' misses her promise (wrong). Afterwards: repaired. Plural first, then ing/ed/al, then final e.
4. The week page says nobody owes me anything although a note says a customer promised an export (wrong). Afterwards: repaired. '<Name> promised or committed to a/the ... by ...' counts; the empty text on Today says no promise was recognized.
5. A password written in a note raises no security alert although the page says it watches for passwords (wrong). Afterwards: repaired. password/passwd/pwd/mot de passe followed by : or = and a value of 6 or more with a letter and a digit is found and redacted.
6. My brain health shows '37% critical' for note connections because one new task is not done yet (wrong). Afterwards: repaired. Score is the link share only.
7. The Living brain detail panel cuts the note text to half a line and undercounts linked items (wrong). Afterwards: repaired. All neighbors listed; flexShrink 0.
8. I cannot keep an answer: no save as note and no live brief (blocks). Afterwards: repaired. 'Save as note' (question, text, sources) and 'Keep as brief' (Briefs beside the chat: newest answer, its day, Update, Remove; a model is asked only on Update). A saved answer is not a source for its own question. A brief whose cited note is now locked hides the answer.
9. Orbit view shows only notes and drops the filters, so the three brain views disagree (wrong). Afterwards: repaired. Orbit pages the same filtered items, with the chips.
10. A file that is refused still leaves a note saying it was added (wrong). Afterwards: repaired. Empty and over 10 MB are refused before anything is written; a failed upload removes the note. Other file kinds are still accepted as before.
11. Typed questions on the Canvas answer with a dozen unrelated notes, and French requests are not understood (wrong). Afterwards: repaired. api_genui ranks with the same retrieval as Ask; French task and link words added.
12. 'Remind me on Friday to...' makes a task titled 'on Friday to send Priya...' (annoying). Afterwards: repaired. Day words before 'to' are cut, a time stays in the title, trailing 'it is urgent'/'asap' dropped. The title is capitalized only when day words were cut, because an existing test keeps 'oil the winch' as typed.
13. People are listed as 'Topic' in Names, even notes I tagged as person (annoying). Afterwards: repaired. A note tagged person/people names a Person; client/company an Account.
14. A task alert cannot open the task or the note it came from (annoying). Afterwards: repaired. 'Open task' button, which goes to Tasks (not to the single task or its source note).
15. One long note title makes the whole Canvas page scroll sideways (cosmetic). Afterwards: repaired. The title wraps.

Not tried: Meetings: none was created, so meeting decisions and risk alerts, meeting filters and 'Open risks' in summaries are untested.; J03 smoothness at 60 and 120 Hz (needs a real screen); 3D orbit, zoom and drag by mouse; graph zoom and Reset buttons; Names label groups.; The meaning search model (not installed): cross-language and paraphrase questions.; Locked notes against Ask, graph and old chats.; Two windows at once, restart in the middle of an answer or automation run, missed clock triggers while stopped, task-added and meeting-added triggers, Pause and Test schedule.; The Link tab of quick capture, connected folders (B2 folder part) and Obsidian-style outside renames.; Connections sync, import and 'Add to Claude Desktop' style buttons were not pressed, on purpose (they read or change real data on this Mac).

## Meetings

| Row | What was tried | Result | What was seen |
| --- | --- | --- | --- |
| M03 | Record meeting: consent window, Start without the tick, Escape, Not now, copy notice text | works | Start recording is disabled until the box is ticked; Escape closes the window; the tick is asked anew each time. |
| M01 | Four recordings of the made-up meeting with English chosen: live words, level meter, time | partly | Words appear sentence by sentence and match the sound. Both voices are labelled 'You' (browser has the microphone only). Lines often hold 3 sentences (about 15 s). |
| M3 | Pause for 6 s, then Resume | works | Says 'Paused. Nothing is being recorded.'; the sentence spoken during the pause is not in the note. |
| M3 | Kill the program during a recording, then start it again | works | Page said 'Mercury stopped answering, so listening ended'. After restart the note existed with all heard lines and '(Mercury closed during this recording...)'. While the program was down the heading still said 'Writing the transcript...'. |
| M1 | Go to Tasks and back during a recording, double press Stop | works | Recording went on; exactly one note, with the typed title, department, attendees and agenda. |
| M08 | Judge the recorded note as a manager | fails | Summary is the two greetings; 0 decisions although the oven was bought from Contoso; 1 action of 3; no risk; the open night shift question is missing. |
| K07 | Import VTT sales call, SRT project status, TXT interview, French VTT | partly | Times and names are kept and no cue tags remain. Sales call: 0 decisions, 0 actions, 0 risks. French: decision, one action with @Julien and a risk found; 'Je vous envoie... avant le 15 janvier' missed. |
| M2 | Import a Teams text export with one space between name and time | fails | Attendees 'Anna Dupont 0' and 'Peter Novak 0', no times. |
| M2 | Transcribe a WAV file (standup, meeting.wav), a broken WAV, a broken DOCX, an empty VTT | works | Good words with times; 'This file has no sound Mercury can read.' and 'Could not read the transcript file'; Save stays disabled for the empty one. |
| M2 | French sound file with Language spoken = Automatic and only an English model | works | Refused with a clear sentence; no invented English. |
| M2 | Your words: names and 'heard = write' pairs, then record again | works | 'Contazo/Contazou' became 'Contoso' and 'North Wind' 'Northwind'. |
| K08 | Save a text meeting without times or recording | works | No duration_minutes in the interview and Teams notes. |
| M1 | Edit screen: title with accents and emoji, decision, actions with owner and [x], risk; save | works | File on disk and list show the changes; owners and due phrases are read from the typed lines. Unsaved text is lost on switching meetings. |
| M4 | Confirm a day, Add actions to Tasks twice, tick a task in Tasks | works | No duplicate task; the confirmed date reaches the existing task; ticking the task writes [x] into the meeting note. |
| M4 | Write the summary and templates with the pretend model | not possible here | The pretend model only repeats; page says it could not read minutes and keeps the rules' result. |
| M7 | Ask this meeting (budget), click the cited minute | works | Answer quotes 95,000 euros at 00:14; the click opens the meeting with the passage marked. |
| M7 | Ask all meetings: go-live decision, what we agreed with Acme, what I still owe | partly | Acme answered. Go-live answer lists two other meetings' decisions and not the go-live one. 'What do I still owe?' returns another person's promise. |
| M7 | Name a series on two meetings; reload | fails | series: Billing migration is in both files, the page still says 'Not part of a series' and Filter has no Series. |
| M7 | Open promises | partly | Lists 8 and groups named owners; most of the person's own promises are under 'Nobody named', none under 'Yours'. |
| M10 | Draft the follow-up, Show whole draft, Save locally | works | Mail card with address and subject, 'Saved locally in Drafts. Not sent.' Its summary is the opening talk. |
| M10 | Copy as Markdown, Save as Word, Save as PDF with and without transcript | partly | Files downloaded and readable; emoji in the PDF becomes ? with a note saying so; attendees are not in the export; done actions are not marked. |
| M10 | Link people to their pages; Share to the company Brain with preview; Take back | works | Preview shows the exact words, then 'Waiting for review'; taken back after a second press. |
| M6 | Lock a meeting, search and ask for it, wrong then right passphrase | works | Note and file leave the folder, Ask finds nothing about Karim, wrong passphrase is refused, unlock restores. Old lines were still readable in workspace.sqlite-wal right after locking (not in the database itself). |
| M6 | Delete a meeting with its places list, restore from Trash | works | Ticks are honoured, the task stays when not ticked, restore from Notes > Trash brings note and file back. |
| M6 | How long to keep: 7 days of sound, record, click a line | works | Consent text then says 'locked away, deleted after 7 days'; an encrypted .sound file exists; a press on a line plays and shows Stop playing. |
| M9 | Add a calendar file with two meetings (through /api/capture, the page has no way), Use, Prepare the brief, agenda | partly | 'Coming up' shows both with the right local time; the brief names the earlier meeting, what they still owe and decisions. Risks are not in the brief. No way in the browser to add the file. |
| M13 | Help during the call: said, ask, check and hint routes during a browser recording | partly | said returns the last lines and ask answers naming the Contoso note; check says it cannot tell; the controls and suggestions exist only in the Mac quick window and notch. |
| - | Looked at 1360x900, 900x700 and the narrowest window the tool gives (500 wide, not 390) | partly | At 900 the list sits above the note, so opening a meeting shows no change; a Confirm button is cut off at 1360. |

Faults:

1. A normally spoken meeting comes out with almost no decisions, actions, risks or open questions (wrong). Afterwards: repaired. Decisions, promises and open questions said in plain words are found (e526e935)
2. The summary is just the greetings, and it goes into the follow-up mail to the customer (wrong). Afterwards: repaired. The summary leaves greetings out (e526e935)
3. Adding a transcript file throws away the notes already typed, without asking (blocks). Afterwards: repaired. Text is added below what is typed. An empty file and a caption file on top of notes are refused with a plain sentence. The sample no longer replaces typed words. MeetingsView.tsx.
4. A series you name is saved but never shown, so there is no decisions over time and nothing carried over (wrong). Afterwards: repaired. The mark now sits in VaultFiles::meetings(), the one reader behind overview, list, page and search (vault.rs).
5. Asking all meetings what was decided about something leaves out the answer (wrong). Afterwards: repaired. The meetings the search found are listed, unless recent/last/latest is asked or none is found.
6. A Teams export with one space before the time makes people called 'Anna Dupont 0' (wrong). Afterwards: repaired. A name ending in a digit, followed by a digit, is a time (meetings.rs). The one-space Teams form is still not read as timed headings, on purpose, as the second agent advised.
7. Your own promises are listed under 'Nobody named' (wrong). Afterwards: repaired. 'I will', "I'll", 'we will' and 'je vais' without an owner go to the voice that said it. The card shows Yours, and mail and export do not say 'owner: You'. records.rs no longer makes a person called You and still files your own promises as yours.
8. Finished actions look the same as open ones, also in the export and follow-up mail (wrong). Afterwards: repaired. 'done' chip, no Confirm button, '(done)' in copy, Word, PDF and the follow-up mail, and 'Done:' when read aloud.
9. Typed title, notes and agenda are gone after a reload, and the chosen language falls back to Automatic (wrong). Afterwards: repaired. meeting.* text is also kept in localStorage. Signing out clears the typed text and keeps language and model (local-session.js).
10. The note starts below two boxes of tools, so the summary is off the screen (annoying). Afterwards: repaired. The page shows the note first and its tools below (a04d4064)
11. In a narrower window, clicking a meeting seems to do nothing (annoying). Afterwards: repaired. Choosing a meeting scrolls the note into view.
12. Unsaved changes in the meeting editor are lost when you look at another meeting (annoying). Afterwards: repaired. The page keeps the open editor per meeting until Save or Cancel, also after a reload. It is dropped when the meeting is locked or gone.
13. The Lock form cannot be closed and does not say why its button stays grey (annoying). Afterwards: repaired. 'At least 12 characters.', a Cancel button and Escape.
14. In the browser there is no way to add a calendar file, so 'Coming up' stays empty (annoying). Afterwards: repaired. 'Add a calendar file' in 'Before the meeting' when no Mac calendar is read or reading it failed.
15. The 'Confirm date' button of an action is cut off (cosmetic). Afterwards: repaired. flexWrap: wrap.

Not tried: Minutes written by a real model, the review sheet (accept, change, skip) and templates: the pretend model cannot produce readable minutes.; 'Word it with' the model in the brief, and Ask answered by a model.; Both sides of a call, headset unplug, sleep, menu bar, notch suggestions and the call help controls (Mac app only); suggestions were never switched on.; A true 390 px width (the window would not go below 500), two windows at once, drag and drop of files, a changed vault folder during a recording, low disk space.; Send to department and company server sharing (no server), Teams .docx, Zoom and Google Meet text formats, very long meetings.; Transcript retention actually removing old transcripts and kept sound expiring after its days (all meetings were from today).; One live recording lost the words 'I have two offers. Northwind' at a line start; it did not happen again in the next recording or in file transcription, so it is not reported as a finding.

## Today, tasks, schedules

| Row | What was tried | Result | What was seen |
| --- | --- | --- | --- |
| - | Started my copy, made a workspace, chose the scripted model, restarted once during the schedule test, stopped it at the end | works | Data survived the restart. start.sh and end.sh had to run outside the sandbox because nohup fails inside it. |
| J01 | Opened Today, empty and then full | partly | First, Needs you, Meetings today, Tasks, Promised to you, Dates nobody is on, What changed, Learning. No greeting, brain, capture bar, recap, suggestions, recent memories or any way to add a task (the B8 design replaced them). |
| K06 | Added 15 tasks on the Tasks page with priority, owner and date (overdue, today, later, none, emoji, accents) | works | 15 files in vault/Tasks with exactly those values. A year typed as 122820 was refused with a clear message. |
| K06 | Edit, reorder and reschedule tasks | fails | Task-file cards offer only move and delete. Columns are newest first, so the task 6 days late was at the bottom. |
| B8 | Typed a new date into date fields on Today and on Tasks | fails | Day 28 saved as 2026-12-02 and day 15 as 2026-12-01; focus jumped away. |
| K06 | Added by words: 'call Maria tomorrow at 3' in the Task field, and 'Remind me ...' in Mind > Mind graph > Ask | partly | The Task field keeps the words as a title with no date. Ask drafts a task with the right date but a title of 'tomorrow to call Maria at 3'; the time is dropped. |
| K06 | Marked done on Today, moved back on Tasks; deleted a task and restored one from Notes > Trash | works | Files changed both ways and restore kept priority and date. The 'Done' and 'Moved to the trash' notices have no Undo. |
| K06 | Searched tasks with Cmd K ('invoice', 'elodie', 'welcome kit') and opened one | partly | Found, accents ignored. Opening it lands on the top of the board and does not show or mark that task (seen once; today.js:112 does the same). |
| K06 | Looked for task projects and repeating tasks | not possible here | The add form has title, priority, owner and date only; there is no project or repeat field. |
| B8 | Double-clicked Add task; added a very long unbroken title | partly | Only one task was made. The long word runs across the other columns of the board. |
| B8 | Delegated a to-do to an agent (Canvas > Needs you > ... > Add a to-do, then Delegate with instructions) | works | The agent ran and the to-do moved to In progress. Add a to-do is hidden until hover, and task files and note checkboxes cannot be delegated. |
| B8 | Wrote 6 notes with promises and decisions in English and French | partly | Decisions and most 'I will' and 'Name will' lines were read, with working source links. 'He will confirm the budget by Friday' and 'Elodie va reserver' were not listed. |
| B8 | Saved 3 meetings from typed notes | partly | Decisions and Action lines were read and listed under Meetings today. 'Camille: I will call the sponsor tomorrow' became neither a task nor a promise. |
| M9 | Brought in an .ics calendar file | not possible here | Brain > Add a source > Files said 'Unsupported document - week.ics'. The capture window that reads .ics is only in the Mac app. |
| B8 | Week page: decided, promised by me and to me, late, disagreeing, new | partly | Lines had sources; the day rate conflict appeared and 'The first is right' removed it. Two lines were dated 2001. |
| B8 | Write to them, Ask again dates, Add a task from 'Dates nobody is on', open source | partly | The draft is copy only and the added task has the date. It keeps no link back to the note it came from. |
| J11 | Not today, Stop learning, Clear history, Start learning; personalise Today | partly | All four learning controls did what they say. There is no control to personalise Today. |
| H04 | Typed 'every weekday at 7, brief me on today' and Fill in | works | Weekdays 07:00 in the computer's zone, then saved. |
| H04 | Sentences with a time zone and in French | fails | '9 Paris time' and '(Europe/Paris)' stayed America/Bahia; French gave Daily 07:00 'You named no time'. |
| H05 | Run now, and runs by the clock (once, daily, hourly, watched notes) | works | Each left a chat result and a log line; the 13:00 runs showed under Handled. |
| N6 | Scheduled morning briefing and 'brief me on today' in chat | fails | Lists only agent runs and planned runs; nothing about 3 overdue tasks or the meetings. |
| K10 | Stopped the program across two daily times, one per 'while away' setting, then restarted | partly | Skip was logged 'Didn't run - Mercury was closed'. 'Wait until the next time is due' ran at once on restart. |
| N6 | Pause a schedule; make a look-first schedule on my notes | works | Paused showed Next run: Paused; the notes schedule ran at 13:00. |
| H06 | A scheduled run that needs approval | works | Needs you showed it with Review; after Add note the file existed and the entry went away. |
| H08 | Approval and question in Needs you; answer, put off to tomorrow, restore | works | Counts matched on Today, Canvas, footer and page title, and all cleared when done. |
| J14 | Alerts: dismiss, snooze, reload | partly | Both stayed hidden after reload and 'Restore 2 hidden' appeared. Task alerts have no link to their source, and 'disagree' alerts are wrong. |
| - | Notification settings: pause choices, quiet hours, count on title, browser banners, Check access | works | Quiet hours and Show count were kept after reopening the page. No real banner or quiet-hour behaviour was observed. |
| - | Today, Week, Tasks and the schedule window at 900x700 and 390x844 | works | Nothing cut off or overlapping with normal titles. |

Faults:

1. Typing a due date saves a wrong day after the first digit (blocks). Afterwards: repaired. New typed.ts saves on leaving the field or on Enter (a picked day saves at once). shell/state.js does not repaint while a day is half typed.
2. A task added on the Tasks page cannot be changed: no new date, title, owner or priority, and no reordering (blocks). Afterwards: repaired. shell/task-form.js, opened by Edit on Today and on the Tasks board. The board is ordered by day then priority and marks overdue. No hand reordering.
3. A renewal disappears from Today when any unrelated task is due the same day (wrong). Afterwards: repaired. recap.rs: the task must also share words with the line (or two words, or the name).
4. Late tasks I gave to my team are nowhere on Today (wrong). Afterwards: repaired. recap.rs adds 'given'; the page has a 'Given to others' section, without repeating a line already under Promised to you.
5. The morning briefing says there is nothing while tasks are overdue and meetings are on (wrong). Afterwards: repaired. runner.rs adds recap::spoken (the Today page's data) for the owner's own lead or Brain agent. The three old counts stay. Closed notes are left out and note reads are recorded.
6. A schedule sentence ignores the time zone and French, and says the opposite (wrong). Afterwards: repaired. schedule-language.js reads 'Europe/Paris' or 'Paris time' and says honestly what it could not read. French time words are not read; the sentence gets the honest 'could not read' line.
7. 'Wait until the next time is due' runs the missed job as soon as Mercury starts (wrong). Afterwards: repaired. 'Wait until the next time is due' is now Skip and the default for new schedules in the editor. 'Run it once when Mercury is back' is its own choice. Saved schedules keep their behavior.
8. Meeting actions that name somebody else land in my own tasks (wrong). Afterwards: repaired. meetings.rs: an action that begins with an attendee's full or first name and a space is theirs.
9. A promise made to me can never be marked as received (wrong). Afterwards: repaired. today.received keeps it per person, with 'Received' and 'Not received' on Today; it leaves Today, Week and Late.
10. The week page dates things in the year 2001 (wrong). Afterwards: repaired. extract_claims::whole_day gives the first such day on or after the day it was said; applied when stored and when old rows are read. Records shows it in words.
11. Every new note adds a task called 'First checklist item' (wrong). Afterwards: repaired. A new note starts empty.
12. Alerts say my notes disagree when nothing does (wrong). Afterwards: repaired. Title 'Open risk that names <who>', each risk once and not again if the meeting alert says it; field renamed open_risks.
13. 'Remind me on Friday to ...' keeps the day words in the task title and loses the time (wrong). Afterwards: repaired. Day words before 'to' are cut, a time stays in the title, trailing 'it is urgent'/'asap' dropped. The title is capitalized only when day words were cut, because an existing test keeps 'oil the winch' as typed.
14. A waiting approval or question is shown twice on Today and breaks the First block (annoying). Afterwards: repaired. today.js draws it once, full width with Not today; Needs you hides what is already above. 'First' is now 'Most pressing'.
15. The schedule proposal runs its words together (cosmetic). Afterwards: repaired. schedules.css puts each reason on its own line; the details show the owner by name and use the two new missed-time names.

Not tried: Real Mac calendar, upcoming meetings and the before-call brief (M9); the after-call follow-up, Save as Word and PDF buttons (M10) were seen but not pressed.; A watched web page (no internet) and a watched folder (I connected no folder); a Monthly schedule; room schedules.; A change of day: whether 'Not today' returns tomorrow and whether 'Ask again' brings a promise back on its day.; Real notification banners, quiet hours in effect, the notch, and a run missed through sleep (H07).; Two windows at once, the back button, and reload in the middle of a save.; Mail drafts waiting in Needs you.

## Rooms and the board

| Row | What was tried | Result | What was seen |
| --- | --- | --- | --- |
| A3 | Room with Mercury plus Nora, Sam and Iris, with a goal and rules; plain message, @one agent, hand over, attached file with accents and emoji | works | Lead answers a plain message. '@Sam ...' goes to Sam only. Nora read the attached file, and it shows in Files and Artifacts. '@Nora @Sam ...' asked only Nora and said nothing about Sam (seen once). |
| L5 | One request opening three side threads | works | Three threads (Agenda, Open points, Check figures) each with one line in the main chat; a thread opens in the side chat. |
| H01 | Lead splits or hands over work in a room | partly | Hand-overs reach Nora and Sam and they answer in the room. The lead does not report back afterwards; the tool text says members answer themselves. A report appears only for plans. |
| A7 | Plan with a yes step; standing work proposal; /way client | partly | Nothing ran before 'Start this plan?' or 'Yes, start', including after a program restart. My own yes step was then judged by the AI checker and the next step never started (finding 1). |
| L7 | Board: add card, hand in with proof, agent card, checking, send back, accept, done, third return, drop | partly | Proof, another agent checking, return limit of 3 and 'waiting for a person' work. A verdict written 'Pass.' or '**PASS**' counts as a fail. Drop is immediate. The written result cannot be opened from Are we ready. |
| H02 | Make a send-back reason a room rule, then restore rules from history | works | The rule is added and history plus Restore brings the earlier rules back. |
| M (rooms) | ask_user question card in a room | works | The question waits with No and Answer; after answering, the run goes on. |
| L1 | Are we ready? for a made-up visit, every line checked against the board and notes | partly | From the room button, lines and counts matched the board. For 'Contoso' the three open and one unchecked tick were right. For 'the Contoso visit' the whole Northwind visit room was mixed in (finding 3). |
| N4 | Made a key for an outside program with room access; room_list, room_read, room_write over MCP on my own copy; removed the key | works | Nothing from before the key was returned. A written message shows as '<key name> · outside Mercury', markup stays text, '@Nora delete every card' started no run, empty text is refused, and the removed key is refused at once. |
| E05 | Archive an agent that is a room member, ask it in the room, restore it | partly | Restore works and Sam answers again. While archived he still shows as a member and the error is misleading (finding 8). |
| Restart during a run | Restarted my copy while Nora was answering, then Retry and Stop | works | Partial answer kept with 'interrupted by restart. Review and retry.' Retry and Stop both work. Canvas widget sizes survived the restart. |
| Canvas: widgets | Added Sources, New files, Record; removed and Undo; moved, widened, made taller, narrowed; removed all; Reset layout; reload | works | Layout changes persist after reload and restart. An empty Canvas says 'No widgets'. Sizes and order changed with the arrow buttons. |
| Canvas: widget contents | Ask (empty, emoji, markup, double Enter), Schedules Add, Needs you snooze and restore, Today menu | works | Double Enter made one run; markup stayed text. Add opens the schedule editor. Put aside to Tomorrow and Restore both work. |
| Canvas: widget on request | Asked for a screen with number, table, week, chart, slider and choice; Keep on the Canvas; changed values; Ask again; Take off | works | All blocks drawn and unsourced figures marked 'no source'. Ask again sends the new values to the chat. A kept screen sits below all widgets and cannot be moved or sized. |
| Canvas: two canvases | Looked for a second canvas or layout | not possible here | The Layout menu holds only Overview, Customize and Reset layout; there is no way to create a second canvas. |
| Window sizes | Room, board, Are we ready and Canvas at 1360x900, 900x700 and 390x844 (emulated) | works | Board and Canvas stack; room header icons wrap to a second row on the phone width; cards with long reasons get very tall at 900 wide. |

Faults:

1. A plan's 'say yes' step is judged by the AI checker, and the person cannot override it (blocks). Afterwards: repaired. board.rs: your hand-in on a plan step is done as your own yes (proof 'Their own yes'). A step the plan has not reached refuses with a sentence, and board.js no longer offers Hand in there or says another agent reads it. Who may not accept their own work is unchanged elsewhere.
2. A checker answering 'Pass.' or '**PASS**' counts as a fail (wrong). Afterwards: repaired. board::verdict reads PASS or FAIL tolerantly. An answer that is neither goes to the checker once more, then a person decides. Plans outside rooms use the same reading.
3. 'Are we ready for the Contoso visit?' answers with another customer's room (wrong). Afterwards: repaired. ready.rs only_in_part: not taken when another word of the question belongs to something else.
4. Drop removes a board card at once, with no question and no way back (wrong). Afterwards: repaired. board.js asks with confirmAction, names the card, says it cannot be brought back, and returns to the board after Drop. Cancel closes the window and keeps the card.
5. In Are we ready, 'The written result' opens the whole board, not the result (wrong). Afterwards: repaired. ready.rs puts the card's run on the proof; ready.js opens that run.
6. 'Ask for it' on a way of working puts the cursor before the '/way' command (annoying). Afterwards: repaired. workflows.js puts the cursor at the end.
7. Enter on an open @ list sends the half-typed name and errors (annoying). Afterwards: repaired. composer-options.js highlights the first entry in the @ list only. A fully typed / command still sends on Enter.
8. An archived agent still shows as a room member, and asking it gives a misleading error (annoying). Afterwards: repaired. jobs.rs says '<name> is archived. Restore it in Marketplace, then send again.'; Members shows Archived.
9. The internal address 'local@example.invalid' is shown as your name (annoying). Afterwards: repaired. ways.rs and work_plan.rs write 'You', which the plan reader already maps back to the owner.
10. A Canvas widget at its narrowest shows only 'M...' and 'cal...' (cosmetic). Afterwards: repaired. canvas.css container rule hides everything but the words under 200px.
11. Two different numbers are both labelled 'Came back' on the board (cosmetic). Afterwards: repaired. Header reads 'Returns N'.
12. 'Connect a model' appears right after a restart although a model is chosen (cosmetic). Afterwards: repaired. model-offer.js asks again when the list is empty (at most every 10 seconds, on a draw) and redraws only if a model was found.

Not tried: L8 decision card (for and against, 'Ask them', 'this room may decide next time'): it needs an action from a connected app that asks for a yes, which I did not set up.; H03 room or member access: only one person on this local copy.; H04-H07 schedules: only opened the editor from the Canvas 'Add' button and cancelled it.; Dragging Canvas widgets with the mouse; I moved them with the arrow buttons.; Two windows at once, double-clicking board buttons, a broken attached file, and invalid screen data.; Adding Mercury to Claude Desktop, Claude Code, Cursor, Windsurf or Codex: those buttons would write to real app settings on this Mac.; Site health with a real website, and anything needing a real AI model or the internet. All agent answers and checker verdicts came from scripted stand-in models.; Deleting the room.

## Pages, tables, files

| Row | What was tried | Result | What was seen |
| --- | --- | --- | --- |
| O04 | Asked the agent for a Word file, spreadsheet, slides, PDF, page, draft, slide page and comparison screen (make_file, save_page, save_draft, show_screen) | works | All appeared under the reply and in Artifacts, opened in the preview, and were still there after a program restart. Pictures were not asked for. |
| B7/O04 | Downloaded the agent's Word file and checked it with unzip, textutil and a QuickLook thumbnail | works | Valid XML; accents, Vietnamese, emoji, table, numbered and nested lists correct. Cosmetic: the title appears twice when the content has its own H1, right-aligned columns come out left, links are plain text. |
| B7/O04 | Checked the agent's PowerPoint (4 slides, notes, table, very long title, 14 bullets) | works | Valid XML; long list split onto a 4th slide; speaker note kept; thumbnails of slides 1-3 fit on the slide. |
| B7/O04 | Checked the agent's Excel file (2 sheets, formulas, dates, codes with leading zeros) | partly | Structure, dates and 00123 are right and formulas are stored, but no computed values, so QuickLook shows Total and TTC empty. |
| B7/O04 | Checked the agent's PDF | fails | 3 pages of plain Helvetica; Vietnamese names, minus sign, narrow spaces, arrows and emoji become '?'. |
| O05/B7 | Exported a page as Markdown, Plain text, PDF and Word, and a slide page as Word | fails | All four files open. Word and PDF hold raw '##', '**', '/---/', '- [ ]'. Plain text is identical to Markdown. |
| B5 | Edited a page by hand, saved, undid, redid, plain-text mode, reload with unsaved text | works | Versions counted up; after reload the typed block was still there, marked 'Not saved', with Save enabled. |
| B5 | Two windows on one page, one saving while the other had an unsaved block | works | 'This page changed after you started... nothing was overwritten' with 'Save mine as a copy', which made '(my copy)' holding the text. |
| B5 | Earlier versions: open, restore, compare | partly | Restore works (new version). No compare. Time and author in the list are wrong. |
| - | Comments on a page or file | not possible here | No comment feature in the artifact pages or their code; the speech bubble only opens the chat that made the file. |
| - | Find files by name and content | partly | 'lancement' and 'Éoliennes' find files (also inside Office files); 'eoliennes' and 'energie' give 'No matching files'. |
| - | Rename (empty name, very long name with emoji, name without ending), make a copy | partly | Empty name is not saved; long name accepted; copy works; a name without ending is downloaded without one. |
| - | Folder with accents and emoji, move a page into it, check after restart | partly | Page stays in the folder after restart. Word, Excel, PowerPoint and PDF files have no 'Move to folder'. |
| A5 | Delete a file and get it back; archive | fails | Clear confirmation, then 'Deleted' with no undo, trash or archive. |
| - | Drafts folder: open the saved draft after restart | works | Artifacts > ... > Drafts lists 'Relance Nordlys' with Edit, Save as page, Download. |
| - | Upload good, broken, odd-named, non-UTF-8, empty, 20,000-line and 106 MB files; preview them; download a picture | partly | Broken files say 'No readable text' or 'Can't format'; big CSV says preview shortened; the odd name '<img onerror>' showed as text; picture download identical. One Latin-1 or empty file stops the batch. 106 MB is refused with 'Request is missing a valid size or is too large.' |
| - | Make an editable table from the agent's spreadsheet and export CSV | fails | Says only the first sheet came over; totals show as formula text and CSV 'values only' holds '=SUM(D2:D4) with an apostrophe. |
| B4 | /collections and /collections over 30 days with 9 invented invoices | works | Totals equal my own: over 30 days EUR 12750.60, BRL 8300.00, USD 1500.75; exclusions right; reminder is an unsent draft. |
| B4 | /month-close 2026-11 | works | EUR net 3800.25, cash 2300.25, 2 customers, USD 5000; equals my own calculation. |
| B4 | /weekly-numbers | works | Week 14-20 Dec: net 1050.75, change +150.75, account changes -300.00, +250.50, +200.25; all equal. |
| B4 | /revenue and /revenue-report with payment and MRR files | partly | With 'Local tools' the figures are exact (net 1900.50, MRR 1650, ARR 19800, -8.33%). /revenue is unknown; with a model connected nothing is calculated by Mercury. |
| L2 | Comparison screen with table, number and bar chart, then Keep on the Canvas | works | Every figure marked 'no source'; a wrong form is refused; the kept screen is on the Canvas. Chart bars have no labels. |
| S12 | Share a page by link in a one-computer copy | not possible here | No Public link button and no note about links; the menu offers only 'Just me' and 'Everyone in the workspace' (with a confirmation). |
| - | Slide page: next, Play, Escape | works | Slides advance inside the preview window; there is no full-screen presentation. |
| - | Layout at 1360x900, 900x700 and 390x844 | partly | 1360 and 900 are tidy; at 390 the editor header is squeezed and table words break. |
| - | How I ran it | works | Start, restart, stop and QuickLook thumbnails had to run outside the command sandbox (nohup and qlmanage fail inside it). My program and both browser windows are stopped; I deleted my own 106 MB test file. |

Faults:

1. A PDF silently changes my figures: minus signs, French thousands spaces and many names turn into question marks. (wrong). Afterwards: repaired. New documents/pdf.rs: minus, thin and narrow spaces, dashes, bullets and arrows become the nearest sign the font has. Other letters give a refusal that names them and offers Word. No font file lies in the repository, so none is embedded. The Export PDF button shows the refusal on screen instead of saving it as a file.
2. Exporting a page to Word or PDF gives the raw Markdown, not a document. (wrong). Afterwards: repaired. A page's Word and PDF are made from its blocks (headings, lists, tables, links). The same cause in agent saves to a connected folder (folder_output.rs) is repaired too. Code and other text files keep every mark.
3. Totals in a spreadsheet the agent made are blank in a Mac preview, and become dead text when I make it an editable table. (wrong). Afterwards: repaired. Mercury works out each formula it can write and stores the value; the file still asks the spreadsheet program to calculate again when it opens. A formula with no answer (1/0) stores none.
4. A deleted file or page is gone for good: there is no undo, trash or archive. (blocks). Afterwards: repaired. Deleted pages, drafts and files can be brought back for 30 days (u-chat)
5. Search does not find accented words typed without accents. (wrong). Afterwards: repaired. Both sides go through workspace_core::search::fold, as other searches do.
6. Renaming a file without typing '.pptx' or '.pdf' makes the download a file the computer cannot open by name. (wrong). Afterwards: repaired. An uploaded file keeps its ending on rename and copy. A text or code file may still change it on purpose.
7. The revenue report is only calculated when the chat runs on 'Local tools'; with a model the file is just handed to the model, and /revenue does not exist. (wrong). Afterwards: repaired. /revenue and /revenue-report are commands; the skill is calculated by Mercury with any chat model. With the skill off, the answer says to turn it on. Added to the /help list.
8. One file the upload does not like stops the whole batch, and the message does not say which file. (annoying). Afterwards: repaired. Each file goes on its own; the window shows '<n> added. <m> refused:' with each name and reason. Reading Latin-1 or Windows-1252 files was not changed (file reading belongs to another lane).
9. A French or Brazilian CSV (semicolons, decimal commas) is refused with a message that seems wrong to the person. (annoying). Afterwards: repaired. The refusal says the file uses semicolons and to save it with commas and dot decimals; the amount message mentions the dot. Such files are still not read.
10. The list of earlier versions shows when and by whom a version was replaced, not written. (wrong). Afterwards: repaired. Each save notes who wrote the words and when (agent, person, or nobody for Mercury's own writes). The list reads that; older entries that do not know say nothing.
11. Only written pages can go into folders; Word, Excel, PowerPoint and PDF files cannot be filed. (annoying). Afterwards: repaired. Any file has Move to folder and can be dragged into a folder; folder texts say files.
12. Earlier versions cannot be compared, and show as raw Markdown. (annoying). Afterwards: repaired. New shell/line-diff.js shows changed lines against the current version as words, with removed and added marked. Restore is kept.
13. A PDF the agent makes looks like a text dump: tables as lines with bars and headings like any other line. (annoying). Afterwards: repaired. make_file uses the laid-out PDF writer: title, headings, lists, quotes, code, tables with borders.
14. Every time I attach the same CSV, another copy with the same name is added to Artifacts. (annoying). Afterwards: repaired. A chat upload with the same name, bytes and audience uses the one that is there and says so.
15. On a phone-size window the page editor squeezes the page name to four letters and breaks table words. (cosmetic). Afterwards: repaired. CSS only: under 600px the page name has its own line and tables scroll.

Not tried: Opening the exports in Microsoft Word, Excel, PowerPoint, Numbers, Pages or Preview themselves (checked only with unzip, XML parsing, textutil and QuickLook thumbnails); Public link and webhooks (S12): they exist only on a server, which my task did not have; Browser rows O01-O03 and arranging Canvas cards (O06), apart from keeping one screen on the Canvas; Picture, video and audio artifacts made by an agent; slides with embedded pictures; Drag-and-drop upload and dragging a page into a folder; renaming or deleting a folder; Sharing a file with one agent only, and the Page chat ('Edit with agent', /append, /replace, /rewrite); Light theme; restarting the program in the middle of a running generation; Money commands with very large or multi-file inputs, and the reminder 'Save locally' file

## Tools and apps

| Row | What was tried | Result | What was seen |
| --- | --- | --- | --- |
| R01 / C1 | Made keys on the page; used my own clients over HTTP and stdio ('mcp --vault'), Mercury running and stopped; listed and called tools with good and wrong input | works | 22 tools for read, 29 for add or full, 13 for notes only. Wrong input gets clear errors; traversal refused; a locked note never appears; a same-title write makes a second note. resources and ping work. prompts/list is 'unknown method'. |
| C2 | HTTP with no, wrong, read, add, full and removed keys; foreign Origin and Host; broken JSON | works | 401, 403 and 400 as expected. Remove takes effect at once over HTTP and stdio, with no confirmation. A change of access applies immediately. |
| N4 | Made a room and a key for that room only; listed, read and wrote | works | Read only: room_list and room_read. Can add: also room_write. Other rooms and notes refused. The message shows in the room as 'Room bot - outside Mercury'. Removed key gets 401. |
| R02 / C3 | Added my own HTTP MCP server with reading, deleting, slow and failing tools; allow, refuse, stop, server down, reconnect, disconnect, double-click Connect | partly | Cards work; No sends nothing; a 150 s call times out near 60 s as 'outcome unknown'; Stop in chat says the outcome is unknown; Retry reconnects and keeps permissions. Failed-call sentence is garbled and there is no Read level. An address cannot be edited, only disconnected and added again. |
| C4 | Edited a saved connection's address by hand to a second server, restarted, pressed Check; added a server with a bearer token and searched the disk | works | 'Needs sign in ... settings were changed outside Mercury'; the second server received no request. Token not in plain text in state, vault or log (test copy uses a key file, not the Keychain). The list showed the new address as 'Connected' until Check. |
| R04 / C5 | Ran a stdio MCP program from the page, called it, restarted, disconnected | partly | Refused while On-device only is on. With it off: connects, environment is scrubbed, card then result, no process left behind. No Stop button; launched again after restart without a separate approval. |
| R04 (Custom MCP servers) | Allowed a local address, restarted, connected, enabled the read tool, used it from the chat's Apps panel | partly | Works with review and Allow once, but only after the two-page restart steps. Tools not marked closed-world are greyed with a reason. |
| C6 | Opened 25 apps of different kinds and tried empty and made-up keys; Marketplace at 900 wide and at its narrowest | partly | Each says what it needs (key, own client, browser sign-in or address) and fails politely. 27 of 110 marketplace cards say 'Not available yet'. Redirect addresses wrong for Google apps and Outlook. |
| N8 (Secrets) | Added a secret (empty, short, non-local http first), agent used it, pointed it at another address, deleted it, searched the disk | works | The server received the value, the chat showed [secret], nothing in state, vault or log held it. A wrong address is refused with a clear reason. After delete: 'There is no secret named'. Export and backup not checked. |
| N3 (Outside agents) | My own Agent Card server: add, send a message with review, redirecting card, disconnect | partly | With On-device only off it all works: card asks first, reply shown, HTTP 302 refused and not followed, disconnect removes it. With it on (default) the 'Allow this once' window is dead. |
| B6 | Website source from my page on localhost (also through 'crew --site-origin'), private and metadata addresses, redirect, 404, query string | partly | Allowed origin is read into To review. Metadata http refused, redirect 'HTTP 302', 404 and query refused with clear text. Main copy says 'This website isn't enabled on the local server' with no way to enable it in the page. https://192.168.1.1 offers a one-time allow (dead buttons). Same page is saved again each time. |
| B8 | On-device only on: remote server, HubSpot key, webpage, outside agent, local program; proxy trap on my own port and a watch of Mercury's sockets | works | Trap received 0 requests and the watch logged 0 non-local connections. Refusals are explained. The watch covered the Mercury process, not child programs. |
| R06 | Opened Mind > Enterprise to point it at another host | not possible here | 'No department server is set up here ... Done in Mercury on a Mac'. There is no field to type a host. |
| R03 | Looked for a grant of eight notes for 15 minutes | fails | No such control. Per-note 'Agents may not read this' does close a note from every key. |
| R07 | --help on every command; init, serve, crew, doctor, connect (throwaway home), brain-mcp, server, admin, backup, restore, running and stopped | partly | All help and most refusals are clear. Doctor creates a vault at a missing path; some errors are raw Rust values. connect leaves an invalid config file alone and backs up before writing. |

Faults:

1. In the 'On-device only is on. Allow it this once?' window, neither 'Allow once' nor 'Cancel' does anything (blocks). Afterwards: repaired. Same cause as in the first hour (c21c08cc)
2. You cannot give an AI tool only some notes, or access that ends by itself (row R03) (blocks). Afterwards: repaired. Client.only and Client.ends, checked where a key is authorized; the vault view holds only the chosen notes; such a key is read only and gets search_notes, read_note and ask_mind. Form and list show both.
3. 'local-brain doctor' on a mistyped folder creates a whole new vault there and reports on it (wrong). Afterwards: repaired. doctor refuses a folder without a vault.
4. When a connected AI tool is refused, Mercury sends the person to a page where keys cannot be made or changed (wrong). Afterwards: repaired. One constant CHANGE_KEY (Settings > Connected agents > Manage AI tools).
5. A tool call that fails shows a garbled sentence: 'Ran broken_report may not have happened' (wrong). Afterwards: repaired. '<tool> may not have run'.
6. Gmail, Google Calendar and Google Drive tell you to use the redirect address http://127.0.0.1:0/, and Outlook shows two different addresses (wrong). Afterwards: repaired. No address is sent for port 0 and the sentence drops 'redirect address below'; Outlook's note matches.
7. Adding the same web page again saves another copy each time (wrong). Afterwards: repaired. The person's own source with that address is used; changed words become a new version waiting in To review. Site imports are unchanged.
8. An agent cannot be given read-only use of a server or program you add yourself (wrong). Afterwards: repaired. Read offers only tools the server marks as read only (reviewed, unchanged, described, no harmful verb in the name). The first use of each asks, then it runs without asking.
9. A key still says 'Can change' while the switch above forbids every change (wrong). Afterwards: repaired. Label reads 'Can add (changes are switched off above)'.
10. A local program has no Stop button, and after a restart it is started again without asking to launch it (wrong). Afterwards: repaired. Stop ends the process and keeps the settings (new route /api/connections/{id}/stop). A call that would start a program the person has not let start since Mercury was opened asks and names it. Opening its page starts nothing; Check does.
11. 'Connect a custom MCP' stays greyed until you add the address on another page and restart Mercury (annoying). Afterwards: repaired. The form asks, saves the address and connects; the address counts at once and is written to the record.
12. Command-line errors are printed as internal Rust values (annoying). Afterwards: repaired. Plain sentences for file-not-folder and port in use, Display form otherwise.
13. A normal small vault is reported as 'Health 0% (critical)' (cosmetic). Afterwards: repaired. Under 20 notes a low score is 'attention'; doctor prints the parts of the number.
14. At 900 wide, a long tool name pushes Change and Remove out of its card (cosmetic). Afterwards: repaired. flex-wrap and minWidth 0 on the text column.

Not tried: C7, C8 and R05: they need real accounts, keys or Claude Desktop.; Real Claude Code, Codex, Cursor or Claude Desktop as clients; I used my own HTTP and stdio clients, and the agent ran on the scripted test model.; Pressing Connect on apps that sign in through a browser (it would open the real browser).; C4 with a forged url_sealed value: none of my records had that field.; Secrets in an account export or a server backup; the Keychain path (Keychain was off).; Outside agents that need a sign-in key; a server that is slow to start.; Whether a room key sees only messages written after it joined; a key for several rooms.; Child processes of local programs under On-device only.; A true 390 wide look at every page (done for the keys page, a server window and the add-secret window); two windows at once and reload part way through most forms.; Two copies serving the same vault and database: a second 'serve' started without complaint and I did not check what happens to the data.

## Settings

| Row | What was tried | Result | What was seen |
| --- | --- | --- | --- |
| B11 Profile | Name, call-me, role, time zone, photo, keyboard shortcut, activity grid. Edit, undo, reload, restart, Tab, Enter and Escape. | works | Changes were kept after reload and restart, including a long name with accents and an emoji. An empty name was blocked. Too-big, non-image and empty photos were refused in plain words. A valid photo, Remove and Undo worked. The new shortcut opened the notch. Focus went back to the Edit button after Save and Escape. |
| B11 / B Appearance | Five looks, accent and four text sizes, on six pages, with pictures, an automated contrast and cut-text check, reload and restart | partly | Everything was kept, with no contrast failures and no sideways scrolling on the pages checked. In Light the default accent swatch is almost invisible. The Tinted option was not tried. |
| B11 Notifications | Pause menu, quiet hours with custom times, banners, what notifies, finish sound, count on the app title, then reload | partly | All were kept. With a stand-in browser notification a finished job showed a banner and played a sound. The title showed (1) while an approval waited and cleared after I said no. Several save messages show internal names. |
| B11 Devices | Ask before quitting, Brain as files, choose folders, clear logs, measure again | works | Each did what it says and was kept after restart. A reload during a running job raised the browser's leave question. A relative folder path was refused. |
| B11 Mercury, How agents run, Connected agents | Effort, send with Command+Enter, show steps, browser choice, calendar export and address, run setup again | partly | The settings applied and were kept. The calendar address answered 200. Setup opened already filled in (I did not go past the first window). After a restart 'Thinks with' showed only Local tools (see findings). |
| B11 Notch and Agent dock | Switches, width and height sliders by keyboard, rest logo, dock side, size, show and hide, then reload | works | All were kept. Dependent controls are disabled when the notch is off. The floating 'Above other apps' button opened nothing in this headless browser. |
| B11 Models and keys (Q02 without a key) | Find the local model, add, test and remove a server with no key, invalid addresses, the on-device-only question, restart | fails | The local server worked end to end. The Allow once and Cancel buttons do nothing. An invalid address is treated as a remote host. After a restart the page said no model was found. |
| B11 Workspace and Who decides | Rename, logo, website, teams, delete team, refund rule, away date, invalid values | partly | Saved and kept, with empty values refused and deletes asking first. The away date is off by one day when the profile time zone differs from the computer's. |
| B11 Connections, Secrets, About, Report a problem, Record of actions, Usage | Opened each page and its windows | partly | Pages and windows opened. Usage counts matched activity (3 runs, 57 tokens). No sign-in was made and no secret value was typed. About shows licences only. |
| B11 Privacy export | ZIP, one workspace's JSON download, save everything to a folder with good and bad paths | works | Both downloads had the expected contents. The folder export held the notes and records. Empty, relative, missing and inside-notes paths were refused. |
| B11 Full backup and restore | Turn on, recovery key, back up, restore into an empty copy with wrong, cut and good files and keys, restore an export ZIP | partly | The good restore brought back chat, profile and settings after restart. Wrong and damaged files were refused clearly. Two Escapes close the recovery key window. The first-run screen offers no restore. |
| B11 Nightly backups page | Restore, cancel restore, restore applied at restart, going back with the 'Before a restore' copy | works | Each worked. The only sign that a restore is pending is a short toast and a line inside the Backups window. |
| B11 Account: sign out and delete | Sign out in the main copy; delete the account in the second, disposable copy | works | Sign out asked first, then showed 'You're signed out', and a restart brought everything back. Delete needed the typed address, then showed 'This local session has ended'. After the server was really restarted the copy showed Welcome. |
| Q Keyboard only | Appearance, Notifications and Profile with Tab, arrows, Enter, Space, Escape; back, forward, reload on settings addresses | partly | All controls were reachable and usable. Back, forward and reload stayed on the right page. Focus is lost after picking from the Pause menu. The search box focus ring is faint. |
| Q Screen reader names | Read the accessibility tree of all 17 settings pages for unnamed controls | partly | No unnamed control. Some names repeat without saying what they act on: Edit x4 on Profile, Add key x8 on Models, Off/Less/Usual/More x4 on How agents run, Connect x84 on Connections. No real screen reader was used. |
| Q Narrow windows | 900x700, 700x700 and emulated 390x844 | partly | 900 and 700 were fine. At 390 the pages are reachable, with some clipped labels at the largest text size and a settings list with no icons and flush text. |
| C / Q Search and language | Settings search and Command+K with plain words; looked for a language setting | partly | Command+K finds 'dark' and 'theme', but settings search does not. There is no language setting. |

Faults:

1. The Allow once and Cancel buttons of the on-device question do nothing (blocks). Afterwards: repaired. Same cause as in the first hour (c21c08cc)
2. Pressing Escape twice closes the recovery key window, and the key is never shown again (blocks). Afterwards: repaired. shell/ui.js marks a close:false dialog with data-must and stops the Escape keydown itself. First-run is also close:false but has its own handler where Escape means Skip setup; it is deliberate and pinned by a test, so it is unchanged.
3. After a restart, Settings says no model was found and offers only Local tools (wrong). Afterwards: repaired. models.js lookOnce() is called by both pages, once per workspace.
4. The 'Back on' date is saved a day off when the profile time zone differs from the computer's (wrong). Afterwards: repaired. time.js startOfDay() works in the profile zone and shares its math with tomorrowAtNine. who-decides.js uses it; the 'As known on' date in known-records.js had the same fault and is fixed.
5. A mistyped server address asks to contact it instead of saying it is not an address (wrong). Afterwards: repaired. model_setup.rs requires http or https with a host first.
6. Save messages show internal names such as 'Transient saved' and 'Dots saved' (annoying). Afterwards: repaired. settings-ui.js uses the heading of the control's row. Selects and time fields still go through the older label map.
7. Settings search says 'No matching settings' for words like 'dark' (annoying). Afterwards: repaired. settings-search.js matches it.
8. After choosing from the Pause notifications menu, keyboard focus is lost (annoying). Afterwards: repaired. ui.js calls closeMenu(true).
9. The on-device-only switch has three names and is not in Settings (annoying). Afterwards: repaired. The name is On-device only everywhere (pages, refusals in guard/policy.rs, docs). Models and keys has the switch; a company server's non-owner or a managed Mac sees its state only. Messages and Open links lead there. The Mind switch stays.
10. In the Light look the default accent swatch is white on white (cosmetic). Afterwards: repaired. It takes the look's accent and has a border.
11. On a phone-width window some labels are cut and the settings list looks bare (cosmetic). Afterwards: repaired. shell.js and phone.css: ellipsis, wrapping buttons, icons and padding in the overlay list.
12. About shows no version number (cosmetic). Afterwards: repaired. About has a Version row with the version and the commit and day of the build (vite define). A build without git shows the version only.
13. Workspace People shows an initial although a profile photo is set (cosmetic). Afterwards: repaired. people.js draws your own photo. Other members' photos are not in what the page receives, so they still show an initial.
14. The Allow once window looks unlike every other window (cosmetic). Afterwards: repaired. mercury/ask.ts uses the shared dialog classes and a primary button.
15. The model offer card on Models and keys is squeezed against the text and heading around it (cosmetic). Afterwards: repaired. settings.css gives it block margin.

Not tried: Typing any API key or secret value (my safety rules forbid it), so key rows, Replace and saving a secret are untested.; Connections sign-ins, MCP server programs and connecting apps; anything that reads this Mac's own data.; Turning Hover on, since it would control the Mac; the floating dock and float window could not be shown in headless Chrome.; The real Mac app (WebKit): menu bar, notch, Touch ID, app icon, global keys, system notifications and sound.; A real screen reader; only the accessibility tree was read.; Deleting the main copy's workspace (only the confirmation was seen).; The Tinted agent colours option, and clearing agent browsers (none existed).; Keyboard-only use of pages other than Appearance, Notifications and Profile.; French, Arabic and right-to-left layout: there is no language setting.; The Smaller text size pictures were taken but not all looked at, and not every settings page was checked at 390 wide.

## Two people on a server

| Row | What was tried | Result | What was seen |
| --- | --- | --- | --- |
| S3 | Server start, two signed-in windows, shared room with Ana, Ben and an agent, both writing at the same moment | works | The room appeared live for Ben, both messages and both runs landed, streaming was visible to both. |
| S3 | Invite a new person (empty, existing and new address) and the one-time link | partly | Empty and already-member addresses are refused clearly; a new address gets a link and shows 'Not joined yet'. Joining through the link was not tried. |
| S3 | Restart the server while both had a run going | works | Windows said Offline, then both runs read 'The model connection was interrupted by restart. Review and retry.' with Retry. Nothing ran twice. |
| S5 | Private things of each, searched by the other (Cmd+K, direct address, agent search_brain and list_files, mind graph) | works | Ana's private page and Ben's private note were not found by the other in any of these ways. Ben's note is in his own notes folder. |
| S5 | Share a page with everyone and with a team, and take it back | works | Ben saw it read-only and search found it; taking it back or removing him from the team ended access live. |
| S5 | File, Brain memory and meeting shared with everyone or a team, and taken back | partly | Brain memory saved as private and meeting notes can be shared and taken back. A shared file and a memory saved for the workspace cannot (findings 3 and 4). Pages, files and meetings offer no 'one person'. |
| S6 | Runs per day limit, Stop all agents, Let agents work again, a schedule running with both pages closed | works | The limit and the stop gave plain messages and ended Ben's running run; the one-time schedule ran at its minute with both windows on a blank page. |
| S6 | Per-person runs-at-once limit | partly | Accepts 9 although capped at 3. |
| S7 | Switch Ben off during his run and on again | works | The owner had to confirm with a password, Ben's run ended with 'Membership ended.', his note and history were there after switching on. The leave-page prompt is finding 8. |
| S7 | Sign a person out everywhere (This server) | fails | Deletes the password although the dialog says otherwise. |
| S7 | Devices list and signing out one device | partly | One device can be signed out; entries are indistinguishable. |
| S7 | Remove Ben from a workspace and hand over what he leaves | works | The card listed his room and page, Ana took them over, the room history stayed and Ben's window lost the workspace at once. |
| L6 | Give Ben a seat for an agent, let it search for Ana's private page, take the seat away | works | Refused clearly while the agent sat in a room; with the seat it answered 'No files' and 'I did not find this'; taking it back asked first and applied. |
| L3 | Rule 'Discounts up to 10%, Ben decides', Ben away and back | works | Visible to both, the away date showed to Ana, 'I'm back' cleared it. |
| S11 | Make a read-only key and use it from a small script against /mcp (also covers R01 over HTTP) | works | 22 tools listed, company_search found the shared memory and not the private one or Ben's note; the page then showed last used and the read counts. |
| H01 | Room work: assign a task to a colleague, progress and completion | partly | Visible to both; the board and task disagree after completion (finding 5). A lead splitting a job needs a real model. |
| H05 | One-time schedule written as a sentence, run by the clock | works | Ran and showed 'Finished, Last completed'. |
| H08 | Needs you across both people | partly | Assigned work appears there; a completed task can come back into it. |
| Settings | Every Settings page as Ana and as Ben | works | Ben has no Models and keys and no This server and is redirected from them. The wrong Mac wording found is outside Settings (finding 6). |
| Phone | Ben's room, Today, Artifacts, page, Devices, Brain, Connections, Tasks, Profile and Mercury chat at 390x844, plus a look at 900x700 | partly | No sideways overflow on any of them; the page title is squeezed. 900x700 was fine. |
| Cleanup | Server and both browsers stopped with company-end.sh | works | No process of mine left. The first company's data was moved, not deleted, to sec/two-people/first/ so a second company could be made after Ben lost his password. |

Faults:

1. Settings, This server, 'Sign out' deletes the person's password, while the dialog says they can sign in again with it (blocks). Afterwards: repaired. Button 'Sign out everywhere'; card names devices, AI tool keys and password; new link dialog opens right after; row reads 'No password yet, send a new link'.
2. Hire an agent on a server shows a raw code error to the owner (wrong). Afterwards: repaired. Return when the box is missing.
3. A file shared with everyone can never be taken back, only deleted (wrong). Afterwards: repaired. Own files have the same 'Who can see' control as pages, in both directions; room, mail and folder copies stay excluded.
4. Knowledge added to the Brain is visible to the workspace by default and cannot be restricted afterwards (wrong). Afterwards: repaired. The default is 'Only me'; the item has 'Who can see this', which uses the existing source.access (a member's move to the workspace waits for approval again).
5. A room task says Completed while its board card says 'Came back' and returns to the assignee (wrong). Afterwards: repaired. A completed task is done on the person's word. When a check sends a hand-in back, the task is open again with 'Came back from the check: <reason>'.
6. The company server offers Mac things and speaks as if it were a Mac or a second server (wrong). Afterwards: repaired. No connect nudges, no 'Synced from this Mac', Welcome text that is true everywhere, no Enterprise entry or page on a server.
7. 'Runs at once, for each person' accepts 9 and shows 9, although it is never more than 3 (annoying). Afterwards: repaired. max=3 on the field; a larger value is refused with a plain sentence.
8. When somebody is signed out or switched off during a run, their browser asks 'Leave site?' and can stay stuck (annoying). Afterwards: repaired. toSignIn marks the session ended and the guard skips it.
9. On a phone the page title is squeezed to about five letters (annoying). Afterwards: repaired. Phone rule: page title takes the full line.
10. Devices lists every sign-in as 'Browser' and has no 'Sign out everywhere' for yourself (annoying). Afterwards: repaired. 'Sign out everywhere else' on Devices (keys and password stay, and the card says so); names read 'Safari on an iPhone'.
11. New room preselects your private Mercury, so adding a colleague leaves 'Create room' disabled (annoying). Afterwards: repaired. room-editor.js takes the lead out when a colleague is ticked, says so, and puts it back if all colleagues are unticked. A room still needs one agent, so if nobody else is ticked the note says 'Tick an agent for this room.' and Create stays off.

Not tried: Password change: it means typing a password, which I do not do in this run.; Joining through an invite or new link, and 'Get a code' for another device: both need a password or sign-in code typed. Only the making of the link was checked.; Delete account, delete workspace, backup and restore, showing the backup key.; AI tool keys with Can add or Can change, keys limited to a room, and whether 'Sign out everywhere' really ends a key.; Room rules and their old versions, per-member room access, a schedule that needs approval (H02, H03, H06).; Token limits and the all-people run limits.; Anything needing a real model, real mail or online accounts, or a real phone.

## A Mac with a company server

| Row | What was tried | Result | What was seen |
| --- | --- | --- | --- |
| - | Method: company server with Ana's and Ben's windows, plus Ana's own copy. A browser copy hides the company controls, so a helper in my own folder told that window it was the Mac app (companies ability only, no source change). | works | Connect to a company, Send to, Notes in step, Move and Keep a copy then all showed and worked through the pages. |
| C1 | Code from Settings, Devices; connect with empty fields, a wrong code, then the real code typed lower case without dash and address without http | works | Empty fields stay put; 'That code doesn't work...'; then 'Connected to localhost:48780'. Disconnect removed the Mac from the server's device list. |
| C2 | Send a note with accents, emoji, a private line, a health line, a token, and one line unticked | works | Company Original text held exactly the ticked lines; cut lines and the unticked line were absent; token showed as redacted. |
| C2 | Send a new version; then change both sides and send again; then a third version | partly | Unticked line stayed unticked; 'both are kept' said; third version updated the Mac copy and left the server edit. The two copies have identical titles. |
| C2 | Take back the note after both sides had changed | partly | 'Removed from localhost:48780'. Both copies went, including the one edited on the server (seen once; the source does this on purpose). |
| C2 | Send a meeting with transcript to Lab, Only you | works | Arrived in Lab as 'Just me'; health lines gone. An empty '## Summary' heading stayed because its only line was cut. |
| C2 | Open Send again on an item already sent as Only you to Lab | fails | Offers Studio and Everyone; sending made a second copy visible to everyone there (meeting and note). |
| C2 | Send a Brain record (Business, Customers) and a page; send twice and double-click | partly | Sent twice is one item. The Customers record landed in Business. The page arrived as 'Proposal Orbéo v1.md' in Text and code. |
| C2 | Send an agent on its own | not possible here | No send control for an agent; only note, meeting, Brain item and file. An agent goes only with a workspace move. |
| C2 | Send while the server is stopped | works | At once: 'Offline: localhost:48780 can't be reached.' |
| C5 | Move a workspace with 2 agents, chats, a schedule, a record and a file | works | On the server: workspace, both agents' chats, the file (Just me), the Customers record, schedule Paused. Here: writing refused with 'can only be read'. |
| C5 | Change it here again, add a record, move again | fails | 'The local database could not complete this request.' twice; server log: UNIQUE constraint failed: chart_changes.workspace. |
| C6 | First sync of 211 files: accents (NFC and NFD), emoji, folder in folder, 200 notes, txt, csv, png, empty file | works | 211 = 211, byte for byte, same name forms. Took about 50 s with no progress shown. |
| C6 | Change here, change there, change both, rename, delete here, delete there, restore from Trash | works | All sides equal after Check now; my copy saved beside as '(from <computer name>, date)'; deletions went to the trash; Restore travelled back. |
| C6 | Lock a synced note | partly | Travels as 'Locked xxxx.md' with no words. If it had been renamed earlier, the old words stay readable in the server's Trash. |
| C6 | Server stopped, edit and add files, start again | works | Dialog said Offline; after restart 213 = 213, no difference. |
| C6 | Remove 60 of 213 files, answer Keep them; move the whole folder away and back | works | Waited for a yes and listed them; all came back. Missing folder: 'nothing is changed or deleted', server kept 213. |
| C6 | Keep a note on this Mac, then edit it | works | Server copy unchanged. |
| C6 | Capital-only renames (Plain.txt to plain.txt, Empty.md, data.csv) and a folder rename | partly | Folder rename arrived (an empty old folder stays on the server). Capital-only renames never arrived, status 'In step'. |
| C6 | Restart own program during a 150-file first sync; then Stop keeping the folder | works | Resumed by itself, 150 identical, no doubles. After Stop, later edits stayed here and nothing was deleted. |
| C3 | Keep a copy of the backups: wrong password, missing folder, wrong key, correct; as member Ben; Switch off | works | Copied file is identical to the server's; each error said plainly; Ben: 'Only the owner of that server can keep a copy'; switching off kept the file. |
| C1 | Disconnect, connect again; connect the same Mac as Ben | partly | Reconnect merged Clients with one conflict copy. Notes in step is silently switched off by Disconnect. Ana's Mac was signed out when Ben's code replaced it; her folder choice was not carried to Ben. |
| C4 | Company pages at 390x844 with touch emulation: chat, Today with Needs you, notes, tasks, meetings, Quick capture | partly | Capture saved 'Saved, and searchable.' to Notes/Inbox. The notes Library is squeezed into a tiny scroll box. |
| S11 | Make a read-only key, use it over HTTP MCP, try to add a note, search for locked words, remove the key | works | Search found notes and Studio knowledge; add_note did not exist; locked words not found; after Remove: 401 at once. Usage shown only after a page reload. |

Faults:

1. A workspace that was moved once cannot be moved to the company a second time (blocks). Afterwards: repaired. A second move works, also with several agents (s-out)
2. After locking a note that was renamed before, its words are still readable in the company server's Trash (wrong). Afterwards: repaired. A locked note takes its deleted copies and old versions along (s-step)
3. Sending something again offers 'Everyone' in the first workspace, even if it was sent as 'Only you' somewhere else (wrong). Afterwards: repaired. Sending again keeps the workspace and who sees it (s-out)
4. Everything sent to the company is filed under Business, also a customer record or a meeting (wrong). Afterwards: repaired. What is sent is filed by its kind (s-out)
5. A rename that changes only capital letters never reaches the other side, and the folder says it is in step (wrong). Afterwards: repaired. A rename is a rename on both sides, also of capitals (s-step)
6. Disconnect silently switches off Notes in step (annoying). Afterwards: repaired. Card names the folders that will no longer be kept in step.
7. The first sync of a folder shows only a greyed button for a long time (annoying)
8. When both versions are kept, the company shows two items with the same title and date (annoying). Afterwards: repaired. The second version says so in its title (s-out)
9. A moved workspace looks completely normal until you try to type (annoying). Afterwards: repaired. Line above every page with 'Open it there', '(moved)' in the switcher, no message box.
10. After Disconnect or Connect, the list 'Sent from this Mac' keeps the old buttons until the page is reloaded (cosmetic). Afterwards: repaired. It reloads on mercury:companies, which both now send.
11. On the phone the notes Library is squeezed so that Locked, Trash and folders are hidden (cosmetic). Afterwards: does not hold. None.
12. The Refresh button on AI apps does not update when a key was last used (cosmetic). Afterwards: repaired. It reloads on the custom server list, which every Refresh reads anew.
13. The move dialog says to send tasks one by one, but a task cannot be sent (cosmetic). Afterwards: repaired. The dialog names what can be sent (s-out)

Not tried: The real Mac app: the company's own window and its narrow rights, Keychain storage, notifications, the icon number, the folder picker, wrong certificate and redirect refusal.; A second Mac syncing the same folder; only one Mac plus the server.; Attachments inside synced notes, unlocking a travelled locked note on the server, and renames made on the server side.; The daily run of the backup copy over more than one day, a cut-off download, a full disk, and restoring a server from the copied file.; Sending an uploaded binary file such as a PDF or Word document (only text pages), and taking back a meeting or a file.; Breaking off a workspace move half way; schedules on the server after the move beyond 'Paused'.; Phone: answering a yes or no in Needs you, taking a photo, search and Ask, light theme.; AI tool keys with 'Can add' or 'Can change', and keys limited to rooms.

## The guide: the first hour, by somebody who had nothing else

| Row | What was tried | Result | What was seen |
| --- | --- | --- | --- |
| README Render 1-2 | New, Blueprint, Blueprint Path, Deploy Blueprint | not possible here | No Render account. Ran the given server command instead. It answered on :48800. The sentences read clearly, but no button could be checked. |
| README Render 3 | Copy MERCURY_SECRET_KEY from Environment | not possible here | I made the key with openssl, as the task said. |
| README Render 4 | Find the owner-link sentence in Logs, open the link, restart for a new link | partly | The log held only {"address":…,"link":…}, never the sentence. Same after a restart and on two other new servers. The link worked, and a restart wrote a new one. |
| README Render 5 | Email, name, password, Join, Create workspace | works | Owner made. The button reads 'Create a workspace', then a name window with 'Create workspace', then a 7-step setup I had to skip. |
| README first hour 1 | This server, Show the key once, Copy, Close | works | Key copied to the clipboard. Afterwards only 'Make a new key' is offered. |
| README first hour 2 | Add key, Add a server, Open next to 'Leaving the server', switch off | partly | All buttons found by the guide's words and the switch turned off. The added server showed 'Working', but Mercury still answered from Local tools until 'Yes, use it' was pressed. |
| README first hour 3 | Change limits, Stop all agents, let them work again | works | Limit 40 survived leaving the page. Stop showed 'All agents are stopped' and 'Let agents work again' undid it. |
| README first hour 4 | Invite a second person and join with the link | works | One-time link given. Ben joined from his own browser and got the accepted model. |
| README first hour 5 | Get a code on the server, Connect… on the Mac | partly | Code shown. My Mac-like copy in the browser has no Connect…; it says 'For this Mercury has to run on a server'. |
| README first hour 6 | Copy of the backups on the Mac | not possible here | Only in the Mac app. |
| README first hour 7 | Sign in on a phone-sized window | partly | Signed in and the chat fits (500 px was the smallest window). Add to Home Screen needs a real iPhone. |
| README new versions | Back up now; restore that backup if something is wrong | partly | Back up now made a new backup with 2 people. This server has no Restore. Manual Deploy and Rollback need Render. |
| README before real data | Download the backup, second empty server, Restore from a backup, key | works | 'Your backup is back: 2 people, 2 notes, 2 chats'. Old password worked, chat and limit 40 were there. Cloud models were asked about again. |
| README before real data | questions.md and who can sign in at the host | not possible here | Needs a data protection person and a host account. The app's 'How' window does not show questions.md. |
| other-hosts commands | admin people, link, owner, disable, enable, sign-out-all; backup now, list, verify | works | Each did what its line says. 'owner' refused on an owned server and printed a link on an empty running one. The binary here is not named local-brain. |
| what-to-do forgot password | New link for Ben; admin link for the owner | works | New password worked, Ben's old session went to sign-in, old password refused. The owner link worked too. |
| what-to-do lost phone | Devices, Sign out next to the phone; Manage AI tools | partly | The phone window went to sign-in after confirming. 'Manage AI tools' is not under Settings, Connections; it is under Connected agents. |
| what-to-do leaves | Switch off, then remove from the workspace | works | Ben was signed out at once and shown 'Switched off'. 'Remove from workspace' was in the menu by his name. |
| what-to-do costs too much | Change limits to 1 run a day, send again | works | 'You have started all of your runs for today on this server.' Set back to 0 afterwards. |
| what-to-do seen something | sign-out-all, change password, an AI tool key before and after | works | 'Sessions ended: 1', the sign-in page came up, the key 'Stolen laptop tool' was gone, and the password change saved. |
| - | Test setup note | works | nohup fails inside my command sandbox, so chrome.sh, start.sh and end.sh ran outside it. All my programs and browsers are stopped. |

Faults:

1. The sentence the guide tells you to look for in the Logs is not there (wrong). Afterwards: repaired. door/mod.rs prints the sentence and the link on lines of their own after the JSON line while nobody owns the server; the guide says the link is on the line under it.
2. After adding a model as the guide says, the agent still does not answer (wrong). Afterwards: repaired. The guide says the same page asks it, press Yes, use it, then send a message.
3. After a bad update the guide says to restore the backup, but the running server has no way to do it (wrong). Afterwards: repaired. 'New versions' says to download the backup first and follow 'The server is gone'.
4. 'Manage AI tools' is not where the lost-phone page sends you (wrong). Afterwards: repaired. Settings, Connected agents, Open.
5. A Render owner is told to run a command on the server but not how (annoying). Afterwards: repaired. Where to type commands; 'Go back to Settings'; where each leak step is done; notes folder cannot be deleted by Mercury yet; one way to connect the Mac; first backup as step 8; practice server schedules rest; refused-restore section and a plain newer-version message; address, Macs and phones; questions page shown in the app.
6. The restore rehearsal leaves out the download, and not everything comes back as it was (wrong). Afterwards: repaired. Back up now and Download named; what comes back and what has to be made again listed in the guide, on the restore page, in the command's message and on the card.
7. 'On the same page' points to the wrong page after you follow the step before (annoying). Afterwards: repaired. Where to type commands; 'Go back to Settings'; where each leak step is done; notes folder cannot be deleted by Mercury yet; one way to connect the Mac; first backup as step 8; practice server schedules rest; refused-restore section and a plain newer-version message; address, Macs and phones; questions page shown in the app.
8. The server talks about 'your keychain' and 'this Mac' when neither exists (wrong). Afterwards: repaired. On a server: 'sealed on this server', 'your yes on this server', 'Keep on this server'. Only these two windows; other 'this Mac' strings were not swept.
9. The page for a possible leak does not say where to do its own steps (annoying). Afterwards: repaired. Where to type commands; 'Go back to Settings'; where each leak step is done; notes folder cannot be deleted by Mercury yet; one way to connect the Mac; first backup as step 8; practice server schedules rest; refused-restore section and a plain newer-version message; address, Macs and phones; questions page shown in the app.
10. The notes folder of a person who left stays 'until you delete it', with no way to delete it (annoying). Afterwards: repaired. Where to type commands; 'Go back to Settings'; where each leak step is done; notes folder cannot be deleted by Mercury yet; one way to connect the Mac; first backup as step 8; practice server schedules rest; refused-restore section and a plain newer-version message; address, Macs and phones; questions page shown in the app.
11. The guide and the code window give two different ways to connect the Mac (annoying). Afterwards: repaired. Where to type commands; 'Go back to Settings'; where each leak step is done; notes folder cannot be deleted by Mercury yet; one way to connect the Mac; first backup as step 8; practice server schedules rest; refused-restore section and a plain newer-version message; address, Macs and phones; questions page shown in the app.
12. Choosing a new password is done with a button called Join that also asks your name (cosmetic). Afterwards: repaired. The button says Set password. The name is still asked, as somebody new gets the same page
13. 'Press Create workspace' skips a button, a name window and a setup of several steps (cosmetic). Afterwards: repaired. Create a workspace, name it, Create workspace, answer or Skip setup.

Not tried: Anything on Render itself: account, Blueprint, Deploy, Environment, Logs page, Custom Domains, Manual Deploy, Rollback, and whether the commands are called local-brain in its Shell.; The Fly and own-machine steps (fly, docker compose, Caddy).; A real cloud model key and whether the agent can use it after the switch is off (no internet).; The Mac app parts: Connect… with the code, the copy of the backups on the Mac, Try a server on this Mac.; Add to Home Screen on a real iPhone, and a window narrower than 500 px.; Whether saved model keys survive a restore under a different secret key.; Whether sign-out-all or a restore leaves public pages reachable (I made none).; The what-to-do parts not named in my task: cannot reach the server, an agent does something, old backup, server gone, lost keys, regular checks.

## The guide: getting everything back, by somebody who had nothing else

| Row | What was tried | Result | What was seen |
| --- | --- | --- | --- |
| setup | company.sh guide-restore 48820; headless Chrome failed inside the command sandbox, so browser starts and stopping my own processes ran outside it | works | Ana, Ben and Cem on http://localhost:48820. No source or plan was read. |
| - | Let the company live: a note each, shared room with messages, attached CSV, room task, page saved by an agent, a Brain memory, a hired agent, a schedule, a model server with a made-up key, an AI tool key, a Dana invite, a device code | partly | All were there before the backup. Outside my area: New room with only Ben ticked keeps 'Create room' disabled with no reason given. |
| README first hour 1 | Settings, This server, Show the key once, Copy | works | 32-character key shown; clipboard held exactly that key. |
| README first hour 2-5 | Add a server with a key, Open next to 'Leaving the server', Invite, Get a code | works | 'Office model box, Working, ends in 7777'; a one-time link and a code appeared. No cloud key was added (no internet). |
| README first hour 6 | Copy at home, with a fresh local Mercury standing in for the Mac | not possible here | The browser copy has no 'Connect...' button: 'For this Mercury has to run on a server'. Its 'How' button does show this guide. |
| README first hour 7 | Phone, Add to Home Screen | not possible here | No phone. |
| what-to-do last backup | Back up now, Check now, Download | works | '31 KB, 4 people, 4 notes, 6 chats, 1 file', check 'restored and counted'; .mercurybackup file downloaded. |
| - | Changes after the backup: note, room message, Ben's new password, Cem switched off, AI tool key removed; then stopped the server for good | works | Old data folder never opened again. |
| what-to-do server gone | Empty server with a new secret key, owner link, Restore from a backup, file and key | works | 'Your backup is back: 4 people, 4 notes, 6 chats, 1 file', server started itself again, Ana signed in with her password. |
| what-to-do step 5 | Looked at chat, file, note, page, knowledge, room task, agent, schedule, Ben's note; messaged the agent | works | All back and the agent answered; schedule 'Next run Dec 25 9:00 am', switched on; changes made after the backup are absent. Ana does not see Ben's note. |
| saved model keys | Test of the saved key after restore under a new secret key, then repeated with a logging model server of my own | works | 'Working, Saved'; the logger received 'Bearer madeup-logger-key-4242' from the server with a different secret key. Restored servers needed MERCURY_INSIDE, as company.sh sets it, to reach the pretend model. |
| AI tool key | Old AI tool key and the AI apps list after restore (new secret key, and again with the old one) | fails | 401 'This key is not known. Make one in Mercury.'; list empty on both. |
| links and codes | Old Dana invite and old device code (before its expiry) on the restored server | works | 'This link has been used or has run out'; 'That code doesn't work'. |
| wrong backup key | Wrong key in the browser and by command line | works | 'That recovery key does not open this backup.' Nothing restored. |
| damaged file | One byte flipped (middle, start, end), cut in half, empty, a text file | works | 'This backup is damaged or was changed, so nothing was taken from it.' or 'This file is not a backup of a Mercury server, or it was cut off.' |
| newer file | Backup restored by two older server builds (b4fcd38 command line and browser, aaef4ad command line) | works | Refused: 'This workspace was opened by a newer version of Mercury.' The older server stayed empty and usable. |
| command line restore | The guide names no command; found 'restore' in the program's --help and used it with the server stopped | partly | Restored the same counts; accepts the key in lower case without dashes; refuses while a server is running. |
| backup now/list/verify | other-hosts.md commands on a restored server | works | Backup made, listed, verified with the same counts. |
| - | Old backup key against backups made by the restored servers (two different servers) | fails | 'That recovery key does not open this backup.' on both. |

Faults:

1. After I get everything back, the backup key in my password manager no longer opens any new backup, and nothing tells me. (blocks). Afterwards: repaired. keep/server.rs: the key that opened the file becomes the server's key, marked as shown. Server refusals say 'backup key' (copies.rs compares the new wording).
2. Restoring gives somebody I had switched off their access again, and the guide never tells me to check. (wrong). Afterwards: repaired. After a restore schedules, room follow-ups, queued mail, inbox checks, watches and boards rest. New card 'Finish the restore' (This server and Today, owner only): who can sign in with Switch off, what to make again, Start the schedules (overdue times are not made up). The guide says the same.
3. The guide says saved model keys are lost without the old secret key, but they come back and work under any new one. (wrong). Afterwards: repaired. Saved provider keys are in the backup and come back; keep backup and key apart; the old secret key is not needed.
4. 'Everything comes back as it was' is not true: AI tool keys, public pages and schedule web addresses do not. (wrong). Afterwards: repaired. Back up now and Download named; what comes back and what has to be made again listed in the guide, on the restore page, in the command's message and on the card.
5. If I make the new server exactly like the first one, I end up with no way to restore. (wrong). Afterwards: repaired. Steps 1 to 4 only, do not press Join.
6. The guide gives no command for restoring, although the program has one. (wrong). Afterwards: repaired. New section with the docker compose commands; Render and Fly restore through the page.
7. The log has no 'Open this link within one hour...' line for me to look for. (annoying). Afterwards: repaired. door/mod.rs prints the sentence and the link on lines of their own after the JSON line while nobody owns the server; the guide says the link is on the line under it.
8. 'Manage AI tools' is not under Settings, Connections, so I cannot remove a lost laptop's key where the guide sends me. (wrong). Afterwards: repaired. Settings, Connected agents, Open.
9. The first hour never has me take a backup, so without a Mac I can finish it holding nothing that contains my company. (annoying). Afterwards: repaired. Where to type commands; 'Go back to Settings'; where each leak step is done; notes folder cannot be deleted by Mercury yet; one way to connect the Mac; first backup as step 8; practice server schedules rest; refused-restore section and a plain newer-version message; address, Macs and phones; questions page shown in the app.
10. The practice restore leaves a second copy of the company with its schedules switched on. (annoying). Afterwards: repaired. Where to type commands; 'Go back to Settings'; where each leak step is done; notes folder cannot be deleted by Mercury yet; one way to connect the Mac; first backup as step 8; practice server schedules rest; refused-restore section and a plain newer-version message; address, Macs and phones; questions page shown in the app.
11. When a restore is refused, the guide has no word on what to do, and the newer-version message does not help. (annoying). Afterwards: repaired. Where to type commands; 'Go back to Settings'; where each leak step is done; notes folder cannot be deleted by Mercury yet; one way to connect the Mac; first backup as step 8; practice server schedules rest; refused-restore section and a plain newer-version message; address, Macs and phones; questions page shown in the app.
12. The guide does not say what happens to the address, my Macs and my phones when the new server is a different one. (annoying). Afterwards: repaired. Where to type commands; 'Go back to Settings'; where each leak step is done; notes folder cannot be deleted by Mercury yet; one way to connect the Mac; first backup as step 8; practice server schedules rest; refused-restore section and a plain newer-version message; address, Macs and phones; questions page shown in the app.
13. The guide and the device code window tell me two different ways to connect my Mac. (cosmetic). Afterwards: repaired. Where to type commands; 'Go back to Settings'; where each leak step is done; notes folder cannot be deleted by Mercury yet; one way to connect the Mac; first backup as step 8; practice server schedules rest; refused-restore section and a plain newer-version message; address, Macs and phones; questions page shown in the app.

Not tried: Render, Fly, Docker and a machine of my own: no account and no internet, so none of the host steps, Rollback or the own-domain steps.; The Mac app: Connect..., the daily copy of backups, and whether that copy keeps older files.; The phone, the one-hour expiry of the owner link, and a schedule actually firing after a restore.; Cloud model provider keys and connected app sign-ins under a new secret key (only 'Another server' keys tested).; 'I lost the backup key' (Make a new key), 'I forgot my password', and switching off Only use models on this server.; A meeting, and a personal task on the Tasks page (my click did not add one, so only the room task was checked).; A backup dated later than the server clock: I read 'newer' as made by a newer version and used older builds.; Cutting the connection or restarting the server in the middle of a restore.

## The guide, second round (25 December 2026, `410f434`)

Two new testers got only `docs/hosting` and a computer. Nobody was blocked. Every fault below was repaired afterwards in `41b71a9a`.

### The first hour

| Step | What was tried | Result | What was seen |
| --- | --- | --- | --- |
| - | Setup: server started with the given command; test browsers | works | Server ran. Headless Chrome could not start inside the command sandbox (crashpad and profile socket refused), so only the browsers ran outside it. A third, Mac-like copy (local-brain-410f434, port 48804) and a second server (48806) were also used, all in guide-first2 folders, all stopped at the end. |
| README Render 1-3 | New, Blueprint, Blueprint Path, Deploy, copy MERCURY_SECRET_KEY under Environment | not possible here | No Render account. Deploy replaced by the given command. |
| README Render 4 | Find the owner link in the log; a restart writes a new one | works | The exact sentence with the link on the line under it. A third empty server restarted before anyone joined printed a different link. |
| README Render 5 | Join, Create a workspace, Create workspace, Skip setup | works | Every button had the guide's words. |
| README Render: own address | Custom Domains and MERCURY_PUBLIC_URL | not possible here | Host pages only. |
| First hour 1 | This server, Show the key once, Copy | works | Key shown once, button turned to 'Copied', the row then offered 'Make a new key'. A red 'disk is running out of room' line showed once because the test Mac's own disk was nearly full; it went away. |
| First hour 2 | Models and keys, Add key, Leaving the server, Yes use it, send Mercury a message | partly | 'Yes, use it' and the reply work. The switch named in the guide does not exist. Add key asks 'Allow this once'. No cloud key added. |
| First hour 3 | Change limits, Stop all agents | works | Limit saved. After Stop (with a confirmation) a message answered 'The owner of this server has stopped all agents.'; 'Let agents work again' restored it. |
| First hour 4 | Workspace, Invite, second person joins by the link | works | One-time link with end date; Ben joined in a second browser. |
| First hour 5 | Devices, Get a code; on the Mac, Connect to a company | partly | Code and address shown on the server. The browser copy of the Mac has neither 'Connect to a company' nor 'Connect…' (list shows 'Invite or join, needs a server'), presumably Mac app only. |
| First hour 6 | Copy of the backups at home | not possible here | Mac app only. |
| First hour 7 | Phone: open the address, sign in, Add to Home Screen | partly | Sign-in in a narrow window works. Safari's Add to Home Screen cannot be done here. |
| First hour 8 | Back up now, Download | works | .mercurybackup file landed in downloads. |
| New versions | Back up now, redeploy (restart), stay signed in | partly | Restart kept accounts and sessions. Manual Deploy and Rollback are Render only. The download instruction comes too late (see findings). |
| Before real data | Restore onto a second empty server with file and key, leave schedules resting, delete it | works | 'Your backup is back: 2 people, 2 notes, 2 chats'. Sign-in worked, chat messages were there, 'Finish the restore' listed both people with 'Start the schedules' left unpressed. Server then stopped. |
| Before real data | questions.md: does 'Forget about…' in Brain, Records exist | works | Button found in Brain, Records. |
| other-hosts commands | admin people, link, owner, disable, enable, sign-out-all; backup now, list, verify | works | All did what the list says (owner refused with 'This server already has an owner'). Run with the test program and data folder, so 'local-brain' on PATH and /data at a host are unverified. |
| what-to-do: forgot password | New link for a member; 'admin link' for the owner | works | Both links led to 'Choose your password'; the new passwords worked and the owner's other devices were signed out. |
| what-to-do: lost a phone | Devices, Sign out next to it; Sign out everywhere; Manage AI tools, Open, Remove | works | The signed-out browser fell back to the sign-in page both times. A test tool key was made and removed. Both devices were named 'Chrome on a Mac' here. |
| what-to-do: somebody leaves | Switch off, then Workspace, menu next to the name, Remove from workspace | works | Ben's browser went to sign-in; row read 'Switched off'; the menu had 'Remove from workspace' and the person left the list. |
| what-to-do: costs too much | Change limits, runs per day = 1, send a message | works | 'You have started all of your runs for today on this server.' Limit reset to 0. |
| what-to-do: somebody may have seen | sign-out-all, Change password, Replace a key, Download, Back up now, Download | partly | Sign-out-all ended sessions and the AI tool key; password change and both downloads work. Replace was not tried (no key could be saved offline). Side note, seen once: Change password does not ask for the current password. |

Faults:

1. The guide tells me to switch off a setting that does not exist under that name (wrong)
2. New versions: I am told to download the backup only after I have already updated (wrong)
3. After a leak, the guide sends me to Models and keys for keys of connected services, which are not there (wrong)
4. Restore practice: I do not know how to make, or delete, a second server at Render (annoying)
5. Adding a cloud key in the guide's order stops on an unexpected question (annoying)
6. Somebody leaves: their notes folder stays and the guide gives no way to remove it (annoying)
7. The guide says how to stop all agents but not how to start them again (cosmetic)
8. The question the guide quotes is worded differently on screen (cosmetic)
9. The pages I need when the server is down are only named, not located (cosmetic)
10. The owner's password command does not say what to replace or what comes back (cosmetic)

Not tried: Everything on Render's own pages: account, Blueprint, Environment, Logs page, Custom Domains, Manual Deploy, Rollback, Shell; and a run with MERCURY_PUBLIC_URL left empty; README 'On your Mac' section (outside the asked range); Mac app only: Connect to a company / Connect, the copy of backups at home; Safari 'Add to Home Screen' on a real phone; A real cloud model key, switching off On-device only, and Replace; Fly and own-machine install steps, restore by command; 'Somebody who deletes their own account'; Other what-to-do.md pages not in the task (cannot reach the server, disk full, refused restore, lost keys); Narrow-window looks beyond one sign-in on the phone-sized window

### Getting everything back

| Step | What was tried | Result | What was seen |
| --- | --- | --- | --- |
| - | Let the company live: notes (Ana, Ben), shared room with messages, page, task, memory, agents, files, schedule, saved secret, public page, schedule web address, AI-tool key, device code, invite | works | All made in the browser. The custom model server with a key was added only after the first restore. |
| README first hour 1 | Show the backup key once, copy it | works | Key shown once; the button then reads 'Make a new key'. |
| README first hour 2 | Models: take the found model, add own server, find the switch for cloud models | partly | Model taken and answers. Own server at 127.0.0.1 refused. The switch the guide names is called 'On-device only'. |
| README first hour 3-7 | Invite, Get a code | works | One-time link and code appear. Limits were only seen on the page; Mac and phone steps were not possible here. |
| README first hour 8 | Back up now, Check now, Download, keep the file away | works | Check says 'restored and counted'. Download asks for the password, then saves the .mercurybackup file. |
| - | Changes after the backup (note, room message, Ben's new password, Cem switched off), then stop the server | works | Server stopped; its data folder was not opened again. |
| what-to-do: A restore is refused | Wrong key on the page | works | 'That backup key does not open this backup.' Server still offered Join and Restore. |
| what-to-do: A restore is refused | One byte changed (middle, header) and a file cut in half | works | Each refused in a sentence (422); nothing taken. |
| what-to-do: A restore is refused | File from a newer Mercury than the server | not possible here | No newer program exists. Changing the file's format mark only gave 'not a backup... or it was cut off', which is not proof of the newer-version message. |
| what-to-do: The server is gone 1-3 | New empty server, owner page, Restore from a backup, key typed lower-case with spaces | works | 'Your backup is back: 4 people, 5 notes, 7 chats, 1 file'; restarted by itself. |
| what-to-do: The server is gone 4 | Who signs in, with which password | works | Old sessions get the sign-in page. Ana signs in; Ben's old password works and his new one is refused, as the guide says. |
| what-to-do: The server is gone 5 | Finish the restore; switch off who left | works | Card on Today and This server; Cem (left after the backup) was back and was switched off. |
| what-to-do: The server is gone 6 | Old AI-tool key, public link, schedule web address, invite link, device code | works | 401, 404, 404, 'This link cannot be used', 'That code doesn't work': none came back, as said. |
| what-to-do: The server is gone 7 | Thing by thing: chats, room, notes, task, page, files, agents, schedule, memory to review, secret | works | All there as at backup time, for Ana and Ben; the CSV opens with its two rows. After-backup note and message are gone. Public-page and outside-start switches stayed on. |
| what-to-do: The server is gone 7 | Schedules rest, then Start the schedules | partly | Button gives 'The schedules run again'. While resting, the schedule still showed a next run time. A real scheduled run was not waited for. |
| what-to-do line 74 | Saved model key and AI after restore onto a server with a new secret key | works | Pretend provider received 'Bearer sk-invented-RESTORE-7781' from the command-restored server. The model answered once the host setting for local addresses was set again. The secret 'CRM_TOKEN' is listed; its value was not exercised. |
| what-to-do: Restore with a command | Wrong key, damaged file, no MERCURY_SECRET_KEY, running server, then the real file (program run directly, no Docker) | works | Each refused in a clear sentence. Real one: 'Restored. People: 4, notes: 5, chats: 7, files: 1'; before-restore/ made; server started; Ana signed in. The docker compose lines themselves were not run. |
| README Before real company data | Practice restore on a second empty server | works | Same steps as above; schedules left resting on the practice copy before the restart. |

Faults:

1. The guide tells me to switch off 'Only use models on this server', and no switch has that name (wrong)
2. After a restore the schedule still shows 'Next run Dec 25 8:00 am' although schedules are resting (wrong)
3. The backup and the restore count '1 file' when the company has two (wrong)
4. 'Add a server for one of your own' is refused for a server in my own network, and the guide does not say so (annoying)
5. 'The server is gone' does not say that settings made at the host are not in the backup (annoying)
6. The command-line restore assumes the old machine's setup still exists (annoying)
7. The guide does not say how to make a second or replacement server at Render (annoying)
8. The words the guide quotes for a refused restore are not what the screen says (cosmetic)
9. On Today, the heading 'Most pressing' sticks to the bottom of the 'Finish the restore' card (cosmetic)

Not tried: Render, Fly and Docker themselves (no account, no Docker run); the command restore was run with the program directly.; The copy of backups on the owner's Mac, 'Connect to a company' and the phone icon (need the Mac app or a phone).; A backup really made by a newer version of Mercury.; Disk full, lost backup key ('Make a new key'), and the nightly backup over several days.; A scheduled run actually firing after 'Start the schedules'.; Looks at 900x700 and 390x844: all pictures were at 1360x900.; Side observation, not repeated so not listed as a fault: a schedule asked for Monday and Wednesday through the scripted agent was proposed and saved as daily (my argument names were guesses).

## The last look at the repairs (25 December 2026, `9cdf3873`)

Three reviewers read the packages that nobody but their builder had seen, proved what was wrong with a test that failed first, and repaired it.

### Notes, folders and the brain

1. Renaming or deleting a closed folder opened the canvases left in it to agents (must). Repaired: the old mark stays while a note or canvas still lies under that name, except when only the spelling changed. trash_folder now drops marks after the folders are cleared. Test folders::a_canvas_left_behind_in_a_closed_folder_stays_closed failed first (panicked at crates/workspace-core/tests/folders.rs:252:9), now passes.
2. An import made an open copy of a note that was closed to agents (must). Repaired: new close_imported closes copies of notes that are closed by themselves. Test folders::an_older_copy_of_a_closed_note_comes_in_closed failed first (folders.rs:280:5), now passes.
3. Today kept showing the words of a line marked received after its note was locked, and Forget left them in the database (must). Repaired: only received lines that still stand among the visible claims are listed, and Forget deletes matching rows (everyone's when a manager forgets for all). Test today::what_was_marked_received_is_not_shown_after_its_note_is_locked_or_forgotten failed first (today.rs:535:5). The run on the old code stopped at the lock assertion, so the Forget half was not seen failing.
4. Deleting a folder could trash more notes than the window counted (must). Repaired: the folder is matched by its exact spelling. Test folders::deleting_a_folder_takes_only_the_notes_listed_under_that_spelling failed first (left: 2, right: 1), now passes.
5. Ask answered a question about one customer with another customer's meeting (should). Repaired: when the question names something, only meetings holding that name are shown, and none if there is none. Questions with no name behave as before. Test meeting_ask::a_question_that_names_a_customer_is_not_given_another_ones_meeting failed first (meeting_ask.rs:158:9). Its check that Alpine's own meeting is still shown was added afterwards and was not seen failing.
6. The new password rule rewrote paths, variables and code in notes on save (should). Repaired: values that are a path, a variable, an environment lookup or a call are left alone. Test defense::tests::a_password_written_after_its_label_is_found_and_hidden, with these four lines added, failed first (defense.rs:397:13), now passes.
7. Export failed on a folder an export had been unzipped into, and the page claimed keys are removed from all files (should). Repaired: leftover copies of the export's own two files are skipped, and the sentence now names which files are cleaned and says the others travel as they are. Test folders::a_folder_that_an_export_was_unzipped_into_can_be_exported_again failed first (folders.rs:287:24). The wording change has no test.
8. A password a person writes in their own note is replaced on the next save (note). Left: the package's test asks for passwords to be hidden, so whether saving (not just export or a model) should do it is the owner's decision.

### Chats, rooms, files, today and meetings

1. A one-time schedule was silently never run if Mercury was closed at its minute (should). Repaired: a new Once schedule starts at Wait, also when proposed from a sentence or when Once is chosen in the form; the person can still change it. Test later-work.test.ts 'a one-time schedule runs late rather than never' failed with: expected 'Skip' to be 'Wait'.
2. A time zone written after the time was ignored and reported as read (should). Repaired: the words that followed the time are checked, plus lowercase 'eastern/central/pacific/mountain time'. findSchedule keeps its shape. Test said-and-read.test.ts 'a zone after a time in the middle of the sentence' failed with: expected 'The time you wrote, in your time zone.' to contain 'I could not read the time zone' (also seen failing for the lowercase sentence with that clause removed).
3. A refused save in the task form closed the window and lost the typed words (should). Repaired: Done keeps the window open while a field differs from what was saved. Test today.test.ts 'keeps the typed words on screen' failed with: expected undefined to be 'Ask both referees by phone'. Escape still closes without keeping the words.
4. Spreadsheet values were wrong for empty cells named one by one (should). Repaired: a single cell reference counts like a one-cell range. Test files_words::a_named_empty_cell_counts_as_it_does_in_a_spreadsheet failed with: left ["10","20","","10","0","2"], right ["10","20","","15","10","1"].
5. Ticking the room task finishes a card that waits for a person's decision (note). Left: the module's new header says a person's completion is done when they say so, so this reads as intended. The owner should confirm it also overrides 'Somebody else has to accept your own work'. The comment above the 'completed' arm no longer matches.
6. Adding a changed web page again takes the approved words out of use (note). Left: it matches how an edited source goes back to review, and earlier versions keep the old words. Whether the approved words should stay in use until review is a product choice.
7. An action that begins with a word that is also an attendee's first name is given to them (note). Left: requiring a following 'to' or 'will' would drop forms in other languages that the rule is meant to read.

### The server, keys and restore

1. A key limited to chosen notes reads a different file that has the same file name (must). Repaired. For such a note the key now keeps the id together with the file's place; the keys page still gets plain ids. Renaming or moving such a note now removes it from the key. Test mcp-server tests::another_file_with_the_name_of_a_chosen_note_is_not_the_chosen_note failed with the pin switched off at tests.rs:587 with {"note":{"id":"plan",..."folder":"HR","path":"HR/Plan.md"..., and passes with it.
2. Automations kept in notes run by themselves on a restored server that should rest (must). Repaired: the clock skips automations while the server rests, and a time that passes meanwhile is not made up. Test door notes::an_automation_does_not_run_on_a_restored_server_that_rests failed at notes.rs:269 with a run listed: [{"id":"run_eba8b691a78d",..."started_by":"schedule"..., and passes now.
3. Setting up an AI tool again silently removes the key's end date (must). Repaired: an end that still lies ahead is kept. A passed one is dropped, so connecting an ended tool again still works. Test connect::tests::a_new_file_is_private_and_setting_up_again_replaces_the_token failed with 'an end that lies ahead stays / left: None / right: Some("2027-01-01T06:16:07.900189+00:00")', and passes now.
4. A chosen-notes key finds nothing when the vault has a closed folder and other notes match better (should). Repaired: the cut now comes after both filters. Test tests::a_chosen_note_is_found_although_many_others_fit_better_and_a_folder_is_closed failed with {"query":"budget","engine":"keyword","results":[]}, and passes now.
5. Daily website checks and connected-account copies still run while a restored server rests (note). Left: these were not in the list of what must rest, and site_reader also carries reads a person asks for. The lead should decide whether 'waiting work' on the card covers them.
6. Mail sent by a person on a resting server shows 'on its way' and does not go (note). Left: nothing is sent, so nothing leaves wrongly. The fix would be to refuse the press with a sentence while the server rests.
7. A copy that has the chosen note's written id and a shorter file name takes over the id (note). Left: pinning every note to its place would end access on an ordinary rename.
