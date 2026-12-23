# Nothing hollow

Tony's words: some features do not work because they have no backend. That is right, and this page lists every one of them. On 23 December 2026 three readers went through every screen of the installed app and its code: 156 features, of which 39 worked at once, 30 worked after a setup step, 40 worked by half, 16 did nothing, 12 were missing, and 19 need a server that did not exist.

The rule from now on: **a control does what it says, or it is not there.** What needs a server says so in one sentence and leads to it.

Fixed by: "joined, in the new app" means built, tested and part of the next app version. N is a ticket on this page, B is in [BRAIN.md](BRAIN.md), M in [MEETINGS.md](MEETINGS.md), S in [SERVER.md](SERVER.md), C in [CONNECT.md](CONNECT.md), L in [ABILITIES.md](ABILITIES.md), R and D in [README.md](README.md). Lanes are in `../lanes/`.

## Tickets

### N1 The first model (M)
- **Do:** without a model, an empty chat and a failed reply have one button "Connect a model" that opens the right step; the model menu has "Add a model"; when the first model is connected, Mercury offers once to give it to all agents that are still on Local tools, with their names; agents hired later get it by themselves. Setup also offers what `offerCodingChats()` from `shell/coding-chats.js` finds.
- **Tests:** a new workspace, no model, three agents: connect one, press yes, all three answer with it; "no" is kept; an agent with an own choice is left alone.
- **Files:** `apps/desktop/src/shell/{conversation,model-picker,first-run,models}.js`, `crew-core/src/model_status.rs`.

### N2 Buttons in the Brain that only pretend (S)
- **Do:** "Draft it with Mercury" and "Edit with Mercury" start a real job: the lead reads what is saved about this area, writes the text with its sources, and it waits in To review. Without a model the buttons are not there. "Who uses it" is counted from what agents really read, or goes.
- **Tests:** a draft without a source is not offered; pressing twice makes one job. **Files:** `shell/brain.js` (near lines 84 to 106), `crew-core/src/{brain,company}.rs`.

### N3 Outside agents you can really add (M)
- **Do:** adding an address asks on a card whether Mercury may talk to it, shows what the other side says about itself, and stores the yes like a website. Today every address is refused, because only a start option can allow one. A key is kept in the Keychain and sent only to that address; ways to sign in that are not built are not offered. Each message to it is recorded and respects On-device only.
- **Tests:** a small agent server of our own; another address after a redirect is refused; removal ends it. **Files:** `local-brain-server/src/crew/{people,launch}.rs` (the routes `add_outside` and `ask_outside`), `crew-core/src/outside.rs` (its check also reads the stored yes; the option `--agent-origin` keeps working), `shell/connections.js` (near lines 22 and 68).

### N4 Your own AI apps in a room (M)
- **Do:** a key for an AI tool can be given one room or several: the tool can list, read what came after it joined, and write there under its own name. Its words count as outside words. "Access code" goes from Settings until the server gives it a real function (S11).
- **Tests:** a room key sees nothing else; removal works at once. **Files:** `mcp-server/src/{clients,tools}.rs`, `local-brain-server/src/{brain_mcp,connect_routes}.rs`.

### N5 Rows without any effect (S)
- **Do:** these go: the Billing page and plan rows, the Language menu with one choice, "Old copies", the cloud computer row. "Logs and caches" stays: its button "Clear logs" works. Phone, Invite and Join become one honest line: "For this Mercury has to run on a server", with a link to how, and become the real thing when a company is connected. The link opens a short page inside the app, `docs/hosting/README.md`, written with this ticket: what a server is for, and that it is being built. S13 replaces the text.
- **Tests:** a test presses every control of every screen and of the command menu in the finished interface, once without and once with a model, and fails when nothing changes, nothing opens and nothing is said. **Files:** `shell/{settings,settings-search,connections,devices,people,teams}.js`, `docs/hosting/README.md`.

### N6 Automations that think (M)
- **Do:** an automation may ask the chosen model, with the tools it is allowed, or it becomes a schedule of an agent. One list with one word for each state. Existing automations keep running as they are.
- **Files:** `orbs-runtime/src/lib.rs` (near line 291), `crew-core/src/schedules.rs`, the Automations view. **Needs:** lane `schedules`.

### N7 The old "department server" (S)
- **Do:** its server never was part of this repository. The screens are shown only when an address is already set; everybody else is led to "Connect to a company" (C1, C2). **Needs:** C1, and Tony's yes (D9).

### N8 Secrets an agent may use (M)
- **Do:** Settings, Secrets: a name, a value kept in the Keychain, and which agents and apps may use it. An agent sees the name, never the value; the value is put in only when a call leaves for the address it belongs to. Filling in website logins stays out until Tony decides.
- **Tests:** the value is in no chat, log, record, export or backup; the wrong address never gets it.

## The whole list

### Chat, agents, rooms, schedules

| Feature | Where | Seen on 23 December | What was missing | Fixed by |
| --- | --- | --- | --- | --- |
| Claude, ChatGPT, Gemini, Grok plans | Settings, Plans and keys; setup | does nothing | Screens and routes over the engine's program support. | joined, in the new app |
| Agent uses the Mac from a chat | Chat side panel, Computer | does nothing | Chat tools on top of Hover. | lane `control` |
| Outside agents (Agent Card) | Settings, Connected agents | does nothing | A way in the app to allow an address. | N3 |
| Your AI apps and agent access code in rooms | Settings, Connected agents | does nothing | Room access for outside clients; approving joiners. | N4, S11 |
| Talking with Mercury (voice conversation, spoken answers, 'Hey Mercury') | Command menu 'Talk to Mercury'; Settings, Mercury | does nothing | Speech loop and spoken replies; no wake word planned. | joined, in the new app |
| Lead agent hiring, scheduling, editing agents from chat | Chat with Mercury | missing | Lead change tools and their cards. | joined, in the new app |
| Lead passes work to another agent by itself | Chat, rooms | missing | A hand-over tool for the model, with limits. | lane `rooms` |
| Plan limits, usage allowance, fallback when used up | Plans and keys, model button, status bar | missing | Reading limits from the plan programs. | joined, in the new app |
| Schedule from one sentence with a model; look-first; sleeping tasks | Schedules | missing | Model proposal, news check, wake on date or event. | lane `schedules` |
| Lead leading a room: routing, plan card, helpers | Rooms | missing | Hand-over, plan card, parallel tasks, report. | lane `rooms`, L7 |
| Needs you from mail, chat, issues and calendar | Canvas | missing | An inbox module that reads connected accounts. | lane `inbox` |
| Setup wizard | First open, #setup | half | Guided model install and company profile. | joined, in the new app |
| Hire sheet ('describe the job') | Hire an agent | half | A model drafting rules, apps, schedules and stop points; setup cards after hiring. | joined, in the new app |
| Build with Mercury / build a custom team | Marketplace, Teams | half | The lead drafting a custom team. | joined, in the new app |
| Agent editor and abilities | Agent settings | half | Reference pages, assistant beside the editor. | joined, in the new app |
| Agent browser | Chat side panel, Browser; /browse | half | A real browser the agent can drive. | joined, in the new app |
| Import an agent and find agents from AI history | Marketplace | half | Local session import, skills and app requests. | joined, in the new app |
| Own MCP servers added under Mind, Connections | Mind, Connections | half | One connection list that agents read. | lane `apps` |
| Pages | Artifacts, Pages | half | Editor, tables, folders, templates. | joined, in the new app |
| Office files on request (Word, Excel, slides, PDF) | Chat | half | A file tool and two formats. | lane `office` |
| Emails an agent writes: edit and send | Chat, Drafts | half | Editable mail card with certain sent state. | lane `mail` |
| Mercury section: automations | Mind, Automations | half | Model-driven runs. | N6 |
| Home (Canvas) widgets and layout | Canvas | half | Ask widget, connected-app widgets. | lane `schedules`, L2 |
| Notch | Settings, Notch; Mac top edge | half | All waiting cards, live status, position. | joined, in the new app |
| Schedules while the Mac sleeps or is off | Schedules | needs a server | An always-on runner. | S6 |
| Cloud computer / hosted agents | Settings, How agents run; agent editor | needs a server | A hosted runtime. | S6 |
| Public page links and shared agent links | Page and agent share | needs a server | A reachable server. | S12 |
| Phone companion | Settings, Devices | needs a server | Phone app and relay. | N5, then C4 |
| Invite people and work together | Settings, Workspace; rooms | needs a server | Accounts, sync, shared server. | S2, S3, C1 |
| Billing, credits, invoices | Settings, Billing | needs a server | Billing provider. | N5 |
| Plain chat with no model | Agents, chat | needs a setup step | No model is included or set up for the person. | N1 |
| Delegate from the + menu | Chat composer | needs a setup step | Existing agents do not pick up the newly connected model. | N1 |
| Model picker | Composer model button | needs a setup step | A model. | N1 |
| Ollama, LM Studio, API keys, custom server | Mind, Connections, Models | needs a setup step | Keys are not checked on save (gap files). | joined, in the new app |
| Skills: write, assign, use | Marketplace, Skills | needs a setup step | When-to-use text and automatic choice. | joined, in the new app |
| App directory | Marketplace Apps; Settings, Connections | needs a setup step | One-click sign-in (no registered client IDs). | lane `apps`, D6 |
| Online account copy (Gmail, Calendar, Microsoft, GitHub, Slack, Notion) | Mind, Connections, Sign-in setup | needs a setup step | Registered app IDs. | D6 |
| Quick ask | Command-Shift-Space, Mac app | needs a setup step | Changeable key. | joined, in the new app |
| Dictation | Composer mic; meetings | needs a setup step |  | M2 |
| Hover (control the Mac by asking) | Settings, Hover | needs a setup step | Pointer guidance, use from chat. | lane `control` |

### Brain, notes, meetings, sources

| Feature | Where | Seen on 23 December | What was missing | Fixed by |
| --- | --- | --- | --- | --- |
| 'Draft it with Mercury' and 'Edit with Mercury' buttons | Brain > each area | does nothing | Model drafting of a brief slot from stored knowledge | N2, B6 |
| Brief filled automatically from documents; 'Who uses it' | Brain > Business, Customers, Product areas | does nothing | Extraction of brief lines with source and approval; per-area usage | N2, B6 |
| Own MCP server added under Mind | Mind > Connections > MCP | does nothing | Wiring into the agent tool list | lane `apps` |
| Outside agents that need a sign-in | Settings > Connections > Add an outside agent | does nothing | Credentialed agent calls | N3 |
| Quick capture from any app, screenshots, browser clipper | none | missing | Quick capture window, screenshot capture, share extension or browser extension | B3 |
| Meetings tied to the calendar: upcoming, pre-brief, auto-start, follow-up | Meetings | missing | Calendar feed, meeting detection, brief before and draft after | M9 |
| Mail, mentions and invites that need the person | Needs you | missing | Polling and judging of connected apps | lane `inbox` |
| One Brain: what you save is found everywhere | Brain, Notes, Meetings, Ask | half | One index and one retrieval over vault notes, meetings, tasks and crew knowledge, with shared permissions | B2 |
| Search by meaning | Search, Ask, agent Brain search | half | Meaning search over crew knowledge; chunked embeddings | lane `brain`, B2 |
| Ask with citations, no model | Chat, ⌘K Ask, Mind > Ask | half | Composed answers need a model; no ranking by meaning | B2 |
| Old Office files, scanned PDFs, ZIP, email, audio | Brain upload | half | OCR, email files, audio to transcript, clear refusal text | B3, M2 |
| Save a link | Mind > Ask (paste a link) | half | Fetch and keep the readable text | B3 |
| Two connection screens and source list | Settings > Connections vs Mind > Connections vs Brain > Sources | half | One connections model, marked read-live or copied | lane `apps` |
| Meeting notes from a pasted or typed transcript | Mind > Meetings | half | Model-based summary, sentence-level extraction, templates | M4 |
| Speaker names | Meeting transcript | half | Speaker separation and naming | M8 |
| Edit, share or reuse a meeting | Meeting page | half | Edit screen and Brain ingestion | M1, B2 |
| Email drafts written by agents | Chat, mail cards | half | Send and save-to-drafts through the connected Gmail or Outlook, send states | lane `mail` |
| Downloads and office files | Artifacts, file preview | half | XLSX and PPTX output | lane `office` |
| Export everything | Settings > Privacy | half | Vault files in the archive | B4 |
| Backups | Settings > Privacy | half | Vault in backups, a chosen second location | B4 |
| Company Brain for other AI tools | Settings > Connections | half | Keys and HTTP access for the crew Brain | joined, in the new app |
| Automations | Mind > Automations | half | Model-driven runs | N6 |
| Graph, Brain view, Canvas, Alerts | Mind > Graph, Brain, Canvas, Alerts | half | Crew knowledge as nodes; extracted people and companies | B6 |
| Shared team Brain, sync between people and devices | Brain (workspace sharing) | needs a server | Hosted server with accounts, permissions, sync and file storage | S5, C6 |
| Department gateway: send, pull skills, recall | Mind > Enterprise; 'Send to department' | needs a server | A deployed control plane | N7, C2 |
| Always-on syncing, webhooks, joining meetings while the Mac sleeps, phone access | Sources, Meetings | needs a server | Hosted worker, webhook endpoints, meeting bot | S8, S12, M12 |
| Image descriptions | Brain > Add knowledge > Image; To review | needs a setup step | Automatic description and OCR | lane `brain`, B3 |
| Web page and whole-site sources | Add a source > Website; Sources | needs a setup step | More pages per site; website preference in ranking | lane `brain` |
| Connected folders (live sync) | Brain > Folders; Settings > Computer | needs a setup step | Restart requirement; caps of 256 files and 100 MB | lane `brain` |
| App directory: hosted sign-in apps | Settings > Connections | needs a setup step | Proof against real vendors | D6 |
| App directory: key and token apps | Settings > Connections | needs a setup step | Self-hosted Grafana token, Recharge token | lane `apps` |
| Gmail, Calendar, Drive, Outlook, Dropbox, Salesforce and other own-client apps | Settings > Connections | needs a setup step | A registered Mercury OAuth client (and Google verification), so one click works | D6 |
| Copying mail, calendar, Drive, Slack, Notion, GitHub, Linear into the Brain | Mind > Connections; Mind > Sign in | needs a setup step | Preconfigured OAuth; webhooks; link to the crew Brain | D6, B2, S12 |
| Mac sources: Apple Notes, Messages, Reminders, Podcasts, Things, WhatsApp, Obsidian, local folders | Mind > Connections > Mac | needs a setup step | Apple Calendar, Contacts and Apple Mail | B11, M9 |
| Mind tools for other AI apps over MCP | Mind > Connections > MCP | needs a setup step | Crew knowledge in these tools | B2 |

### People, sharing, settings

| Feature | Where | Seen on 23 December | What was missing | Fixed by |
| --- | --- | --- | --- | --- |
| Invite people, change or cancel an invitation | Settings > Workspace > Invite; Search > Invite people | does nothing | Delivery of the invitation and a way for the invitee to sign in | N5, then S3 |
| Join or decline a workspace | Welcome > View invitations; switcher > Invitations | does nothing | A second identity reaching this data | N5, then S3 |
| Outside agents on other servers (A2A) | Settings > Connected agents > Add an outside agent; Marketplace | does nothing | A way in the app to allow an origin; credential sign-in | N3 |
| Agent access code (outside agents ask to join) | Settings > Connected agents > Access code | does nothing | Public endpoint that receives join requests | N4, S11 |
| Give your own AI app access to your rooms | Settings > Connected agents > Your AI apps | does nothing | MCP scope for rooms | N4, S11 |
| Language | Settings > Appearance > Language | does nothing | Translations (French at least) | N5, D8 |
| Billing, plan, credits, invoices | Settings > Billing; Workspace > Plan | does nothing | Subscriptions, metering, invoices | N5 |
| Fresh proof (Touch ID) before sensitive changes | Settings > Privacy | missing | Proof of identity | joined, in the new app |
| Mail that comes in (an address for Mercury or an agent; mail that needs you) | None; Needs you | missing | Polling into Needs you (works on one Mac); a receiving address would need a server | lane `inbox` |
| Saved secrets, site logins and contact details for agents | Would be Settings | missing | Encrypted named secrets, per-agent grants, fill on websites | N8 |
| Roles: owner, admin, member; transfer and remove people | Settings > Workspace > People, the row menu | half | Real members | S3 |
| Groups / departments (called Teams) | Settings > Workspace > Teams | half | Group-based access and department scope for agents, rooms and Brain items | S3, S5 |
| Org chart, reporting lines, history slider | Brain > Org chart | half | Other people | S3, L6 |
| Share an agent with the workspace | Agent editor > Who can use it; rail > Share | half | Other users | S3 |
| Rooms with people | Room editor > People in the workspace you add | half | Other people, live updates between computers | S3 |
| Share pages, files, Brain items and schedules | Page or file > Who can see; Brain > Add knowledge audience; Schedule > Share with workspace | half | Readers | S3 |
| Read the company Brain from local AI tools | Settings > Connections > Tools that read your Brain | half | One-click client config and remote access | joined, in the new app |
| Routing rules and on-device privacy check | Mind > Enterprise > rules, Try the privacy check | half | Server targets to pick | N7, C2 |
| Plans and keys for models | Settings > Plans | half | Subscription sign-in and key setup on this page | joined, in the new app |
| Onboarding / first run | Setup dialog after creating a workspace; Settings > Mercury > Run setup again | half | Reading what the company does, connecting apps and models inside setup | joined, in the new app |
| Report a problem, help and support | Bug icon > Report a bug; CircleHelp menu | half | Somewhere to send it and in-app help | joined, in the new app |
| Sign-in and a second person's identity | Whole app (no sign-in screen) | needs a server | Accounts, sign-in, and one shared server database that each person's app talks to | S2, S3, C1 |
| Company server screen (Enterprise Brain): sign in, departments | Mind > Enterprise | needs a server | The server: /bridge/v1, token page, departments, review queue | N7, C2 |
| Send notes and meetings to departments, pull department skills | Mind > Enterprise; Push dialog on notes and meetings | needs a server | Receiving server | N7, C2 |
| Cloud computers: agents run while the Mac sleeps | Settings > Running agents; agent editor 'Runs on' | needs a server | Always-on worker | S6 |
| Slack bot: ask Mercury from Slack | None | needs a server | Slack app, event receiver, user mapping | S15, later |
| Webhooks that start a job | None | needs a server | Signed inbound URLs and a trigger type | S12 |
| Public links to pages, files or agents | None (Share a copy says there are none) | needs a server | Publishing and a web viewer | S12 |
| Email sent by Mercury (invites, reports, password links) | Invite dialog, Report a bug | needs a server | Transactional mail | later, needs a mail service |
| Phone: pair a device, iPhone companion | Settings > Devices > Your phone | needs a server | Companion client, pairing, relay, push | N5, then C4 |
| Updates | Settings > Devices > Updates | needs a server | Signed builds, release feed, Tauri updater | R2 |
| Connect Claude Desktop, Claude Code, Cursor to notes (MCP) | Mind > Connections > MCP | needs a setup step | Access from outside this Mac | S11 |
| Admin policy (managed settings) | No screen; macOS device profile | needs a setup step | A company admin console that sets policy for everyone | S6 |
| Connect models (Ollama, LM Studio, own API key); on-device only switch | Mind > Connections > Models; setup step 1 | needs a setup step | A model on a fresh Mac | N1 |
| Apps and account sync, Slack included | Settings > Connections (token) and Mind > Connections (accounts) | needs a setup step | A registered Mercury OAuth app or token broker for one-click | lane `apps`, D6 |
| Notch settings and dock settings | Settings > Notch, Dock | needs a setup step | Voice answers, haptics | joined, in the new app |
| This computer: login item, hide from sharing, keep awake, permissions, folders, tidy | Settings > Devices | needs a setup step | Truthful logs row | N5 |

Not in the list: 39 features that worked at once, and a few that only wait for a yes to a download or a permission of macOS (folders on this Mac, dictation, the dock, notifications).
