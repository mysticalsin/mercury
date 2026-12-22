# Mercury: feature inventory (commit cadbeb3, branch claude/keen-bell-9xqe7l)

Evidence paths: `S/`=crates/local-brain-server/src, `C/`=crates/workspace-core/src, `M/`=crates/mcp-server/src, `O/`=crates/orbs-runtime/src, `U/`=apps/desktop/src, `T/`=apps/desktop/src-tauri (all under mercury). "FG" = Mercury Field Guide PDF (describes "Mac 0.2.0"; this repo is 0.1.0). Line numbers marked ~ are approximate.

Status: **works** = exercised in this run (browser UI or HTTP against a temp vault on Linux). **works (code only)** = implementation read, not run (needs a Mac, a cloud account, or simply not invoked). **partial** = present with a defect or missing part. **stub** = stored or accepted but does nothing. **missing** = no code found.

Test run: `cargo test --workspace` 35/35 pass; `pnpm typecheck` clean; vitest 9/9; UI build OK (551 kB JS, chunk-size warning).

## Inventory

### CLI and process

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC001 | CLI | `local-brain serve` starts the HTTP server and optionally serves the built UI; default command; --host, --port (47200), --ui-dir | Run binary; UI and API on one port | S/main.rs:32,76,144 | Observed | local | works |
| MC002 | CLI | Global --vault option / RAIN_LOCAL_BRAIN_VAULT env picks the data folder (default ~/RainLocalBrain) | Start with flag; files written there | S/main.rs:22-35 | Observed | local | works |
| MC003 | CLI | `local-brain mcp` runs the MCP server over stdio | MCP client launches it | S/main.rs:81 | Observed | local | works (code only) |
| MC004 | CLI | `local-brain init --name` creates a vault and seeds it | Folder tree appears | S/main.rs:86 | Observed | local | works (code only) |
| MC005 | CLI | `local-brain connect <claude-desktop/claude-code/cursor/windsurf>` writes the client config | Config file updated, backup made | S/main.rs:98; M/connect.rs:164 | Observed | local | works (code only) |
| MC006 | CLI | `local-brain doctor` prints vault health, detected MCP clients and Ollama/LM Studio probe | Text report | S/main.rs:108; S/llm.rs:29 | Observed | local | works (code only) |
| MC007 | CLI | scripts/mac-open.sh builds and opens the Mac app (--quick: server plus browser); open-mac.command for Finder | Double-click | scripts/mac-open.sh; open-mac.command | Observed | mac | works (code only) |
| MC008 | Build | CI workflow (cargo test/clippy, UI typecheck/test/build) and release workflow for desktop and CLI | Push / tag | .github/workflows/ci.yml, release.yml | Observed | cloud | works (code only) |

### Desktop shell

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC009 | Shell | Tauri window "Mercury · by Rain" 1380x880 (min 960x640) with the Rust server embedded in-process | Open app | T/src/main.rs:59-66 | Observed | mac | works (code only) |
| MC010 | Shell | Embedded server tries 127.0.0.1:47200 then a random port and injects the API base into the webview | Open app while port busy | T/src/main.rs:34-59 | Observed | mac | works (code only) |
| MC011 | Shell | Desktop data folder: MERCURY_VAULT or RAIN_LOCAL_BRAIN_VAULT, default ~/Mercury (differs from CLI default ~/RainLocalBrain) | First launch | T/src/main.rs:10; S/main.rs:22 | Observed | mac | partial |

### Security and storage

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC012 | Security | Requests with a non-loopback Host header get 403 (API and static files) | curl -H 'Host: evil.com' returned 403 | S/security.rs:18,46 | Observed | local | works |
| MC013 | Security | Foreign Origin gets 403; only tauri and loopback origins allowed | curl with evil Origin returned 403 | S/security.rs:33 | Observed | local | works |
| MC014 | Security | nosniff, frame DENY and no-referrer headers on responses | curl -I | S/security.rs:46 | Observed | local | works |
| MC015 | Security | Outbound URL guard blocks private, link-local, metadata, CGNAT addresses (Enterprise, custom MCP, agent LLM) | Connect to https://10.0.0.1 shows refusal | S/security.rs:120,156 | Observed | local | partial |
| MC016 | Security | Secrets sealed in macOS Keychain (service dev.rain.mercury) with AES file fallback .rain/.vault_secret.key (0600) | Save a token | S/keychain.rs:51-78 | Observed | mac | partial |
| MC017 | Security | Likely secrets (PAT, GitHub, vendor key patterns) are scrubbed from note bodies on save and import | Save note containing a token; it is redacted | C/defense.rs:102; C/lib.rs:685+ | Observed | local | works (code only) |
| MC018 | Security | Prompt-injection findings in imported text are detected and quarantined before the agent prompt | Ask over a hostile note; tool trace shows guard | C/defense.rs:24,43; S/agent.rs:727 | Observed | local | works (code only) |
| MC019 | Security | Local Privacy Firewall preview classifies secrets and health, finance, family text | Enterprise view preview; POST /api/firewall/preview | C/defense.rs:222; S/routes_gateway.rs:692 | Observed | local | works |
| MC020 | Storage | Markdown-on-disk vault with frontmatter: Notes, Memory, Meetings, Tasks, Orbs, Skills, Views, Attachments | Create items; files appear | C/lib.rs; C/fast_index.rs:20 | Observed | local | works |
| MC021 | Storage | A new note whose title matches an existing file overwrites that file (no de-duplication) | Save two notes titled "Dup test": one file, second body | C/lib.rs:685+ (path from title) | Observed | local | partial |
| MC022 | Storage | Switch data folder at runtime; a new folder is initialised and seeded with demo content | Settings > General, path, switch | S/lib.rs:163; U/views/SettingsView.tsx:220 | Observed | local | works |
| MC023 | Storage | First run of any vault seeds 6 notes, 4 tasks, 3 Orbs, 2 skills, 4 saved views and 1 meeting about an invented bank deal, shown as the user's own | Start with empty folder | C/seed.rs:11,48-465 | Observed | local | works |
| MC024 | Storage | Export the whole vault as a .zip | Settings > General export (17,994 bytes here) | C/archive.rs:105; S/lib.rs:91 | Observed | local | works |
| MC025 | Storage | Import a Noura/Mercury .zip with secret scrubbing (25 MB, 500 entries) | Settings import; small zip imported 40 files; over 2 MB gets HTTP 413 | C/archive.rs:15-30; S/lib.rs:92 | Observed | local | partial |

### Search

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC026 | Search | Hybrid search: SQLite FTS5 (porter) plus 256-dim hashed trigram/concept vectors fused with reciprocal rank (k=60); no ML model | GET /api/search?q=; 2-4 ms here | C/fast_index.rs:20-60; S/lib.rs:146 | Observed | local | works |
| MC027 | Search | Incremental index refresh by (mtime,size); Re-index button reloads from disk | Top bar Re-index (no toast of its own) | C/fast_index.rs; U/App.tsx:825 | Observed | local | works |
| MC028 | Search | Locked note bodies are left out of search, vectors and MCP read output | Search body text of a locked note; read_note shows placeholder | C/fast_index.rs; M/lib.rs:45-67 | Observed | local | works |

### Today

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC029 | Today | Greeting by time of day, date, device label, open-task summary | Open Today | U/views/TodayView.tsx:55,394-440 | Observed | local | works |
| MC030 | Today | Ask field: entity name or "show ..."/"focus ..." re-focuses Today; anything else goes to Mind; Reset to Today | Type and Enter | U/views/TodayView.tsx:~243-270 | Observed | local | works |
| MC031 | Today | Inline Note capture to folder Quick Notes | Note link, title/body, Enter | U/views/TodayView.tsx:300-330 | Observed | local | works |
| MC032 | Today | Inline Link capture saves URL (https added if missing) | Link button | U/views/TodayView.tsx:335-350; S/routes_gateway.rs:632 | Observed | local | works |
| MC033 | Today | File/Photo capture: creates a Store note and attaches the file | Pick file | U/views/TodayView.tsx:351-373,487 | Observed | local | partial |
| MC034 | Today | Drop a file on the orb to store it (desktop drop not tried) | Drag onto orb | U/views/TodayView.tsx:376-381,598 | Observed | local | partial |
| MC035 | Today | Meeting Notes shortcut opens Meetings | Button | U/views/TodayView.tsx:494 | Observed | local | works |
| MC036 | Today | Orb click opens the Living Brain | Click orb | U/views/TodayView.tsx:590-606 | Observed | local | works |
| MC037 | Today | Proactive Radar strip: two top alerts with action and dismiss, view all | Shown when alerts exist | U/views/TodayView.tsx:614-685 | Observed | local | works |
| MC038 | Today | Presets My day, Urgent tasks, Meetings first, Inbox & follow-ups reorder the page | Segment control | U/views/TodayView.tsx:691-694 | Observed | local | works |
| MC039 | Today | Shortcuts to Hindsight Ontology and GenUI Canvas | Buttons | U/views/TodayView.tsx:712-715 | Observed | local | works |
| MC040 | Today | "In focus" entity chips focus the whole page on one entity; link to Living Brain | Click chip | U/views/TodayView.tsx:725-745 | Observed | local | works |
| MC041 | Today | Task card: progress, tick/untick, quick add (due today), Board link | Card | U/views/TodayView.tsx:275-300,762-850 | Observed | local | works |
| MC042 | Today | Schedule & Meetings card with start-notes and Connect Google Calendar links | Card | U/views/TodayView.tsx:861-912 | Observed | local | works |
| MC043 | Today | Suggested actions card from rule-based insights | Card | U/views/TodayView.tsx:917-945; C/insights.rs:40 | Observed | local | works |
| MC044 | Today | Recent memories / "Inbox & Gmail signals" card | Card | U/views/TodayView.tsx:950+ | Observed | local | works |

### Living Brain

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC045 | Living Brain | Neural 3D view of real notes, meetings, tasks, ontology entities as neurons with typed synapses | Nav Living Brain | U/views/BrainStudioView.tsx:61,299; U/components/NeuralBrainCanvas.tsx:372+ | Observed | local | works |
| MC046 | Living Brain | Drag to orbit, wheel zoom 0.65-1.9, hover card, click to select | Mouse on canvas | U/components/NeuralBrainCanvas.tsx | Observed | local | works |
| MC047 | Living Brain | Selecting a neuron highlights its links and opens a peek drawer: summary, region, Ask Mind, connected synapses, close | Click neuron | U/views/BrainStudioView.tsx:368-460 | Observed | local | works |
| MC048 | Living Brain | Search field lights matching neurons with a count and time; Enter/Ask sends to Mind | Type "DORA": "22 lit" | U/views/BrainStudioView.tsx:310-340 | Observed | local | works |
| MC049 | Living Brain | Filters All, Notes, Meetings, Tasks, Observations, Models | Chips | U/views/BrainStudioView.tsx:255-285 | Observed | local | works |
| MC050 | Living Brain | Orbit mode: paged memory cards around a small orb | Orbit tab | U/views/BrainStudioView.tsx:237,500-570 | Observed | local | works |
| MC051 | Living Brain | Matrix mode: card grid with link counts | Matrix tab | U/views/BrainStudioView.tsx:251,575+ | Observed | local | works |
| MC052 | Living Brain | Button to the full Hindsight ontology graph | Header button | U/views/BrainStudioView.tsx:290 | Observed | local | works |
| MC053 | Living Brain | Reduced Motion (setting or OS) should show a still brain; instead both the orb and studio canvases are completely blank | Set Reduced Motion, open Today or Living Brain: 0 opaque pixels | U/components/NeuralBrainCanvas.tsx:221-229,561-564 | Observed | local | partial |

### Mind

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC054 | Mind | Ask your Mind: deterministic grounded answer from top hits with up to 5 numbered citations and tool trace | Nav Mind, ask | U/views/MindHomeView.tsx:155-180,515-560; S/agent.rs:199 | Observed | local | works |
| MC055 | Mind | Unrelated questions can still return unrelated citations (vector hits without a relevance floor) | Ask about something not stored | C/fast_index.rs; S/agent.rs:199 | Observed | local | partial |
| MC056 | Mind | "remember that / save note / note that" saves a memory note from chat | Type the phrase | S/agent.rs:199+ | Observed | local | works |
| MC057 | Mind | "remind me / add task / create task" creates a task with natural due date and priority | Type the phrase | S/agent.rs:119,199+ | Observed | local | works (code only) |
| MC058 | Mind | Persistent chat threads: list (7 shown), switch, new, delete | Threads bar | U/views/MindHomeView.tsx:136-150,265-320; S/agent.rs:76,105 | Observed | local | works |
| MC059 | Mind | Include Enterprise recall toggle (when connected) | Checkbox | U/views/MindHomeView.tsx:119,297; S/agent.rs | Observed | cloud | works (code only) |
| MC060 | Mind | Quick capture note / link / file inside Mind | Tabs | U/views/MindHomeView.tsx:195-265,375-475 | Observed | local | works |
| MC061 | Mind | Prompt suggestion chips | Click chip | U/views/MindHomeView.tsx:364+ | Observed | local | works |
| MC062 | Mind | Daily Brief rail and privacy/firewall panel with model-lock toggle | Right rail | U/views/MindHomeView.tsx:600-700 | Observed | local | works |

### Notes

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC063 | Notes | Three-pane studio: folders, list, editor; All/Pinned/Locked; folder and tag filters; text filter | Nav Notes | U/views/NotesStudio.tsx:268-365,558-745 | Observed | local | works |
| MC064 | Notes | Create folder | Folder+ then Enter | U/views/NotesStudio.tsx:414-428,582 | Observed | local | works |
| MC065 | Notes | Smart folders Checklists, Synced from Mac (any note with a source app), Enterprise Ready | Left pane | C/gateway.rs:299-340; U/views/NotesStudio.tsx:328-336 | Observed | local | works |
| MC066 | Notes | Save a custom smart folder (API and client only, no UI) | POST /api/smart-folders | C/gateway.rs:341; S/routes_gateway.rs:58 | Observed | local | partial |
| MC067 | Notes | Move note to folder (dropdown saves with note; separate move route has no UI caller) | Folder select | U/views/NotesStudio.tsx:~940; S/routes_gateway.rs:51 | Observed | local | works |
| MC068 | Notes | Pin / unpin | Pin icon | U/views/NotesStudio.tsx:429 | Observed | local | works |
| MC069 | Notes | New note, edit title/body/tags/department, save with button or Cmd/Ctrl+S | Editor | U/views/NotesStudio.tsx:797,1027 | Observed | local | works |
| MC070 | Notes | Delete with two-step confirm | Trash twice | U/views/NotesStudio.tsx; S/lib.rs:213 | Observed | local | works |
| MC071 | Notes | Toolbar: heading, checklist, table, bold, code, attach | Buttons | U/views/NotesStudio.tsx:850-890 | Observed | local | works |
| MC072 | Notes | Edit / Split / Preview modes with rendered Markdown | Tabs | U/views/NotesStudio.tsx:132,895-925,1020-1045 | Observed | local | works |
| MC073 | Notes | Ticking a checkbox in preview persists to disk | Click box | U/views/NotesStudio.tsx:474; S/routes_gateway.rs:54 | Observed | local | works |
| MC074 | Notes | Attachments by picker or drop, inline image preview; declared limit 10 MB, real limit about 1.5 MB | Attach 1.6 MB: HTTP 413 | U/views/NotesStudio.tsx:500-535,975; C/lib.rs:925-935 | Observed | local | partial |
| MC075 | Notes | Links tab: backlinks, outgoing, unlinked mentions, one-click link | Links tab | U/views/NotesStudio.tsx:540; C/lib.rs:1022,1067; S/lib.rs:221,233 | Observed | local | works |
| MC076 | Notes | Lock a note with passphrase (min 4): AES-256-GCM, PBKDF2 100k; wrong passphrase refused | Lock icon | C/crypto.rs:14-70; S/routes_gateway.rs:52 | Observed | local | works |
| MC077 | Notes | Temporary unlock (persist box unticked) shows an editable editor but Save and checkbox toggles are rejected, so edits cannot be kept | Unlock, type, Save: 400 | U/views/NotesStudio.tsx:453-465; C/lib.rs upsert_note_full | Observed | local | partial |
| MC078 | Notes | Permanent unlock (persist box) | Tick box while unlocking | U/views/NotesStudio.tsx:453 | Observed | local | works |
| MC079 | Notes | Lock covers body only: attachments, title and tags stay plaintext on disk (attachment download refused while locked) | cat Attachments file of locked note | S/routes_gateway.rs:~576; C/lib.rs | Observed | local | partial |
| MC080 | Notes | Push note to Enterprise through a firewall-preview modal | Push button; asks to sign in first | U/views/EnterprisePushModal.tsx:9,216-250 | Observed | cloud | works (code only) |

### Graph / ontology

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC081 | Graph | Constellation canvas of notes/entities with memory-type and link-type toggles, highlight search, cluster hulls, zoom/pan/reset | Nav Knowledge Graph | U/views/GraphExplorer.tsx:65-135,230-350; U/components/ConstellationCanvas.tsx:92 | Observed | local | works |
| MC082 | Graph | Colour modes: memory type, connectivity heat, recency heat | Select | U/views/GraphExplorer.tsx:329-334 | Observed | local | works |
| MC083 | Graph | Node inspector with cluster, proof count, links | Click node | U/views/GraphExplorer.tsx:365-405 | Observed | local | works |
| MC084 | Graph | Unlinked mention bridges with link buttons | Side panel | U/views/GraphExplorer.tsx:203-215,439 | Observed | local | works |
| MC085 | Graph | Entities & Ontology tab: canonical entities and editable label vocabulary | Tab | U/views/GraphExplorer.tsx:184-200,460-560; C/hindsight.rs:190-250 | Observed | local | works |
| MC086 | Graph | Reflect & Models tab and Run Reflect: rule-based observations and mental models saved locally | Run Reflect: 9 and 6 | U/views/GraphExplorer.tsx:154-170,265; C/hindsight.rs:835 | Observed | local | works |

### Meetings

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC087 | Meetings | Meeting record with title, department, attendees, transcript; list and detail | Nav Meetings, New | U/views/MeetingsView.tsx:200-370; S/routes_gateway.rs:90 | Observed | local | works |
| MC088 | Meetings | Rule-based extraction of summary, decisions, actions, risks | Extract button | C/meetings.rs:73,493 | Observed | local | works |
| MC089 | Meetings | Upload .txt/.md/.vtt/.srt transcript | Upload button | U/views/MeetingsView.tsx:130-143,293 | Observed | local | works (code only) |
| MC090 | Meetings | Live Dictate via the webview's Web Speech API with timer (not on-device guaranteed; not pressed here) | Button; toast if API absent | U/views/MeetingsView.tsx:85-128 | Observed | mac | partial |
| MC091 | Meetings | "Sample" button fills an invented bid-review transcript and names | Button | U/views/MeetingsView.tsx:40,145-150,232 | Observed | local | works |
| MC092 | Meetings | Stored duration is 30 min when nothing was recorded (invented value) | Create from pasted text | U/views/MeetingsView.tsx:164; C/meetings.rs:521 | Observed | local | partial |
| MC093 | Meetings | Send action items to Tasks | Button | U/views/MeetingsView.tsx:183; S/routes_gateway.rs:92 | Observed | local | works |
| MC094 | Meetings | Push meeting to department brain | Button (sign-in needed) | U/views/MeetingsView.tsx:513-520 | Observed | cloud | works (code only) |
| MC095 | Meetings | Delete meeting with two-step confirm | Trash | U/views/MeetingsView.tsx:193,403 | Observed | local | works |

### Tasks

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC096 | Tasks | Kanban board; add with title, priority, owner, due | Nav Tasks | U/views/TasksBoard.tsx:19-60 | Observed | local | works |
| MC097 | Tasks | Move between columns, delete | Card buttons | U/views/TasksBoard.tsx:61-75,199; C/lib.rs:1152 | Observed | local | works |
| MC098 | Tasks | Filters All, High & Urgent, From Orbs, Meetings | Segments | U/views/TasksBoard.tsx:28-34,91-101 | Observed | local | works |

### Orbs

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC099 | Orbs | Create an automation (name, instructions, tool allowlist, trigger string) | Nav Automations | U/views/OrbsConsole.tsx:41-75; O/lib.rs | Observed | local | works |
| MC100 | Orbs | Manual run with mission; deterministic tools only (no LLM); may create up to 2 tasks | Run | U/views/OrbsConsole.tsx:76-90; O/lib.rs | Observed | local | works |
| MC101 | Orbs | Quiet heartbeat run | Heartbeat | U/views/OrbsConsole.tsx:81 | Observed | local | works |
| MC102 | Orbs | Pause/resume; delete (no confirmation) | Buttons | U/views/OrbsConsole.tsx:250; S/lib.rs:84-86 | Observed | local | works |
| MC103 | Orbs | Inspect the Orb markdown and Memory.md | Inspect .md | U/views/OrbsConsole.tsx:193,265-270 | Observed | local | works |
| MC104 | Orbs | Run receipts list, 20 runs/hour cap | Receipts panel | U/views/OrbsConsole.tsx:275; O/lib.rs:24,325 | Observed | local | works |
| MC105 | Orbs | Cron and event triggers are validated and stored but nothing ever fires them | Set "schedule */15 * * * *" and wait | O/lib.rs; no scheduler in crates | Observed | local | stub |
| MC106 | Skills | Local Skills/*/SKILL.md listed to Orbs and MCP | list_skills | M/lib.rs:163; C/seed.rs:399 | Observed | local | works |

### GenUI

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC107 | GenUI | Compile a dashboard from a prompt (blocks, embedded force graph); five preset prompts incl. a DORA one | Nav GenUI Canvas | U/views/GenUiStudio.tsx:27-95; C/genui.rs:58; U/components/ForceGraphCanvas.tsx:19 | Observed | local | works |
| MC108 | GenUI | Pin View saves the prompt as a saved view | Pin View | U/views/GenUiStudio.tsx:90,502; S/lib.rs:89 | Observed | local | works |
| MC109 | GenUI | Optional LLM two-line summary; it ignores On-Device Only and calls a "custom"/anthropic provider | Set custom provider with lock on, POST /api/genui: request reached the endpoint | S/lib.rs:419-433; S/llm.rs:90-180 | Observed | local | partial |

### Alerts, onboarding, settings

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC110 | Alerts | Rule-based alerts (overdue, meeting prep, ontology drift, security, connector nudges, knowledge bridges), max 12 | Bell button | C/alerts.rs:241-520; S/routes_gateway.rs:67-71 | Observed | local | works |
| MC111 | Alerts | Drawer: filters All/Critical/Attention/Proactive, action button, snooze 4h, dismiss, restore, refresh, rules link, Esc | Drawer | U/components/ProactiveAlertsDrawer.tsx:30-230 | Observed | local | works |
| MC112 | Alerts | Action kinds: complete task, prep meeting in Mind, link mention, open connections/graph/note/tasks/onboarding | Action button | U/App.tsx:358-400 | Observed | local | works |
| MC113 | Alerts | Refresh every 60 s while visible; system notification for critical ones | Leave open | U/App.tsx:170-190,236-240 | Observed | mac | works (code only) |
| MC114 | Alerts | Eight rule toggles persisted | Settings > Proactive Alerts | U/views/SettingsView.tsx:435-520; C/alerts.rs:37-55 | Observed | local | works |
| MC115 | Alerts | Quiet hours toggle is stored but nothing reads it | Toggle | U/views/SettingsView.tsx:510; C/alerts.rs:37 | Observed | local | stub |
| MC116 | Onboarding | 3 steps: privacy posture, connect apps, alert rules; Skip; rerun from Settings | First run | U/views/OnboardingView.tsx:45-660; S/routes_gateway.rs:72-74 | Observed | local | works |
| MC117 | Settings | General: vault folder, export/import, Plug-and-Play Setup | Settings | U/views/SettingsView.tsx:347-415 | Observed | local | works |
| MC118 | Settings | Models: rust-local, Ollama, LM Studio, Anthropic, custom endpoint, model id, key | Apply | U/views/SettingsView.tsx:545-640; S/lib.rs:101 | Observed | local | partial |
| MC119 | Settings | The model choice and key are memory-only and lost on restart | Set custom, restart, status shows rust-local | S/lib.rs:101 and AppState (~55-65) | Observed | local | partial |
| MC120 | Settings | On-Device Only lock (default) blocks cloud providers for Ask Mind | Top chip; ask shows blocked trace | S/privacy.rs:20-67; S/agent.rs:604-625; U/App.tsx:795 | Observed | local | works |
| MC121 | Settings | Privacy & Keychain section (information plus safe append-only switch) | Settings | U/views/SettingsView.tsx:644-710 | Observed | local | works |
| MC122 | Settings | Theme Obsidian Dark (default) or Architectural Light, persisted; top-bar toggle | Appearance | U/views/SettingsView.tsx:715-760; U/App.tsx:105,250,834 | Observed | local | works |
| MC123 | Settings | Motion Balanced, High Density (more particles), Reduced (see blank-canvas bug) | Appearance | U/views/SettingsView.tsx:770-780 | Observed | local | partial |
| MC124 | Settings | OAuth broker URL and client id/secret per provider family | OAuth & Enterprise | U/views/SettingsView.tsx:787-880; S/oauth.rs:462-545 | Observed | cloud | works (code only) |
| MC125 | Chrome | Sidebar with three collapsible groups, badges, Quick capture button, data-folder chip, MCP status chip | Left rail | U/App.tsx:490-745 | Observed | local | works |
| MC126 | Chrome | Collapsed rail omits Meetings, Tasks, Automations and GenUI | Cmd/Ctrl+\ | U/App.tsx:640-646 | Observed | local | partial |
| MC127 | Chrome | Top bar: palette trigger (its magnifier renders as a dot), alerts bell with count, lock chip, health score (opens graph), Re-index, theme | Top bar | U/App.tsx:770-840; C/index.rs:583 | Observed | local | partial |
| MC128 | Chrome | Toasts for results (4 s) | Any action | U/App.tsx | Observed | local | works |
| MC129 | Palette | Command palette: hybrid search with timing, ask inline, save note inline, navigation, toggle lock and theme; arrows/Enter/Esc; no entries for Meetings, Tasks, Automations, GenUI | Cmd/Ctrl+K | U/components/CommandPalette.tsx:44-320 | Observed | local | partial |
| MC130 | Keys | Cmd/Ctrl+K palette | Key | U/App.tsx:266-270 | Observed | local | works |
| MC131 | Keys | Cmd/Ctrl+Shift+Space palette (inside the window only, not a global hotkey) | Key | U/App.tsx:271-273 | Observed | local | partial |
| MC132 | Keys | Cmd/Ctrl+N "Quick capture" only opens Notes; no capture box | Key or sidebar button | U/App.tsx:274-275,627 | Observed | local | partial |
| MC133 | Keys | Cmd/Ctrl+, settings; Cmd/Ctrl+\ collapse rail | Keys | U/App.tsx:276-281 | Observed | local | works |

### Mac connectors

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC134 | Connectors | Cards with enable/pause, path override, sync, disconnect (optionally removing synced copies); state in .rain/connectors.json | Settings > Connections > On This Mac | U/views/ConnectionsView.tsx:235-285,630+; C/apple_connectors.rs:256-420 | Observed | local | works |
| MC135 | Connectors | Apple Notes from a read-only database snapshot with note body decoding (needs Full Disk Access) | Sync | C/apple_connectors.rs:119,428,589 | Observed | mac | works (code only) |
| MC136 | Connectors | iMessage with chat filter (Full Disk Access) | Sync | C/apple_connectors.rs:122,432 | Observed | mac | works (code only) |
| MC137 | Connectors | Apple Reminders through osascript, or a JSON file | Sync | C/apple_connectors.rs:436,830 | Observed | mac | works (code only) |
| MC138 | Connectors | Things 3 database | Sync | C/apple_connectors.rs:124,437 | Observed | mac | works (code only) |
| MC139 | Connectors | Obsidian vault folder | Sync with fixture: 1 item | C/apple_connectors.rs:144,441 | Observed | local | works |
| MC140 | Connectors | WhatsApp for Mac database | Sync | C/apple_connectors.rs:158,445 | Observed | mac | works (code only) |
| MC141 | Connectors | Apple Podcasts library | Sync | C/apple_connectors.rs:161,449 | Observed | mac | works (code only) |
| MC142 | Connectors | Local folders: md, txt, csv, tsv, json, rtf, html, pdf; 5 MB per file | Sync with fixture: 1 item | C/apple_connectors.rs:33,164,453,1242 | Observed | local | works |
| MC143 | Connectors | Sync writes by title, so it can replace a user's own note of the same name, and disconnect-with-removal then deletes it | Fixture "Sovereign RFP Playbook.md" replaced a note, then removed it | C/lib.rs upsert_note_full; C/apple_connectors.rs:395-470 | Observed | local | partial |
| MC144 | Connectors | Every sync rereads everything (no watermarks) and only when pressed; stale copies removed | Sync | C/apple_connectors.rs:395+ | Observed | local | partial |
| MC145 | Connectors | A failed first sync leaves the card offering Disconnect as if connected | Sync Apple Notes on Linux | U/views/ConnectionsView.tsx:630+ | Observed | local | partial |

### Cloud accounts

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC146 | OAuth | 8 providers with PKCE loopback browser sign-in (10 min pending), own client id or broker | Online Accounts; without client id opens bind form | S/oauth.rs:357-760; S/routes_gateway.rs:76-82 | Observed | cloud | works (code only) |
| MC147 | OAuth | Gmail (12), Google Calendar, Drive (8 files) sync into notes | Sync | S/cloud_sync.rs:77+ | Observed | cloud | works (code only) |
| MC148 | OAuth | Microsoft 365 mail and events (10 each) | Sync | S/cloud_sync.rs:77+ | Observed | cloud | works (code only) |
| MC149 | OAuth | GitHub issues, Linear, Slack, Notion sync | Sync | S/cloud_sync.rs:77+ | Observed | cloud | works (code only) |
| MC150 | OAuth | Token refresh, immediate sync after connect, disconnect with purge | Callback / Disconnect | S/oauth.rs:990,1103; S/cloud_sync.rs:206; S/routes_gateway.rs:847 | Observed | cloud | works (code only) |
| MC151 | OAuth | Sync interval (default 30 min) and pause are stored but no scheduler runs; no interval control in UI | PATCH /api/oauth/{p} | S/oauth.rs:1084-1100 | Observed | cloud | stub |

### Enterprise

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC152 | Enterprise | Sign in via browser pairing, or bridge URL plus token; status; sign out | Enterprise view | U/views/EnterpriseGatewayView.tsx:123-165,333; S/enterprise.rs:118-285 | Observed | cloud | works (code only) |
| MC153 | Enterprise | Firewall preview box preloaded with an invented sample note | Open view | U/views/EnterpriseGatewayView.tsx:36,78-120,388 | Observed | local | works |
| MC154 | Enterprise | Push a note to an authorised department brain; receipts listed | Push | S/enterprise.rs:289; U/views/EnterpriseGatewayView.tsx:624-640 | Observed | cloud | works (code only) |
| MC155 | Enterprise | Department routing rules (folder, tag, source, department, keyword): add, delete, suggestions | Connected view | C/gateway.rs:87-200; U/views/EnterpriseGatewayView.tsx:168-195,515 | Observed | cloud | works (code only) |
| MC156 | Enterprise | Batch push with dry run, cap 20 | Connected view | S/enterprise.rs:592; U/views/EnterpriseGatewayView.tsx:213,550-560 | Observed | cloud | works (code only) |
| MC157 | Enterprise | Pull department skills into Skills/ (cap 60) | Connected view | S/enterprise.rs:469; U/views/EnterpriseGatewayView.tsx:198,268 | Observed | cloud | works (code only) |
| MC158 | Enterprise | Show department ontologies | Connected view | S/enterprise.rs:540; U/views/EnterpriseGatewayView.tsx:100-112,305 | Observed | cloud | works (code only) |
| MC159 | Enterprise | Federated recall of department memory in Mind | Ask with Enterprise on | S/enterprise.rs:410; S/routes_gateway.rs:111 | Observed | cloud | works (code only) |

### MCP

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC160 | MCP | Streamable HTTP endpoint POST /mcp with initialize, ping, tools/list, tools/call | curl | S/lib.rs:103,515; M/lib.rs | Observed | local | works |
| MC161 | MCP | Resources: list and read notes as localbrain://note/{id} | resources/read | M/lib.rs | Observed | local | works |
| MC162 | MCP | brain_overview | tools/call | M/lib.rs:40 | Observed | local | works (code only) |
| MC163 | MCP | search_notes (limit 1-30, default 12) | tools/call | M/lib.rs:45 | Observed | local | works (code only) |
| MC164 | MCP | read_note by id or title, with mentions | tools/call | M/lib.rs:57 | Observed | local | works |
| MC165 | MCP | write_note | tools/call | M/lib.rs:68,369 | Observed | local | works |
| MC166 | MCP | find_unlinked_mentions | tools/call | M/lib.rs:84 | Observed | local | works (code only) |
| MC167 | MCP | link_mention | tools/call (bad target refused) | M/lib.rs:94 | Observed | local | works |
| MC168 | MCP | list_tasks and create_task | tools/call | M/lib.rs:106-131 | Observed | local | works (code only) |
| MC169 | MCP | update_task_status | tools/call (unknown id refused) | M/lib.rs:132 | Observed | local | works |
| MC170 | MCP | list_orbs and run_orb | tools/call | M/lib.rs:144-162 | Observed | local | works (code only) |
| MC171 | MCP | list_skills | tools/call | M/lib.rs:163 | Observed | local | works (code only) |
| MC172 | MCP | graph_explore and genui_visualize | tools/call | M/lib.rs:168-184 | Observed | local | works (code only) |
| MC173 | MCP | ask_mind (1-15), list_meetings, list_connectors, proactive_insights | tools/call | M/lib.rs:185-215 | Observed | local | works (code only) |
| MC174 | MCP | Safe append-only guard refuses write_note with an existing id | Refused with message | S/lib.rs:~376-400,515 | Observed | local | works |
| MC175 | MCP | Guard is bypassed by write_note with an existing TITLE and no id: the note is replaced, including a locked one (ciphertext destroyed) | Call write_note title "REA checklist": locked file now holds the new text | S/lib.rs guard; C/lib.rs upsert_note_full | Observed | local | partial |
| MC176 | MCP | Test 18 Live MCP Tools button | "18 tools ready" | U/views/ConnectionsView.tsx:738 | Observed | local | works |
| MC177 | MCP | One-click install into Claude Desktop, Claude Code, Cursor, Windsurf plus universal HTTP snippet and copy; .rain-backup kept | MCP Clients tab; wrote Cursor config in temp HOME | M/connect.rs:60-200; U/views/ConnectionsView.tsx:345,833-870 | Observed | local | works |
| MC178 | MCP | Attach a remote MCP server (URL, optional sealed token), probe tools, list, delete | Attached own endpoint: 18 tools | S/custom_mcp.rs:98-200; U/views/ConnectionsView.tsx:288-315,763-810 | Observed | local | works |
| MC179 | MCP | Invoke a tool on an attached server (API only; no UI, not used by Mind) | POST /api/custom-mcp/{id}/invoke | S/custom_mcp.rs:205; S/routes_gateway.rs:103 | Observed | local | partial |

### Field Guide 0.2.0 features

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs | Status |
|---|---|---|---|---|---|---|---|
| MC180 | FG Install | Signed-locally DMG for Apple silicon macOS 13+ | Install guide | FG; T/tauri.conf.json (0.1.0; no DMG in repo) | Documented | mac | partial |
| MC181 | FG Onboarding | "Get started", optional first name, "Stay local", "Open Today" | First run | FG; only 3-step posture/apps/alerts flow exists, no name field | Documented | local | partial |
| MC182 | FG Today | Click orb, type, "Save to Notes" | Orb | FG; orb opens Living Brain instead | Documented | local | missing |
| MC183 | FG Search | Cmd+K search | Key | FG; U/App.tsx:266 | Documented | local | works |
| MC184 | FG Nav | Sidebar: Today, Mercury Brain, Mind & Ask, Connections; Library, Work, Studio groups; Settings at foot | Sidebar | FG; U/App.tsx:490-535 has different grouping | Documented | local | partial |
| MC185 | FG Today | Presets My day / Urgent tasks / Meetings first | Today | FG; U/views/TodayView.tsx:691 | Documented | local | works |
| MC186 | FG Today | Suggested action: open source, plus opens a draft to review (title, due, priority), Save task | Today | FG; suggestions have no draft review | Documented | local | missing |
| MC187 | FG Today | Daily recap | Today | FG; not found | Documented | local | missing |
| MC188 | FG Today | Select a person or project, "View together" | Today | FG; entity focus chips only | Documented | local | partial |
| MC189 | FG Today | Personalize Today: stop learning, clear activity history | Today | FG; not found | Documented | local | missing |
| MC190 | FG Library | Library section: Knowledge (backlinks), Notes Studio, Store, Insights views | Sidebar | FG; Notes backlinks and a "Store" folder exist; no Knowledge/Store/Insights views | Documented | local | partial |
| MC191 | FG Setup | Repeat setup from Connections > Background sync > Setup guide | Connections | FG; rerun is in Settings > General | Documented | local | partial |
| MC192 | FG Capture | Cmd+N Quick capture window with destination workspace | Key | FG; U/App.tsx:274 only opens Notes | Documented | local | missing |
| MC193 | FG Capture | Save a note or link together with why it matters | Capture | FG; link/note capture without a "why" field | Documented | local | partial |
| MC194 | FG Capture | [[wikilinks]] | Editor | FG; C/index.rs, C/lib.rs:1067 | Documented | local | works |
| MC195 | FG Capture | Drop a file up to 10 MB on the orb | Orb | FG; real cap about 1.5 MB | Documented | local | partial |
| MC196 | FG Capture | Camera / Take photo | Capture | FG; no camera code | Documented | mac | missing |
| MC197 | FG Capture | Extract text from images (OCR) | Note | FG; no OCR code | Documented | mac | missing |
| MC198 | FG Voice | Audio recording with consent, playback, "Transcribe on Mac" | Voice | FG; no MediaRecorder/getUserMedia | Documented | mac | missing |
| MC199 | FG Voice | Voice writing profile from up to 12 confirmed samples, enable, "Adapt draft", copy | Voice | FG; not found | Documented | local | missing |
| MC200 | FG Brain | Search; All items / All links filters | Mercury Brain | FG; type filters and search exist, no link filter | Documented | local | partial |
| MC201 | FG Brain | 3D Cortex view; orbit by drag or arrow keys, Shift pan, F recentre | Mercury Brain | FG; drag orbit and zoom only, no keys or pan | Documented | local | partial |
| MC202 | FG Brain | Side panel explains where a link came from (Markdown, mention, similarity, timing); Open in Notes Studio | Select | FG; drawer shows link type only | Documented | local | partial |
| MC203 | FG Brain | Review link / Confirm link | Select link | FG; only unlinked-mention link buttons | Documented | local | partial |
| MC204 | FG Brain | Network flat view and List view | Tabs | FG; constellation and Matrix cover part | Documented | local | partial |
| MC205 | FG Mind | Numbered sources | Answer | FG; U/views/MindHomeView.tsx:543 | Documented | local | works |
| MC206 | FG Recall | Store > Recall filter by source, category, tag, date | Store | FG; not found | Documented | local | missing |
| MC207 | FG Recall | Adjustable weights for keywords, meaning, relationships, timing | Recall | FG; fixed RRF only C/fast_index.rs:22 | Documented | local | missing |
| MC208 | FG Briefs | Live briefs: saved question plus filters, no stored answer | Reflect | FG; saved GenUI views are the nearest thing | Documented | local | missing |
| MC209 | FG Mind | Auto mode: Apple Intelligence or local passages | Mind | FG; no FoundationModels code | Documented | mac | missing |
| MC210 | FG Mind | Draft task / draft note with Confirm or Dismiss | Answer | FG; agent writes immediately on command phrases | Documented | local | missing |
| MC211 | FG Speech | Hold to talk with destination (quick note, focused field, to-do draft) | Hold key | FG; not found | Documented | mac | missing |
| MC212 | FG Speech | Speech engines: Apple Speech or Cohere Transcribe 2 Nano/2B, 30 s per hold, import verified model files | Settings | FG; not found | Documented | mac | missing |
| MC213 | FG Speech | Editable resulting note, Undo save, Escape cancels, Retry save of recovered text | Hold to talk | FG; not found | Documented | mac | missing |
| MC214 | FG Speech | Global shortcuts Control+Shift+Space / D / T, configurable | Anywhere | FG; no global shortcut plugin | Documented | mac | missing |
| MC215 | FG Assistant | Mac assistant, off by default, wake name and shortcut, toolbar waveform | Toolbar | FG; not found | Documented | mac | missing |
| MC216 | FG Assistant | Typed or spoken commands (EN/FR/IT/PT/ES): Listen once, Finish speaking, edit transcript, Preview, Confirm/Discard | Assistant | FG; not found | Documented | mac | missing |
| MC217 | FG Assistant | Move the focused window and Undo move | Command | FG; not found | Documented | mac | missing |
| MC218 | FG Assistant | Note/task drafts that expire after 30 s or focus loss; action history | Assistant | FG; not found | Documented | mac | missing |
| MC219 | FG Assistant | Optional external interpreters after approval versus local only | Settings | FG; not found | Documented | mac | missing |
| MC220 | FG Listen | Listen view with Meeting and Playback modes (read notes and briefings aloud) | Listen | FG; no Listen view or speech synthesis | Documented | mac | missing |
| MC221 | FG Listen | Consent checkbox before Start dictation; on-device, no audio stored; leaving stops; opens macOS Dictation settings | Listen | FG; Meetings Live Dictate has no consent box or settings opener | Documented | mac | partial |
| MC222 | FG Listen | Import Zoom/Meet/Teams VTT/SRT/TXT/MD or paste, 512 KB and 120,000 characters max | Meetings | FG; upload exists, no stated caps or format parsing of cues found | Documented | local | partial |
| MC223 | FG Listen | Stop dictation, Review meeting, verify summary/decisions/owners/dates, optional task | Meetings | FG; extraction saves at once, no review step | Documented | local | partial |
| MC224 | FG Sync | Apple Mail via Automation approval | Background sync | FG; not found | Documented | mac | missing |
| MC225 | FG Sync | Apple Calendar via Automation approval | Background sync | FG; not found (only cloud calendars) | Documented | mac | missing |
| MC226 | FG Sync | Safari | Background sync | FG; not found | Documented | mac | missing |
| MC227 | FG Sync | Apple Notes, Reminders, Things | Background sync | FG; manual connectors via database/osascript | Documented | mac | partial |
| MC228 | FG Sync | Messages limited to 30 recent texts from the past week | Background sync | FG; manual iMessage connector with other limits | Documented | mac | partial |
| MC229 | FG Sync | Watched folders for Markdown, text, voice and transcripts; one recording per check up to 16 MB | Background sync | FG; manual local folder sync, no audio, no watcher | Documented | mac | partial |
| MC230 | FG Sync | WhatsApp text export, social archives, podcast OPML imports | Background sync | FG; database readers only, no export/OPML import | Documented | local | missing |
| MC231 | FG Sync | Apple Health export.xml daily counts | Background sync | FG; not found | Documented | local | missing |
| MC232 | FG Sync | Check-every interval, consent, Enable sync, Sync now, Pause | Background sync | FG; manual sync and pause; no interval or scheduler | Documented | local | partial |
| MC233 | FG Accounts | Google sign-in in browser or open macOS Internet Accounts | Connections | FG; OAuth exists, no Internet Accounts opener | Documented | cloud | partial |
| MC234 | FG Accounts | Microsoft account | Connections | FG; S/oauth.rs microsoft_365 | Documented | cloud | works (code only) |
| MC235 | FG Accounts | Teams chats and meeting transcripts by online meeting ID | Connections | FG; not found | Documented | cloud | missing |
| MC236 | FG Accounts | Token sources such as GitHub with a credential field | Connections | FG; GitHub is OAuth only | Documented | cloud | partial |
| MC237 | FG Accounts | Public feed (RSS) over HTTPS | Connections | FG; not found | Documented | local | missing |
| MC238 | FG Data | Disconnect removes unchanged copies but keeps edited ones | Disconnect | FG; all-or-nothing purge | Documented | local | partial |
| MC239 | FG Data | Store "Exclude from Recall" | Store | FG; not found | Documented | local | missing |
| MC240 | FG Agents | Local tool access grant for up to 8 reviewed notes, key expiring in 15 min, revoke | Agents | FG; not found | Documented | local | missing |
| MC241 | FG Agents | Any MCP client over local Streamable HTTP with presets and a Terminal connection check with hidden prompt | Connections | FG; endpoint and presets exist, no check script or key | Documented | local | partial |
| MC242 | FG Agents | Run a local stdio tool from Mercury with approval per launch, schema review, Stop | Agents | FG; not found | Documented | local | missing |
| MC243 | FG Enterprise | Portal "Connect Mercury" issues a read+contribute token; verify server | Enterprise | FG; browser pairing and token connect | Documented | cloud | works (code only) |
| MC244 | FG Enterprise | Choose note or meeting plus department, inspect text locally, preview in cloud | Enterprise | FG; local firewall preview and dry run only | Documented | cloud | partial |
| MC245 | FG Enterprise | Local routing rules that only suggest | Enterprise | FG; C/gateway.rs:198 | Documented | cloud | works (code only) |
| MC246 | FG Enterprise | Read department copies; Discard preview / Submit for review; reviewer publishes; submission history with review ID | Enterprise | FG; push receipts only, no review workflow | Documented | cloud | partial |
| MC247 | FG Background | Closing the window leaves a menu-bar app running approved sync; Quit stops | Menu bar | FG; no tray or menu bar code in T/src/main.rs | Documented | mac | missing |
## Defects found (reproduce on a throwaway vault)

1. **Data loss: a new note with an existing title replaces that note.** POST /api/notes twice with title "Dup test": one file remains, holding the second body. The same path serves UI captures, chat memories and connector sync (read from code for the first two).
2. **Data loss: the append-only MCP guard is bypassed by title.** With safeAppendOnly on, `tools/call write_note {"title":"Rust Local-First Architecture","body":"OVERWRITTEN"}` replaced the note. The same call on a locked note destroyed its ciphertext.
3. **Data loss: connector sync then disconnect.** Put "Sovereign RFP Playbook.md" in a folder, sync it with the Obsidian connector (seed note is replaced), disconnect with "remove synced copies": the note is gone.
4. **On-Device Only is not enforced for GenUI.** Set provider custom, endpoint a local listener, lock on. POST /api/genui sent the prompt plus vault counts to it; /api/agent/ask blocked it. The anthropic branch has the same path (S/llm.rs:131-154; not called here).
5. **Reduced Motion blanks the brain.** Settings > Appearance > Reduced Motion (or OS reduce-motion), open Today or Living Brain: canvases fully transparent. Cause: one static frame is drawn, then the ResizeObserver's first callback resets canvas size and nothing redraws.
6. **Temporary unlock cannot save.** Notes > lock > Unlock without ticking persist > edit > Save: "Note is locked..." (400). Checklist ticks fail too.
7. **Attachments over about 1.5 MB fail (HTTP 413)** although the limit says 10 MB (framework's 2 MB body default, base64 overhead). Zip import over 2 MB fails too, although the limit says 25 MB. File capture creates the note before the upload, so a failed file leaves an empty note (inferred from U/views/TodayView.tsx:351-373).
8. **Locked notes leave attachments, title and tags in plaintext.** `cat` the file under Attachments/<note id>/.
9. **AI provider and key are forgotten on restart.** Apply a provider, restart the server: /api/connect/status reports rust-local.
10. **Quiet hours, OAuth sync interval, Orb cron/event triggers do nothing** (no reader / no scheduler).
11. **Meeting duration 30 min is made up** when nothing was recorded.
12. Minor: failed connector sync shows "Disconnect"; Re-index shows no toast of its own; Cmd+N "Quick capture" only opens Notes; collapsed rail drops four views; top search icon renders as a dot; in light theme the inactive Orbit/Matrix tabs on Living Brain are barely readable; Ask returns unrelated citations for things not stored.

No console errors were seen in a plain tour of every view. No button was found that does nothing at all.

## Invented or preset data shown to the user
- Seeded content on every new or newly switched vault (C/seed.rs:48-465): notes, tasks (one already "done"), Orbs, skills, saved views, a meeting with named attendees, all about an invented bank deal. Alerts, Daily Brief, graph and health score are computed from it.
- Meetings "Sample" transcript (U/views/MeetingsView.tsx:40,145); Enterprise firewall preview sample (U/views/EnterpriseGatewayView.tsx:36,120); hard-coded DORA preset in GenUI (U/views/GenUiStudio.tsx:31); "Frankfurt Bank" fallback in the Today placeholder (U/views/TodayView.tsx:389); meeting duration default.

## Predecessor local-brain
No HTTP route, client call, view or CI/release job found there that Mercury lacks (release and CI workflows match apart from naming). Differences are presentation only: an inline top-bar search dropdown that Esc closes (now the Cmd+K palette), an "Intelligence" nav group label, and a "Privacy-Firewalled Gateway" card in Mind (Mercury has a "Privacy Firewall" panel). Mercury added: brain canvases, Living Brain, Today, Onboarding, Settings, palette, alerts, Hindsight, OAuth and cloud sync.

## soul
No occurrence of "mercury" in tracked files. It holds the enterprise web product; its voice client (application/app/v8/voice-client.ts) is a cloud realtime voice interview for that web app, not any Field Guide speech feature.

## Brain animation (keep in the redesign): U/components/NeuralBrainCanvas.tsx (canvas 2D)
- **Two variants.** `orb` (Today, onboarding, Living Brain Orbit mode) and `studio` (Living Brain).
- **Shape.** Two-hemisphere ellipsoid (semi-axes 0.86 / 0.78 / 1.12, fissure offset 0.24), `sculptBrainPoint` at line 47.
- **Shell.** Square dots on a golden-ratio spread: orb 2400 (High 3600), studio 2800 (High 4400); wave 4.8%; additive blend; alpha factor orb 0.92, studio 0.52. Colours #9EE6D5 #E9EEEA #C7DF4E #FF9A62 #7BB5C2.
- **Ribbons.** 14 orb / 18 studio, 27 points each, pulsing lime / blue / paper strokes, breathing 2.5%.
- **Halo.** Radial rgba(123,181,194,.24) → rgba(199,223,78,.09) at 0.45 → rgba(8,14,18,0).
- **Orbits.** Three tilted ellipses (-0.46, 0.72, 1.38 rad), rx 1.16-1.24 R, strokes rgba(255,154,98,.2) and rgba(199,223,78,.18), each with a comet and 12-dot tail.
- **Studio neurons.** Real items placed by hash (tasks, meetings, calendar, email right; rest left); radius min(11, 4.8+sqrt(degree+1)*1.35) x perspective; halo if degree >= 3 or selected. Kind colours (line 22): note #E9EEEA, meeting #7BB5C2, task #FF9A62, orb #C7DF4E, skill #9FD8CB, email #FFD485, calendar #86D2E0, observation #B9E36B, mental_model #D6F26D.
- **Synapses.** Curved, coloured by link kind (causal/wikilink lime, entity, temporal orange, other); width 0.95, lit 1.8; unrelated dim to 0.12.
- **Electrons.** clamp(2 x links, 10, 36), radius 2.3, #C7DF4E #FF9A62 #7BB5C2.
- **Labels.** Non-overlapping, max 8 (10 during search), cut at 22 characters.
- **Motion and reaction.** Auto-rotate 0.0042 rad/frame (orb), 0.0024 (studio), so speed depends on frame rate. Pointer parallax; drag orbit; wheel zoom 0.65-1.9; "energy" eases by 0.06 toward 1 when typing, dragging a file, capturing or highlighting (swells, faster electrons). Hover gives a card and pointer; click selects and lights neighbours; search lights matches. Skips frames under 16 ms; pixel ratio capped at 2; pauses when hidden.
- **Measured** (headless Chromium, Linux software rendering, 3 s samples; not Mac numbers):

| Case | Canvas px | fps | interval p50/p95 ms | draw p50/p95 ms |
|---|---|---|---|---|
| orb idle | 208x208 | 60 | 16.7 / 16.9 | 1.4 / 1.9 |
| studio idle | 1092x684 | 60 | 16.7 / 18.9 | 1.8 / 2.3 |
| studio with search lit | 1092x684 | 60 | 16.7 / 18.5 | 1.3 / 2.1 |
| studio High Density | 1092x684 | 51.7 | 20.0 / 25.8 | 2.2 / 4.0 |
| Reduced | n/a | no redraws | blank (defect 5) | |

- **Other canvases.** ConstellationCanvas (graph): stage #0e171c, 32 px dot grid, world #E9EEEA / experience #7BB5C2 / observation #C7DF4E / mental model #FF9A62, heat ramp #5D96B2→#C7DF4E→#FF9A62, 2.2 px drift, about 40 fps (24 ms throttle), height 560, zoom 0.65-2. ForceGraphCanvas (GenUI): static, bg #111c22, unlinked edges dashed orange.

Screenshots (in <scratch>/rea/shots/mercury/): 70-orb-t1..t3 and 71-brain-t1..t3 (three moments), 72 hover, 73 selected, 74 dragged, 75 zoomed, 76 search, 77-79 reduced motion, 00-03 onboarding, 05-65 views and states.

## Palette (U/styles/rain.css)
```
:root (light + shared), lines 7-73
--averse #131e24; --averse-deep #0d151a; --averse-elevated #1c2b33; --ardoise #526369; --bruine #e9eeea;
--pousse #c7df4e; --pousse-ink #131e24; --pousse-muted #5a7010; --pousse-soft rgba(199,223,78,0.22); --pousse-border rgba(132,158,22,0.34);
--eclaircie #ff9a62; --eclaircie-ink #7d3411; --eclaircie-soft rgba(255,154,98,0.16); --eclaircie-border rgba(220,108,49,0.34);
--danger #c63e2e; --danger-soft rgba(198,62,46,0.11); --danger-border rgba(198,62,46,0.32);
--bg #f5f6f4; --surface #ffffff; --surface-2 #eef1ee; --surface-3 #e4e9e5;
--ink #142026; --ink-secondary #495960; --ink-muted #67777d; --border rgba(20,32,38,0.09); --border-strong rgba(20,32,38,0.16);
--bevel inset 0 1px 0 rgba(255,255,255,0.72);
--surface-ring 0 0 0 1px rgba(20,32,38,.06), 0 1px 2px -1px rgba(15,25,30,.06), 0 2px 6px 0 rgba(15,25,30,.04)   (38-41; hover 42-45)
--shadow-sm 0 1px 2px rgba(15,25,30,.04); --shadow-md 0 12px 32px rgba(15,25,30,.1); --shadow-lg 0 24px 64px rgba(15,25,30,.18);
--primary-bg #142026; --primary-bg-hover #21323b; --primary-ink #f7faf8;
--rail-bg #121d23; --rail-surface rgba(233,238,234,.06); --rail-border rgba(233,238,234,.09); --rail-ink #eef2ef;
--rail-muted rgba(233,238,234,.68); --rail-subtle rgba(233,238,234,.46);
--radius-panel 14px; card 12px; control 8px; chip 6px   (61-64)
--ease, --ease-out cubic-bezier(0.23,1,0.32,1); --ease-in-out cubic-bezier(0.77,0,0.175,1); --ease-drawer cubic-bezier(0.32,0.72,0,1)   (65-68)
--font-display "Bricolage Grotesque" (70); --font-sans "Inter"; --font-mono "JetBrains Mono"   (Google Fonts, apps/desktop/index.html:12-15)

[data-theme="dark"] (default theme), lines 75-113
--pousse-muted #c7df4e; --pousse-soft rgba(199,223,78,.13); --pousse-border rgba(199,223,78,.28);
--eclaircie-ink #ffb083; --eclaircie-soft rgba(255,154,98,.14); --eclaircie-border rgba(255,154,98,.3);
--danger #eb6d5b; --danger-soft rgba(235,109,91,.13); --danger-border rgba(235,109,91,.32);
--bg #0f171b; --surface #152026; --surface-2 #1b2830; --surface-3 #22323c;
--ink #edf1ee; --ink-secondary #b1c0c5; --ink-muted #84969d; --border rgba(233,238,234,.08); --border-strong rgba(233,238,234,.16);
--bevel inset 0 1px 0 rgba(255,255,255,.065);
--shadow-sm 0 1px 3px rgba(0,0,0,.22); --shadow-md 0 14px 36px rgba(0,0,0,.36); --shadow-lg 0 28px 72px rgba(0,0,0,.56);
--primary-bg #e9eeea; --primary-bg-hover #ffffff; --primary-ink #10191e; --rail-bg #0b1216;
```
Selection rgba(132,158,22,.22) (149-152). theme-color meta #0f171b / #f5f6f4. Keyframes: mercuryBellGlow (2719), alertsSlideIn (2748); reduced-motion block at 3135.

## Limits
- Note lock: passphrase >= 4; PBKDF2-HMAC-SHA256 100,000; 16-byte salt; 12-byte nonce.
- Attachment declared 10 MB (effective ~1.5 MB). Zip 25 MB / 500 entries / 512 KB each / 40 MB total (effective ~2 MB).
- Search: 256-dim vectors, RRF k=60, mmap 256 MB. MCP search_notes 1-30 (12), ask_mind 1-15.
- Agent: top 8 hits, 5 citations, wikilink expansion up to 7.
- LLM: probe 650 ms; summary 10 s; agent reply 14 s; 220 tokens.
- Timeouts: custom MCP 8 s; Enterprise 12 s; cloud sync 20 s; OAuth pending 600 s.
- Enterprise: batch 20; skills 60. Cloud sync: Gmail 12, Drive 8 (16,000 chars), Microsoft 10+10, Slack 8 channels / 4 history.
- Connectors: 5 MB per local file. Orbs: name 2-80; cron >= 5 min; 20 runs/hour; memory 20,000 chars; 2 tasks per run.
- Alerts: 12 max; UI poll 60 s; snooze 4 h from the drawer. Toast 4 s. Window 1380x880, min 960x640. Server port 47200.

## Not established
- Nothing was run on macOS: Tauri window, Keychain, system notifications, live dictation in WKWebView, seven of the eight connectors beyond Linux error handling.
- No cloud account, Enterprise bridge or vendor model was contacted: OAuth, sync, push, recall, skills and ontologies are code reading only.
- No source for Field Guide 0.2.0 features marked missing: searched tracked files of mercury (all local branches point at this line of history), local-brain and soul. Code may exist somewhere not available here.
- Field Guide rows come from the PDF's text; its screenshots were not inspected.
