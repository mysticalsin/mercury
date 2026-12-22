# Clone status: agently-copy (branch work, b8e519f)

Tested 2026-12-22 (container clock) on a copy of the repo, own server on :4288, own data folder, Playwright Chromium 1728x1084. Screenshots: `<scratch>/rea/shots/clone/` (evidence numbers below are file-name prefixes there).
Python packages: the supplied venv lacks reportlab, python-docx, pypdf, Pillow, pypdfium2, lxml. Testing switched to `rea/venv-full` with them installed. Model path tested with a local fixture posing as Ollama; no real model or vendor service was called.

Status: **works** = does what the control says here; **partial** = real but narrower than the real app or gated; **stub** = UI present, no function behind it (disconnected, canned, or disabled); **missing** = no control and no code found.

## Counts

| Set | works | partial | stub | missing | total |
|---|---|---|---|---|---|
| A. Clone surface | 52 | 29 | 17 | 3 | 101 |
| B. Release-note features | 16 | 57 | 8 | 102 | 183 |
| All rows | 68 | 86 | 25 | 105 | 284 |

## A. What the clone does (walked like a user)

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| CP001 | Setup | First run offers workspace creation; workspaces are isolated | Create button, name dialog, app opens on Linus | 001,002; 163 | Observed | local | works |
| CP002 | Setup | Five-step onboarding: thinking provider, website, apps, computer, first agents | Cards with Back/Skip; choose 0-5 agents; Finish | 003-onboard-step1..5 | Observed | local | partial |
| CP003 | Setup | Onboarding provider step connects a plan | Claude/ChatGPT/OpenCode options disabled "Disconnected on this host" | 003-onboard-step1 | Observed | cloud | stub |
| CP004 | Setup | Website step reads company pages | Refused unless operator ran --site-origin; only the link saves | 003-onboard-step2 | Observed | local | partial |
| CP005 | Setup | Apps step (about 139 apps) and computer-permissions step | Selection only suggests agents; permissions are explanatory text | 003-onboard-step3,4 | Observed | cloud | stub |
| CP006 | Workspace | Switcher: new workspace, switch, invitations, typed delete | Second Co created, switched, deleted after typing name | 162,163,196 | Observed | local | works |
| CP007 | Workspace | Invite by email with role; invitee joins | No mail sent; a second server with --user bob@... saw the invite and joined as member | 113,114,115 | Observed | local | partial |
| CP008 | Workspace | People groups (teams of people) | New team "Ops" created | settings/workspace, 100-settings-workspace | Observed | local | works |
| CP009 | Workspace | Logo, rename, company website | Controls present; website edit opens dialog (reading gated) | 100-settings-workspace; 023-canvas-site | Observed | local | partial |
| CP010 | Chat | Plain chat without a model key | Reply is a fixed refusal: "Local tools found no matching knowledge. Use /help..." marked Failed with Retry. No model call, no generated text | 010; app/runner.py prepare() | Observed | local | stub |
| CP011 | Chat | Model chat through an operator-run Ollama | With AGENTLY_OLLAMA_MODELS and a fixture server on :11434 the fixture reply showed; only Ollama is supported; request had system prompt and past turns | 122,123; app/worker.py local_model() | Observed | local | partial |
| CP012 | Chat | Replies stream in | One blocking request, "stream": False; UI shows "Thinking…" then the whole reply | app/runner.py:122; 124 | Observed | local | missing |
| CP013 | Chat | Model calls tools on its own | None; only typed slash commands or a few literal phrases act | app/runner.py docstring and parse() | Observed | local | missing |
| CP014 | Chat | Slash commands: /help /search /today /needs /summary /actions /brief /page /draft /file /remember /save /check-file /room /work | Deterministic results or approval cards (/actions, /brief, /check-file, /room listed but not run) | 010,016-Add-to-message,207 | Observed | local | works |
| CP015 | Chat | Markdown in replies | Bold and code render; pipe tables stay raw text | 123 | Observed | local | partial |
| CP016 | Chat | Stop a running reply | Composer arrow becomes Stop; "Stopped by you."; late model reply ignored | 127 | Observed | local | works |
| CP017 | Chat | Retry a failed or stopped reply | Retry appends a new attempt | 010,127 | Observed | local | works |
| CP018 | Chat | Queue a message while one runs | "Waiting for the previous reply in this chat."; runs after | 125,126 | Observed | local | works |
| CP019 | Chat | Attach text/CSV files and act on them | /summary read plan.txt; /month-close read ledger.csv | 129,180 | Observed | local | works |
| CP020 | Chat | Attach an image and ask about it | Fails: "An attachment has no readable text. Add a description first." | 210 | Observed | local | missing |
| CP021 | Chat | Attach from Artifacts | Picker lists files | 016-Add-to-message; From Artifacts dialog | Observed | local | works |
| CP022 | Chat | Drafts kept per chat across switching and reload | Unsent text restored | run log (draft kept after reload) | Observed | local | works |
| CP023 | Chat | Copy a reply | Button present; in headless run the clipboard was denied and the raw browser error was shown as a toast | run log | Observed | local | partial |
| CP024 | Chat | Receipt and expandable steps | "Run receipt" with timestamps, model, sources | 014 | Observed | local | works |
| CP025 | Chat | Thread on a reply opens a follow-up chat | Opens an empty chat showing only the prompt as title; original exchange not shown | 015,170 | Observed | local | partial |
| CP026 | Chat | Side chat branch | Side chats panel; new branch from a snapshot time; /help ran there (open as page not tried) | 156,157 | Observed | local | works |
| CP027 | Chat | Side by side chats (ctrl-click, drag, row menu) | 3 panes as grid; drag opens a second; limit of 8 not tested | 092,220 | Observed | local | works |
| CP028 | Chat | Model menu per chat | Agent default, Local tools, configured Ollama models; no provider tiers | 122 | Observed | local | partial |
| CP029 | Chat | Effort setting | Changes passage count and num_predict only | app/runner.py lookup()/model_request() | Observed | local | partial |
| CP030 | Chat | Modes Ask me first / Read only / Just do it | Read only refuses write; Just do it confirms then auto-saves a page | 016-Ask-me-first,150 | Observed | local | works |
| CP031 | Chat | Voice input button | Toast: voice disconnected | web/conversation.js:366 | Observed | mac | stub |
| CP032 | Approvals | Card with No, Edit, named yes; edit then approve | Page, draft, file, memory, folder-file cards all worked | 011,013; run | Observed | local | works |
| CP033 | Approvals | "Tell the agent what to do instead" replaces proposal | Dialog opens and sends a new request (dialog seen, send not pressed) | 012; redirect dialog | Observed | local | works |
| CP034 | Approvals | "What’s allowed in this chat" | Read-only summary of tools and policy; no persistent allow list to manage | web/decisions.js:170-180 | Observed | local | partial |
| CP035 | Needs you | List with All/By agent/Deferred/Handled; to-dos and room tasks | Counts in sidebar and footer; to-do actions Mark done, Remind tomorrow, Delegate, Edit | 152,029 | Observed | local | works |
| CP036 | Needs you | Add personal to-do from Canvas | Saved, appears with count | 025 | Observed | local | works |
| CP037 | Agents | Hire sheet with six example jobs, then editable form | Name, face, model, effort, permission, scope, reports-to, tools | 070,071 | Observed | local | works |
| CP038 | Agents | "Draft" writes the agent from the job sentence | No generation: name = first words ("Watch overdue invoices and"), title "Specialist", instructions empty | 071,072 | Observed | local | stub |
| CP039 | Agents | Marketplace ready-made agents (15) add | One press hires, then shows disconnected apps card; no capability choice first | 073 | Observed | local | works |
| CP040 | Agents | Ready-made teams: preview, fill roles, permissions, schedules, review, create room | 4-step wizard made 3 agents, reused 1, room and 2 paused schedules; some role text is filler ("Handles ledger work for Finance team.") | 075..078 | Observed | local | works |
| CP041 | Agents | Import from file/folder/ZIP or pasted instructions with preview | Paste removed a key-like line; "Bring it over" not pressed | 171,172 | Observed | local | works |
| CP042 | Agents | Find agents from chat history | Needs a ChatGPT/Claude export upload; no analysis by model | 173 | Observed | local | partial |
| CP043 | Agents | Build an agent / a team with Linus | Opens the same hire sheet; "with Linus" creates a fixed team proposal | 174,076 | Observed | local | stub |
| CP044 | Agents | Edit, rename, history, share a copy, archive (confirm), restore (confirm) | Rename and archive/restore applied; share-copy and history dialogs opened; archived agent stays listed as a room member | 181-186 | Observed | local | works |
| CP045 | Agents | Agent row menu | Only Open side by side / on its own / Agent dock | 091 | Observed | local | partial |
| CP046 | Agents | Add an outside agent by Agent Card address | Form works; blocked unless origin enabled; auth types disabled (not exercised live) | 089 | Observed | cloud | partial |
| CP047 | Agents | Delegate or hand off to another agent | Recipient chosen, result returns "Delegated to Bookie" | 154,155,205 | Observed | local | works |
| CP048 | Skills | 15 built-in skills, switch on, assign, personal copy, new and import | Revenue/Investor etc. toggle and assign; instruction skills answer "needs a connected model" | 175,193; run log | Observed | local | partial |
| CP049 | Rooms | Create room, lead, members, settings (where, access, goal, rules, sharing) | Saved; rules show in room Memory | 083,084,088 | Observed | local | works |
| CP050 | Rooms | @mention a member and picker | @Ledger answered; picker lists members | 080,206 | Observed | local | works |
| CP051 | Rooms | Status tab: goal, tasks, approval rate 7/28 days, previous work | Shown | 082-room-Status | Observed | local | works |
| CP052 | Rooms | Assign task with follow-up cadence | Task created; assignee list offered only people (here just "You"), no agents | 081 | Observed | local | partial |
| CP053 | Rooms | Standing work: cards, worker, reviewer | Real queued cards; first card failed for lack of files and the rest were skipped; no planner model | 085..087 | Observed | local | partial |
| CP054 | Rooms | Decline a room card and tell why | "Tell the room why" appears | 221 | Observed | local | works |
| CP055 | Brain | Overview, six areas, sources, upkeep, To review queue | Counts update; Keep it / Not right / Edit | 030,031 | Observed | local | works |
| CP056 | Brain | Guided note slots per area ("Add it") | Note saved into slot | 032-034 | Observed | local | works |
| CP057 | Brain | "Draft it with Linus" / "Edit with Linus" | Disabled without a model | 032 | Observed | cloud | stub |
| CP058 | Brain | Edit note with version history and restore | v1 listed with Restore; auto title keeps old text after body edit | 036-038 | Observed | local | works |
| CP059 | Brain | "Ask the Brain" | Opens the command palette (keyword match); a question phrase gets 0 results and Enter sends it to Linus, which cannot answer without a model | 039,039b | Observed | local | stub |
| CP060 | Brain | Upload documents/images/notes; PDF, DOCX etc. with preview | Text file entered review; PDF/DOCX previews rendered (needs extra Python packages) | 044-045,062 | Observed | local | works |
| CP061 | Brain | Import memories by pasting from ChatGPT/Claude | Dialog with copy prompt and line import (import not pressed) | 047 | Observed | local | works |
| CP062 | Brain | Website source with cadence | Disabled until --site-origin | 046 | Observed | local | partial |
| CP063 | Brain | App sources (about 139 apps) | Every app shows Disconnected; no connector code | 042,043,176; app/catalog.py | Observed | cloud | stub |
| CP064 | Brain | Sync a local folder (operator-enabled), secrets skipped | Connected "Policies", .env skipped, file pending review | 200-203 | Observed | local | works |
| CP065 | Brain | Org chart of people and agents, change reporting | Rendered; timeline slider disabled with no history | 040 | Observed | local | works |
| CP066 | Brain | Read-only MCP server over stdio for other AI tools | initialize, tools/list, search answered from the DB | python -m app.brain_mcp run; 119 | Observed | local | works |
| CP067 | Artifacts | Kind/maker filters, grid/list, upload, new page, new text file | Works; image upload reports "can’t be decoded" when Pillow is absent | 050-054,061 | Observed | local | works |
| CP068 | Artifacts | Page editor, versions, copy, delete, access | Markdown subset; tables and task boxes show raw; script text is escaped | 055,056,058 | Observed | local | partial |
| CP069 | Artifacts | Export Markdown, text, PDF, Word | All four downloaded with packages installed; PDF and Word return HTTP 500 without reportlab/python-docx | 057; server log | Observed | local | partial |
| CP070 | Artifacts | Page chat edits a page | Literal "/replace old \| new" proposal, approved, v3 with Undo; free-form edits need a model | 060,063,064 | Observed | local | partial |
| CP071 | Schedules | Create once/hourly/daily/weekdays/monthly with zone, missed-run rule | Saved "Morning brief"; Run now ran and posted in chat | 140-144 | Observed | local | works |
| CP072 | Schedules | Plain-language schedule | Only when the cadence comes first; "brief me on today every weekday at 7" opened defaults (Daily, prompt unchanged) | 142; web/schedule-language.js | Observed | local | partial |
| CP073 | Schedules | Pause, edit, delete, calendar .ics export | Buttons present; export link | 143,100-settings-run | Observed | local | works |
| CP074 | Canvas | Widgets for needs you, working, handled, site health, today, schedules, brain; move/resize/remove/undo/reset | Customize mode works; stays in edit mode across navigation; "Layout" has only Overview | 021,026,027 | Observed | local | works |
| CP075 | Canvas | Calendar and site health widgets show data | "Connect your calendar" is disconnected; website needs enabling | 023-canvas-cal,site | Observed | cloud | stub |
| CP076 | Palette | Ctrl/Cmd+K over agents, rooms, chats, settings, actions | Results listed; "dark" and "language" return nothing; one Arrow Down + Enter still asks Linus | 093; run log | Observed | local | works |
| CP077 | Keys | Shortcuts Ctrl+N, K, /, ",", 1-2, backslash, Alt+Space | All behaved | 094-*,190 | Observed | local | works |
| CP078 | Settings | Profile: name, nickname, role, zone, photo, activity graph, sign out | Saved; sign-out needs a server restart to sign back in | 100-settings-profile,213 | Observed | local | works |
| CP079 | Settings | Appearance: 5 looks, accent, icon, agent colours, text size | Applied and survived reload | 110,111 | Observed | local | works |
| CP080 | Settings | Language | Menu has one entry, "Automatic · English"; web/settings.js:70 | 112 | Observed | local | stub |
| CP081 | Settings | Notifications: pause, quiet hours, per-agent level, sounds, banners | Menus work; banners "Blocked" in this browser, delivery not verified | 100-settings-notifications | Observed | local | partial |
| CP082 | Settings | Devices: permissions, sleep, login, updates, phone, storage | Storage numbers real; login/sleep disabled; no updater | 100-settings-devices | Observed | mac | stub |
| CP083 | Settings | Privacy: always allowed, clear agent browser, ZIP export, delete account | Export ZIP ready with 7-day expiry; delete blocked while others share a workspace | 116,117,191 | Observed | local | works |
| CP084 | Settings | Plans and keys: Claude, ChatGPT, Google, Grok, API keys | All Set up rows disconnected; "Key storage is unavailable on this server" | 100-settings-plans | Observed | cloud | stub |
| CP085 | Settings | How agents run: defaults, concurrency (3), send key, steps, link target | Controls save | 100-settings-run | Observed | local | works |
| CP086 | Settings | Connected agents, access code, your AI apps | Only the outside-agent form; code disabled; no hosted grants | 100-settings-connected | Observed | cloud | stub |
| CP087 | Settings | Billing, usage, credits, invoices | "No billing account"; run count only; 0 credits | 100-settings-billing | Observed | cloud | stub |
| CP088 | Settings | Settings search | "quiet" jumps to Notifications > Quiet hours | 192 | Observed | local | works |
| CP089 | Settings | Custom MCP server (no-auth, read tools, operator-enabled URL) | Dialog; disabled without --tool-url (not exercised) | 118; app/tool_protocol.py | Observed | local | partial |
| CP090 | Panels | Agent rail: Agent, Browser, Computer, Files, Drafts, Side chat, Schedules, Memory, Skills, Apps, Usage, Settings | All open | 130-panel-* | Observed | local | works |
| CP091 | Panels | Agent browser | Text reader for operator-enabled public sites; example.com refused 403; no real browser control | 130-panel-Browser,195 | Observed | local | partial |
| CP092 | Panels | Computer use | "Screen access and computer control are unavailable." | 130-panel-Computer | Observed | mac | stub |
| CP093 | Panels | Email drafts: compose, review, save .eml | Draft card and Drafts panel; nothing sends | 151,153 | Observed | local | partial |
| CP094 | Panels | Usage panel | Runs per day and by provider; no tokens/credits | 130-panel-Usage | Observed | local | partial |
| CP095 | Dock | In-window dock, pin agents, floating chat, side, size; picture-in-picture | Pin, floating chat and /today worked; over-other-apps is Chromium PiP (not tested) | 160,161,212 | Observed | local | partial |
| CP096 | Notch | In-page notch showing needs you and failures | Works inside the window only; off by default | 190 | Observed | mac | partial |
| CP097 | Support | Report a bug | Builds a local report to download; nothing sent | 120 | Observed | local | stub |
| CP098 | States | Empty states on canvas, brain, artifacts, marketplace | Present | 164-* | Observed | local | works |
| CP099 | States | Loading, load error with Retry, unknown route | "Opening your workspace…"; "Couldn’t open the workspace" + Retry; bad hash falls back to chat | 168,169 | Observed | local | works |
| CP100 | States | Offline banner and Retry; unsent text kept | Shown; message not sent; error toast covers composer controls | 165-167 | Observed | local | works |
| CP101 | Data | State survives server restart | Agents, chats, rooms intact | run log after restart | Observed | local | works |

## B. Real app release notes 0.1.40–0.1.65 against the clone

Behaviour is Documented (vendor notes). Status and clone evidence are from this test run or a code search of `app/` and `web/`.

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| CP102 | Skills | Agent restarts once when tools are not ready and says so if they never connect | Release note 0.1.65 | 0.1.65; clone: no plan runner; app/worker.py | Documented | local | missing |
| CP103 | Permissions | Read-only commands run without a card under Ask me first | Release note 0.1.65 | 0.1.65; clone: no command execution (app/runner.py docstring) | Documented | local | missing |
| CP104 | Permissions | "Always allow npm test in <folder>" with list and Remove | Release note 0.1.65 | 0.1.65; clone: no command cards; 100-settings-privacy "Always allowed" holds only local saves | Documented | local | missing |
| CP105 | Permissions | One Allow covers the same command for the rest of the reply | Release note 0.1.65 | 0.1.65; clone: no command execution | Documented | local | missing |
| CP106 | Chat | Picked model holds for every reply and new chats start on it | Release note 0.1.65 | 0.1.65; clone: per-chat override persists (122); new chats use agent default (web/model-picker.js, inferred) | Documented | local | partial |
| CP107 | Notifications | "One place at a time" between Mac and phone | Release note 0.1.65 | 0.1.65; clone: 100-settings-notifications | Documented | local | missing |
| CP108 | Linus | Linus knows cloud computer state | Release note 0.1.65 | 0.1.65; clone: no cloud computer | Documented | local | missing |
| CP109 | Chat | Linus writes a short "on it" line before first step | Release note 0.1.65 | 0.1.65; clone: 010: only step list | Documented | local | missing |
| CP110 | Permissions | Return on a default Send button asks first in Mac apps | Release note 0.1.65 | 0.1.65; clone: no app control | Documented | local | missing |
| CP111 | Usage | "Usage not available yet" when plan usage unreadable | Release note 0.1.65 | 0.1.65; clone: no plan usage | Documented | cloud | missing |
| CP112 | Look | Clicks pass under notch; rail stays glass | Release note 0.1.65 | 0.1.65; clone: no native notch or glass | Documented | mac | missing |
| CP113 | Mail | Read and search Gmail; mail in Needs you; second account | Release note 0.1.64 | 0.1.64; clone: Gmail tile is Disconnected (043) | Documented | cloud | missing |
| CP114 | Look | Liquid glass window, follows Reduce transparency | Release note 0.1.64 | 0.1.64; clone: no backdrop-filter in web/ | Documented | mac | missing |
| CP115 | Chat | Up to 4 columns, up to 8 as boxes, via drag, cmd-click, row menu | Release note 0.1.64 | 0.1.64; clone: 092 (3 panes in grid), 220; column layout up to 4 not matched | Documented | local | partial |
| CP116 | Frame | Footer counts need-you and working; plan week remaining | Release note 0.1.64 | 0.1.64; clone: footer counts seen (025); no plan meter | Documented | mac | partial |
| CP117 | Frame | Waiting agents listed with ask; hide list; Show menu groups into teams | Release note 0.1.64 | 0.1.64; clone: rows show "Needs you"; toggle works; Filter has All/Mine/Workspace/A-Z only (090) | Documented | mac | partial |
| CP118 | Agents | Hire sheet from Cmd+N, + and New agent | Release note 0.1.64 | 0.1.64; clone: 070 | Documented | local | works |
| CP119 | Permissions | Modes named Ask me first / Just do it; menu titled "How <agent> works" | Release note 0.1.64 | 0.1.64; clone: 016-Ask-me-first | Documented | local | works |
| CP120 | Schedules | A schedule’s asks wait in Needs you; schedule has no chat | Release note 0.1.64 | 0.1.64; clone: approvals reach Needs you, but local schedules post in the agent main chat (144) | Documented | local | partial |
| CP121 | Models | Several Claude accounts on the cloud computer | Release note 0.1.64 | 0.1.64; clone: no plans | Documented | cloud | missing |
| CP122 | Models | GPT-6.x models on ChatGPT plan / OpenAI key | Release note 0.1.64 | 0.1.64; clone: no provider keys (100-settings-plans) | Documented | cloud | missing |
| CP123 | Performance | Claude Code process kept running between messages | Release note 0.1.64 | 0.1.64; clone: no CLI runner | Documented | local | missing |
| CP124 | Screen | Screen read alongside send, not before | Release note 0.1.64 | 0.1.64; clone: no screen capture | Documented | mac | missing |
| CP125 | Errors | Failed reply names program and reason with Try again | Release note 0.1.64 | 0.1.64; clone: model failure shows generic "local tool could not complete" / "model unavailable" with Retry (app/worker.py advance) | Documented | local | partial |
| CP126 | Errors | Refused step says why, with Open Permission | Release note 0.1.64 | 0.1.64; clone: "Read only prevents saving" (150); no Open Permission button | Documented | local | partial |
| CP127 | Plans | Warn me first once per limit window | Release note 0.1.64 | 0.1.64; clone: no plan limits | Documented | cloud | missing |
| CP128 | Support | Any agent can file a support ticket | Release note 0.1.64 | 0.1.64; clone: bug report is user-only download (120) | Documented | local | missing |
| CP129 | Voice | New Linus voice applies mid-conversation | Release note 0.1.64 | 0.1.64; clone: no voice | Documented | mac | missing |
| CP130 | Models | OpenCode lists only drivable models | Release note 0.1.64 | 0.1.64; clone: no OpenCode | Documented | cloud | missing |
| CP131 | Telemetry | Computer-use counts measured | Release note 0.1.64 | 0.1.64; clone: no computer use; 100-settings-privacy says no analytics | Documented | local | missing |
| CP132 | Chat | Sent message appears at once; failed reply sits under its message | Release note 0.1.64 | 0.1.64; clone: 010,123 | Documented | local | works |
| CP133 | Approvals | No card for actions that cannot be done; late failure says why | Release note 0.1.64 | 0.1.64; clone: "Read only prevents saving" before any card; stale card says "Agent settings changed. Please retry." | Documented | local | partial |
| CP134 | Schedules | One notice when several runs hit a plan limit | Release note 0.1.64 | 0.1.64; clone: no plan limits | Documented | local | missing |
| CP135 | MCP | Long custom-connector results read in parts | Release note 0.1.64 | 0.1.64; clone: app/tool_protocol.py single read (inferred) | Documented | local | missing |
| CP136 | Apps | Google verification message; Mixpanel project memory | Release note 0.1.64 | 0.1.64; clone: no connectors | Documented | cloud | missing |
| CP137 | Apps | Unsupported app: Linus points to custom connector | Release note 0.1.64 | 0.1.64; clone: chat cannot answer (010) | Documented | cloud | missing |
| CP138 | Permissions | Commands that only read run without asking, per provider rules | Release note 0.1.63 | 0.1.63; clone: no command execution | Documented | local | missing |
| CP139 | Updates | Self-update before window opens with progress and fallback | Release note 0.1.63 | 0.1.63; clone: 100-settings-devices "Update manually" | Documented | mac | missing |
| CP140 | Voice | Linus answers small talk aloud, hands over real requests | Release note 0.1.63 | 0.1.63; clone: no voice | Documented | mac | missing |
| CP141 | Rooms | Decline then tell the room why; lesson kept in room Memory | Release note 0.1.63 | 0.1.63; clone: 221; app/runner.py model_request lessons | Documented | local | works |
| CP142 | Rooms | Status "How its work lands" with week and 28-day counts | Release note 0.1.63 | 0.1.63; clone: 082-room-Status | Documented | local | works |
| CP143 | Teams | Customer support team weekly lessons review; team updates add schedules | Release note 0.1.63 | 0.1.63; clone: teams create paused local schedules only (078); no update flow seen | Documented | local | missing |
| CP144 | Language | 20 languages, follow system, picker, Undo, ⌘K search, RTL | Release note 0.1.63 | 0.1.63; clone: 112: English only | Documented | local | missing |
| CP145 | Models | Model menu shows top three, Show all, one search, descriptions | Release note 0.1.63 | 0.1.63; clone: 122 has list and "n of n models shown"; no tiers | Documented | cloud | partial |
| CP146 | Platform | Minimum app version gate with one-press update | Release note 0.1.63 | 0.1.63; clone: no native app | Documented | mac | missing |
| CP147 | Plans | One card when a plan hits its limit, with reset time | Release note 0.1.63 | 0.1.63; clone: no plans | Documented | cloud | missing |
| CP148 | Models | Grok on this Mac (install, sign in, key, sandbox) | Release note 0.1.62 | 0.1.62; clone: Set up row disconnected (100-settings-plans) | Documented | cloud | stub |
| CP149 | Models | Google AI via Antigravity CLI | Release note 0.1.62 | 0.1.62; clone: 100-settings-plans | Documented | cloud | stub |
| CP150 | Permissions | One-press full access on the approval card | Release note 0.1.62 | 0.1.62; clone: card has No/Edit/yes and ⋯ only (012) | Documented | local | missing |
| CP151 | Plans | Plans and keys installs and signs in each plan in its row | Release note 0.1.62 | 0.1.62; clone: 100-settings-plans | Documented | cloud | stub |
| CP152 | Chat | Cloud chats answer up to 3 messages in parallel, fourth waits | Release note 0.1.62 | 0.1.62; clone: one per chat, others queue (125); 3 tasks across chats (100-settings-run) | Documented | local | partial |
| CP153 | Rooms | Ask Linus to change a room: one card, all changes | Release note 0.1.62 | 0.1.62; clone: /change-room in help and menu; app/room_changes.py (command form; not exercised) | Documented | local | partial |
| CP154 | Schedules | Room schedules by asking; "run it now" by asking | Release note 0.1.62 | 0.1.62; clone: New schedule offers room (140); run-now by chat not offered in /help | Documented | local | partial |
| CP155 | Needs you | Memory’s mail questions grouped, max three a day | Release note 0.1.62 | 0.1.62; clone: no mail reading | Documented | local | missing |
| CP156 | Computer | No typing into password/code/card fields; stop on focus move | Release note 0.1.62 | 0.1.62; clone: no computer use | Documented | mac | missing |
| CP157 | Voice | Ignore own voice echo; "Not sent" with Send | Release note 0.1.62 | 0.1.62; clone: no voice | Documented | mac | missing |
| CP158 | Voice | "Say stop" said once; spoken answer matches outcome | Release note 0.1.62 | 0.1.62; clone: no voice | Documented | mac | missing |
| CP159 | Computer | Agent cursor only while using Mac | Release note 0.1.62 | 0.1.62; clone: no computer use | Documented | mac | missing |
| CP160 | Voice | "Hey Linus" listener restarts itself | Release note 0.1.62 | 0.1.62; clone: settings row "Unavailable" (100-settings-linus) | Documented | mac | stub |
| CP161 | Voice | Notch pill says what to do when mic refused | Release note 0.1.62 | 0.1.62; clone: no voice | Documented | mac | missing |
| CP162 | Plans | Cloud+Mac plan sign-in dialog | Release note 0.1.62 | 0.1.62; clone: no cloud | Documented | cloud | missing |
| CP163 | Chat | Stop remains while helpers work, ends helpers | Release note 0.1.62 | 0.1.62; clone: Stop on delegated job (124); parent/child stop not exercised, app/jobs.py | Documented | local | partial |
| CP164 | Runs | Moved agent ends waiting work with location | Release note 0.1.62 | 0.1.62; clone: single location | Documented | local | missing |
| CP165 | Files | Files reach cloud-computer agents; card says where; Permission chip | Release note 0.1.62 | 0.1.62; clone: no cloud computer | Documented | local | missing |
| CP166 | Status | Status line changes at a readable pace | Release note 0.1.62 | 0.1.62; clone: sidebar Done/Failed/Needs you stable (220) | Documented | local | works |
| CP167 | Models | OpenRouter heading explains key requirement | Release note 0.1.62 | 0.1.62; clone: no keys | Documented | cloud | missing |
| CP168 | Brain | Several changes to one note arrive as one card; stale note closes card | Release note 0.1.62 | 0.1.62; clone: single /correct proposals (app/note_requests.py); batching not found | Documented | local | partial |
| CP169 | Brain | Choose documents list finishes loading | Release note 0.1.62 | 0.1.62; clone: no connected app | Documented | local | missing |
| CP170 | Voice | Mute mic while talking (button, ⌘⇧M) | Release note 0.1.61 | 0.1.61; clone: no voice | Documented | mac | missing |
| CP171 | Approvals | One card shape for every approval, named yes | Release note 0.1.61 | 0.1.61; clone: local cards: No/Edit/Save…(013); no email send, post or command cards | Documented | local | partial |
| CP172 | Permissions | No asks for edits in agent’s own folder until outside content read | Release note 0.1.61 | 0.1.61; clone: every write asks under Ask me first (150) | Documented | local | missing |
| CP173 | Models | Cloud/This Mac toggle and effort slider in model menu | Release note 0.1.61 | 0.1.61; clone: 122 | Documented | cloud | missing |
| CP174 | Rooms | Room rules readable and editable in room Memory with version history | Release note 0.1.61 | 0.1.61; clone: rules shown with Edit (084,087); no rules version history seen | Documented | local | partial |
| CP175 | Brain | Choose documents from Notion/Drive etc. | Release note 0.1.61 | 0.1.61; clone: no connectors | Documented | local | missing |
| CP176 | Plans | Claude sign-in expiry warning | Release note 0.1.61 | 0.1.61; clone: no plans | Documented | cloud | missing |
| CP177 | Needs you | "Grok sent you an agent" item | Release note 0.1.61 | 0.1.61; clone: no inbound agent | Documented | local | missing |
| CP178 | Permissions | Allow in this chat stops after outside content | Release note 0.1.61 | 0.1.61; clone: no "Allow in this chat" | Documented | local | missing |
| CP179 | Media | Video full screen | Release note 0.1.61 | 0.1.61; clone: plain <video> preview (web/artifacts.css:66); not exercised | Documented | local | partial |
| CP180 | Notch | Says "Starting on your Mac" rather than Thinking | Release note 0.1.61 | 0.1.61; clone: no remote pickup | Documented | mac | missing |
| CP181 | Runs | Stop works on OpenCode; stop retrying dead app; nothing sent twice | Release note 0.1.61 | 0.1.61; clone: no OpenCode or app sends | Documented | local | missing |
| CP182 | Import | Long knowledge files split into pages; hire sheet lists what did not come across | Release note 0.1.61 | 0.1.61; clone: preview states omissions (172); splitting not exercised | Documented | local | partial |
| CP183 | Apps | Empty Notion page guidance; MCP list after reload; Browser tab steps aside; room settings fit | Release note 0.1.61 | 0.1.61; clone: browser panel switches cleanly (130-*), room settings fit (083); Notion absent | Documented | cloud | partial |
| CP184 | Security | Closing "Confirm it’s you" is not an error | Release note 0.1.61 | 0.1.61; clone: no identity check | Documented | mac | missing |
| CP185 | Import | Import GPT/Gem/Grok text, skill zip, Claude Code agent, export, AGENTS.md, CrewAI, Hermes etc. with preview; starts Ask me first | Release note 0.1.60 | 0.1.60; clone: 171,172; formats listed: Markdown, text, JSON, Claude projects, agents.yaml, ZIP | Documented | local | partial |
| CP186 | Notch | Spoken answers as cards | Release note 0.1.60 | 0.1.60; clone: toggle "Show answers as cards" lists local results only (100-settings-notch) | Documented | mac | stub |
| CP187 | Import | Another tool sends an agent over MCP, 7-day link | Release note 0.1.60 | 0.1.60; clone: brain_mcp is read-only | Documented | local | missing |
| CP188 | Remote | Turns from phone/browser start at once | Release note 0.1.60 | 0.1.60; clone: no remote | Documented | cloud | missing |
| CP189 | Workspace | Switching workspace never carries a chat across | Release note 0.1.60 | 0.1.60; clone: run log (switch to Second Co and back) | Documented | local | works |
| CP190 | Apps | Sign-in ask says to press "I’ve signed in" | Release note 0.1.60 | 0.1.60; clone: no browser sign-ins | Documented | cloud | missing |
| CP191 | Security | Background commands skip shell startup files | Release note 0.1.60 | 0.1.60; clone: no commands | Documented | mac | missing |
| CP192 | Commands | Long commands keep running with Leave running / Stop | Release note 0.1.59 | 0.1.59; clone: no commands | Documented | mac | missing |
| CP193 | MCP | Custom MCP on network/Tailscale with bearer token in Keychain | Release note 0.1.59 | 0.1.59; clone: loopback only, no token (118) | Documented | local | partial |
| CP194 | Status | Accurate status; sign-in stops name the account | Release note 0.1.59 | 0.1.59; clone: queued/thinking/failed statuses; no accounts | Documented | local | partial |
| CP195 | Notifications | Unanswered question notifies after 2 minutes | Release note 0.1.59 | 0.1.59; clone: no such timer found (inferred) | Documented | local | missing |
| CP196 | Schedules | Schedule status Working/Waiting/Stuck with Retry/Skipped | Release note 0.1.59 | 0.1.59; clone: Scheduled/skip-missed and Recent runs (143); no Mac-away states | Documented | local | partial |
| CP197 | Schedules | Run now waits for Mac; "Schedule stopped" only when true | Release note 0.1.59 | 0.1.59; clone: single local host | Documented | local | missing |
| CP198 | Runs | Follow-on turn remembers prior turn | Release note 0.1.59 | 0.1.59; clone: ollama request log contained earlier turns | Documented | local | works |
| CP199 | Security | PATH read without running startup files | Release note 0.1.59 | 0.1.59; clone: no commands | Documented | mac | missing |
| CP200 | Security | OpenCode approvals only from user; settings reset; tokens off process list | Release note 0.1.59 | 0.1.59; clone: no OpenCode/Claude runner | Documented | mac | missing |
| CP201 | Rooms | Per-room Access with per-member overrides | Release note 0.1.58 | 0.1.58; clone: Room access row (083); no per-agent override | Documented | local | partial |
| CP202 | Permissions | Yes / Yes, don’t ask again / No | Release note 0.1.58 | 0.1.58; clone: cards offer No/Edit/yes (013) | Documented | local | missing |
| CP203 | Permissions | Full access sends/deletes in apps without asking; payments still ask | Release note 0.1.58 | 0.1.58; clone: "Just do it" covers private local saves only (150) | Documented | local | missing |
| CP204 | Models | ChatGPT agents on full access | Release note 0.1.58 | 0.1.58; clone: no ChatGPT runner | Documented | cloud | missing |
| CP205 | Chat | Made videos, pictures, pages, files show under reply | Release note 0.1.58 | 0.1.58; clone: saved page shows as a chip (150); no media | Documented | local | partial |
| CP206 | Agents | Find my agents keeps names, progress, background, team suggestion | Release note 0.1.58 | 0.1.58; clone: export upload flow only (173; docs/DISCOVERY.md); not run with data | Documented | local | partial |
| CP207 | Models | Sign in from model menu | Release note 0.1.58 | 0.1.58; clone: 122 | Documented | cloud | missing |
| CP208 | Plans | Accounts stay signed in / Keychain removal | Release note 0.1.58 | 0.1.58; clone: no accounts | Documented | cloud | missing |
| CP209 | Browser | Clicks work while covered; page kept; forms, checkboxes, dates | Release note 0.1.58 | 0.1.58; clone: reader only, no clicking | Documented | local | missing |
| CP210 | Security | OpenCode commands cannot persist jobs | Release note 0.1.58 | 0.1.58; clone: no commands | Documented | mac | missing |
| CP211 | Notch | Needs-you count excludes snoozed, hides Done on answered rows, clears on user change | Release note 0.1.58 | 0.1.58; clone: 190 count 2 matches list; snooze exists | Documented | mac | partial |
| CP212 | Setup | Reopens after Screen Recording; commit messages not refused | Release note 0.1.58 | 0.1.58; clone: no native app/commands | Documented | local | missing |
| CP213 | Permissions | Full Disk Access item | Release note 0.1.57 | 0.1.57; clone: "No folder access" (100-settings-devices) | Documented | local | stub |
| CP214 | MCP | Localhost MCP servers for own chats | Release note 0.1.57 | 0.1.57; clone: operator flag --tool-url; dialog only (118) | Documented | local | partial |
| CP215 | Errors | Line naming macOS permission with button | Release note 0.1.57 | 0.1.57; clone: no native | Documented | local | missing |
| CP216 | Security | Sign-in and Apple app data blocked from commands; page load interruption | Release note 0.1.57 | 0.1.57; clone: no commands/native | Documented | mac | missing |
| CP217 | Security | Keychain passwords out of reach; commands on files work; Linus says why a reply failed | Release note 0.1.56 | 0.1.56; clone: folder sync skips secret files (202); failure reason shown in chat | Documented | mac | partial |
| CP218 | Notch | Turn the notch off (setting and menu) | Release note 0.1.56 | 0.1.56; clone: 100-settings-notch | Documented | mac | works |
| CP219 | Security | Protected sign-in files; ChatGPT settings file moved; Terminal login untouched | Release note 0.1.55 | 0.1.55; clone: no CLI runner | Documented | mac | missing |
| CP220 | Security | Unreviewed tools ask or are refused | Release note 0.1.54 | 0.1.54; clone: custom tool review required per call (100-settings-connections) | Documented | mac | partial |
| CP221 | Notch | Dismiss drafts/approvals from notch | Release note 0.1.54 | 0.1.54; clone: docs claim; notch shows Review only (190) | Documented | mac | partial |
| CP222 | Brain | Unreadable stored file not resent each scan | Release note 0.1.54 | 0.1.54; clone: skip reasons shown (202); repeat scan not tested | Documented | local | partial |
| CP223 | Notifications | Schedule notification and Slack link open the run | Release note 0.1.53 | 0.1.53; clone: no OS delivery or Slack | Documented | local | missing |
| CP224 | Usage | Plan usage rings fill after open | Release note 0.1.53 | 0.1.53; clone: no plans | Documented | cloud | missing |
| CP225 | Chat | No "is closing" errors or endless loops on ChatGPT | Release note 0.1.53 | 0.1.53; clone: no ChatGPT | Documented | local | missing |
| CP226 | Models | Newest Claude/GPT models with background download | Release note 0.1.52 | 0.1.52; clone: no plans | Documented | cloud | missing |
| CP227 | Approvals | Notch and chat word questions the same: Deny/Always allow/Allow once | Release note 0.1.52 | 0.1.52; clone: no command questions | Documented | local | missing |
| CP228 | Linus | Chief of staff named Linus; "Hey Linus" | Release note 0.1.51 | 0.1.51; clone: name everywhere; voice unavailable | Documented | local | partial |
| CP229 | Setup | Permissions tick as soon as granted | Release note 0.1.51 | 0.1.51; clone: static text (003-step4) | Documented | local | missing |
| CP230 | Runs | Stays signed in while hidden; synced folder moved message; browser step messages | Release note 0.1.51 | 0.1.51; clone: folder sync present; others absent | Documented | local | partial |
| CP231 | Models | OpenCode: key, Copilot, local model, free models | Release note 0.1.50 | 0.1.50; clone: "No local Ollama models configured"; OpenCode disconnected | Documented | cloud | stub |
| CP232 | Setup | Suggest up to 3 agents from recent Claude Code/Codex chats | Release note 0.1.50 | 0.1.50; clone: needs manual export (173) | Documented | local | partial |
| CP233 | Permissions | Linus has files and terminal with access levels; Full access from the question | Release note 0.1.50 | 0.1.50; clone: no terminal | Documented | local | missing |
| CP234 | Rooms | Room on This Mac with own folder and browser, agents take turns | Release note 0.1.50 | 0.1.50; clone: per-room browser history (100-settings-privacy); no folder | Documented | local | partial |
| CP235 | Runtime | Tested versions of CLIs managed | Release note 0.1.50 | 0.1.50; clone: no CLIs | Documented | local | missing |
| CP236 | Dock/notch | Notch and dock stay across desktops; size for MacBook camera | Release note 0.1.50 | 0.1.50; clone: in-page only | Documented | mac | missing |
| CP237 | Voice | Hovering while talking keeps conversation; Free plan voice explainer | Release note 0.1.50 | 0.1.50; clone: no voice | Documented | mac | missing |
| CP238 | Browser | Asks before submit or upload | Release note 0.1.50 | 0.1.50; clone: no form actions | Documented | local | missing |
| CP239 | Plans | Warn me first with no window open | Release note 0.1.50 | 0.1.50; clone: no plans | Documented | cloud | missing |
| CP240 | Notch | Faces of working agents, out-of-credit, muted mic | Release note 0.1.49 | 0.1.49; clone: in-window counts only (190) | Documented | mac | partial |
| CP241 | Permissions | Asks before command/file change in notch or chat: once, run, always | Release note 0.1.49 | 0.1.49; clone: no commands | Documented | local | missing |
| CP242 | Dock | Dock chat opens at once, steps aside, click outside closes | Release note 0.1.49 | 0.1.49; clone: 160 (in window) | Documented | mac | works |
| CP243 | Notch | Steady width, mark or Linus at rest; Hey Linus off by default | Release note 0.1.49 | 0.1.49; clone: At rest choice (100-settings-notch) | Documented | mac | partial |
| CP244 | Dock | Pin agents to edge over any app; side and display | Release note 0.1.48 | 0.1.48; clone: in-window dock, side/size (100-settings-dock); no display choice | Documented | mac | partial |
| CP245 | Keys | Change or turn off Talk and Open-notch keys; ⌘/ help | Release note 0.1.48 | 0.1.48; clone: notch key change and toggle; no talk key (web/shortcuts.js) | Documented | local | partial |
| CP246 | Settings | All settings searchable, undo, Mac settings included | Release note 0.1.48 | 0.1.48; clone: search works (192); Mac items inert | Documented | local | partial |
| CP247 | Chat | Links open beside chat; finish sound; send key, steps | Release note 0.1.48 | 0.1.48; clone: controls present; sound via AudioContext (web/notifications.js:73), not heard | Documented | local | partial |
| CP248 | Frame | Top row workspace, narrow sidebar, AM/PM times | Release note 0.1.48 | 0.1.48; clone: 010 | Documented | mac | works |
| CP249 | Setup | Back step, own API key on plan step, strongest three ticked | Release note 0.1.48 | 0.1.48; clone: Back exists (003); no key, 0 of 5 ticked | Documented | local | partial |
| CP250 | Plans | Cancel ChatGPT sign-in; account removal moves agents; limits say reset; "Linus can use this Mac" off | Release note 0.1.48 | 0.1.48; clone: no accounts | Documented | cloud | missing |
| CP251 | Setup | Installer moves app to Applications and closes installer | Release note 0.1.47 | 0.1.47; clone: python -m app only | Documented | local | missing |
| CP252 | Setup | Onboarding resumes after quit; no blank screen | Release note 0.1.47 | 0.1.47; clone: loading text (169); resume not tested | Documented | local | partial |
| CP253 | Setup | Asks before reading chats; counts own chats | Release note 0.1.47 | 0.1.47; clone: manual export with confirm (173) | Documented | local | partial |
| CP254 | Plans | Plan remaining bars per account with reset; compact cards | Release note 0.1.46 | 0.1.46; clone: 100-settings-plans | Documented | cloud | missing |
| CP255 | Notch | Hover lists needs you, running row, Talk | Release note 0.1.46 | 0.1.46; clone: 190 lists needs you; no Talk; hover in-window | Documented | mac | partial |
| CP256 | Notch | Capsule on screens without notch | Release note 0.1.46 | 0.1.46; clone: setting and preview only | Documented | mac | partial |
| CP257 | Chat | Each reply starts once, with files | Release note 0.1.45 | 0.1.45; clone: 125-129 no duplicate runs | Documented | local | works |
| CP258 | Chat | Stop keeps what was written | Release note 0.1.45 | 0.1.45; clone: Stop works; no partial text since no streaming (127) | Documented | local | partial |
| CP259 | Plans | Weekly limit asks how to go on | Release note 0.1.45 | 0.1.45; clone: no plans | Documented | cloud | missing |
| CP260 | Browser | Browser taken only when needed, second task waits, 30 s timeout | Release note 0.1.45 | 0.1.45; clone: /browse queued reader (app/browsing.py); not exercised | Documented | local | partial |
| CP261 | Frame | No title bar; pointer only when acting | Release note 0.1.45 | 0.1.45; clone: browser tab | Documented | mac | missing |
| CP262 | Frame | One agent list, Linus first, each with chat, files, schedules, skills, apps | Release note 0.1.44 | 0.1.44; clone: 010,130-* | Documented | mac | works |
| CP263 | Marketplace | Hire agents and teams, choose what each can do | Release note 0.1.44 | 0.1.44; clone: 073,075-078 (tool choice in team flow) | Documented | local | works |
| CP264 | Rooms | Several agents and teammates; lead splits work and reports | Release note 0.1.44 | 0.1.44; clone: standing work splits by line (087); no lead reasoning | Documented | local | partial |
| CP265 | Runs | This Mac or Cloud from the model menu | Release note 0.1.44 | 0.1.44; clone: no cloud | Documented | local | missing |
| CP266 | Planning | Agent writes a plan first, checks work against it | Release note 0.1.44 | 0.1.44; clone: app/plans.py makes literal proposals only | Documented | local | missing |
| CP267 | Look | Dark looks, accent, agent colours, text size | Release note 0.1.44 | 0.1.44; clone: 110,111 | Documented | mac | works |
| CP268 | Needs you | All asks at top of agent list with what and since when | Release note 0.1.44 | 0.1.44; clone: 092,152 | Documented | local | works |
| CP269 | Devices | Keep this Mac awake | Release note 0.1.44 | 0.1.44; clone: select disabled (100-settings-devices) | Documented | mac | stub |
| CP270 | Security | Pages and previews isolated from app | Release note 0.1.44 | 0.1.44; clone: script escaped (056); previews rasterised in subprocess (app/previews.py) | Documented | mac | partial |
| CP271 | Notch | Strip states, app logo, step progress; captions and glass cards | Release note 0.1.43 | 0.1.43; clone: simple in-page pill (190) | Documented | mac | missing |
| CP272 | Approvals | 5-second Undo after Send/Approve | Release note 0.1.43 | 0.1.43; clone: no "Undo" delay; approve applies at once (013) | Documented | local | missing |
| CP273 | Notch | Hover shows list or current task; voice light; menu bar mark | Release note 0.1.43 | 0.1.43; clone: list on open (190); no voice light or menu bar | Documented | mac | partial |
| CP274 | Runs | One reply at a time per chat on own plan, says waiting; Connect and email cards in chat | Release note 0.1.43 | 0.1.43; clone: 125; connect cards are "Disconnected" | Documented | local | partial |
| CP275 | Runtime | Agently-managed Claude Code/Codex install | Release note 0.1.43 | 0.1.43; clone: none | Documented | local | missing |
| CP276 | Mail | Drafted email shows Cc/Bcc and sends full text | Release note 0.1.43 | 0.1.43; clone: To/Cc saved as .eml (153); no Bcc field, no send | Documented | cloud | partial |
| CP277 | Models | Images reach the model on own plans | Release note 0.1.42 | 0.1.42; clone: 210: image attachment fails | Documented | cloud | missing |
| CP278 | Platform | Quit always finishes | Release note 0.1.41 | 0.1.41; clone: no native app | Documented | mac | missing |
| CP279 | Brain | Folder up to 100,000 items, storage picker, 50 MB docs, pause/Resume | Release note 0.1.41 | 0.1.41; clone: 256 files / 100 MB per selection (202) | Documented | local | partial |
| CP280 | Voice | Push to talk ⌘⇧Space with pointing | Release note 0.1.41 | 0.1.41; clone: no voice | Documented | mac | missing |
| CP281 | Computer | Reads screen, points, finds/moves/saves documents; Chrome extension | Release note 0.1.41 | 0.1.41; clone: "unavailable" (130-panel-Computer) | Documented | mac | missing |
| CP282 | Security | Never reads password managers, hidden files etc. | Release note 0.1.41 | 0.1.41; clone: folder sync skips .env (202) | Documented | mac | partial |
| CP283 | Notch | Notch stays open while pointer rests | Release note 0.1.41 | 0.1.41; clone: not tested natively | Documented | mac | partial |
| CP284 | Setup | Clean restart at end of setup; crash/hang reports | Release note 0.1.40 | 0.1.40; clone: no native app, no reporting | Documented | local | missing |

## What Mercury has to add (by weight)
1. A real agent runtime: model providers (keys and the user's own Claude/ChatGPT/Gemini/Grok/OpenCode plans), streaming, model-chosen tool calls, plans, shell and file tools with the permission ladder (read-only auto-run, allow once / in chat / always, undo-send).
2. Connectors with real OAuth and reads/writes (Gmail first), and MCP client with auth, network servers, long results.
3. Mac layer: notch, system dock, menu bar, screen and app control, browser control with clicking and forms, voice ("Hey Linus", push to talk), permissions, login item, keep-awake, self-update, OS notifications.
4. Languages (20 with RTL), image input, rich replies (tables, media).
5. Cloud or always-on runner, phone, billing and plan usage, real accounts and invite delivery.

## Bugs met (steps to reproduce)
1. **PDF and Word export return HTTP 500** on the documented install. Install only the packages README lists; Artifacts > New page > Export > PDF or Word. Log: `ModuleNotFoundError: No module named 'reportlab'` at app/library.py:240. README omits reportlab, python-docx, pypdf, Pillow, pypdfium2, lxml.
2. **Misleading image upload error** in the same install: upload any PNG; 422 "This image can’t be decoded. Try a smaller PNG…".
3. **Plain chat always fails on a fresh install.** Send "hello, what can you do?"; reply is a refusal marked Failed. Linus's greeting invites free-form requests.
4. **Hire "Draft" names the agent from the first words.** Hire > "Watch overdue invoices and remind customers every Friday" > Draft; name is "Watch overdue invoices and", no schedule for Friday.
5. **Image attachment cannot be sent.** Add > Attach files > PNG, ask about it: "An attachment has no readable text".
6. **"Thread" opens a blank chat.** Press Thread under any reply; only the prompt as title, no exchange.
7. **Tables and task boxes print raw** in chat replies and pages. New page with `| a | b |` and `- [ ] x`.
8. **Pending cards die when the chat mode changes.** Leave a /draft and /file card open, switch Ask me first > Read only; they end as "Agent settings changed. Please retry." with no warning.
9. **Language picker has one choice.** Settings > Appearance > Language.
10. **Palette misses settings words.** Ctrl+K, type "dark" or "language": 0 results. One Arrow Down then Enter still asks Linus instead of opening the first match (the first "result" is the ask row).
11. **Canvas stays in edit mode** after leaving and returning (press Customize, go to another rail item, come back).
12. **Edited note keeps the old auto-title**: a note titled from "…$900 per kit" still shows $900 in lists after the body changes to $950.
13. **Plain-language schedule silently ignored** unless the cadence leads: "+ New schedule" > send "Set up a schedule to brief me on today every weekday at 7"; editor opens with defaults and the sentence as prompt.
14. **Second server on the same database can take the job queue.** Run two servers on one `--db`, only one with AGENTLY_OLLAMA_MODELS; runs fail "The configured model is unavailable" when the other holds the worker lock (app/worker.py:_run). Multi-process use is an edge case.
15. **Raw browser error as a toast** when clipboard write is denied (Copy response; seen only in headless).
16. **Toasts cover composer controls** (mode button) for a few seconds (015, 167).

Console and network errors seen were all from the cases above, from deliberate tests (403 disabled site, 500 injected on /api/session, offline), from my server restarts, or: 422 on `job.send` for "@Weekly numbers /help" while that agent was archived (message "Choose a unique recipient with Delegate." does not say it is archived), and 410 on `/api/catalog` after sign-out.

## Limits
- Ollama only, at 127.0.0.1:11434, non-streaming, 90 s timeout, reply cut at 100,000 characters (app/worker.py); num_predict 512/2048/2048/4096 by effort.
- Three local tasks per person; one per chat (100-settings-run).
- Uploads 50 MB per file; folder selection 256 files and 100 MB; 25 skills on; photo 215 KB.
- Personal export kept 7 days.

## Not established
- Browser reading, website import, outside (A2A) agents and custom MCP tools: each needs an operator flag and a reachable public or loopback service; only the gated dialogs were checked.
- Real Ollama or any hosted model behaviour (fixture only).
- Side by side beyond three panes; discovery from a real export; "Bring it over" import; bug report download contents; picture-in-picture dock; OS notification delivery and sounds.
- Rows marked "inferred" in the evidence come from code search, not a run. No Mac was available, so nothing native was checked.
