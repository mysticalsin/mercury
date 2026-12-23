# Parity ledger

Every row needs evidence before it counts as done. `open` means not yet proven on the Rust build.

| ID | Where | What must work | Status | Evidence |
| --- | --- | --- | --- | --- |
| Frame | #agents | Window, top bar, workspace mark and name, chevron, search and keycap, status bar | code only |  |
| Nav | #agents | Bot, grid, brain, geometric library and storefront icons, selected background, adjacent tooltip, bug, settings, profile | code only |  |
| Search | #search | ⌘K opens Ask first, matches agents, rooms, chats, pages, schedules, settings and actions, Enter selects | partly | Ask Mercury is the last row (Command Return), not first. Enter opens the first match |
| Shortcuts | #settings/profile | ⌘/ help, ⌘N hire, ⌘1 Mercury, ⌘2–9 agents, ⌘, settings, Ctrl elsewhere | open |  |
| Status | #agents | 0 to 1 working counter, attention and plan usage, filter list on count | partly | no plan usage in the status bar |
| Offline | all | Loading, empty, reconnect, stale edit conflict, error, retry and focus return | code only |  |
| FirstRun | #setup | Once per person, website, apps, thinking provider, Skip step, Esc, first-agent recommendations | partly | `apps/desktop/src/test/first-run.test.ts` "says what each way of thinking needs", "suggests first agents", "skips one step, and Escape"; once per person is in `crates/crew-core/tests/people/first_run.rs` (not run in this change) |
| Permissions | #setup | Accessibility, microphone, screen recording, disk access and re-prompt | partly | `first-run-mac.test.ts` "asks for a Mac permission only on a press and ticks it without a reopen", "goes on without any permission" (native side recorded). Not tried on a real Mac |
| SignIn | #setup | Sign in and confirm identity before sensitive changes | open | Not part of setup, not assessed with the setup work |
| Switcher | #workspaces | Switch from upper left, selected workspace, new, switch back | open |  |
| Workspace | #settings/workspace | Rename on blur with Undo, plan limits, logo, owner-only delete | open |  |
| People | #settings/workspace | People list, invited state, make admin or member, make owner, remove | open |  |
| Invite | #settings/workspace | Email, role, invite, resend, cancel, admin may only invite members | open |  |
| Join | #workspaces | Matching identity accepts invitation, access starts on join | open |  |
| Groups | #settings/workspace | Create, manage, rename, remove groups of people without changing agent access | open |  |
| Isolation | all | Shared Brain, personal conversations, no cross-workspace listing, links or downloads | code only |  |
| RoomPrompt | #rooms | Focus purpose, Mercury prechecked, choose agent, Cancel, X, disabled Create until name, empty rooms CTA | done | agents.test.ts: "a new room focuses its purpose, ticks Mercury and waits for a name" |
| HirePrompt | #agents | Autofocus job, six examples, choosing hides presets and enables Draft, Not now | done | agents.test.ts: "the hire prompt asks for the job, shows six examples and can be left" |
| OutsidePrompt | #settings/connected | Outside + menu, Agent Card HTTPS address, optional operator, None, API key, bearer or OAuth client credentials, conditional input | open |  |
| Lead | #agents | Mercury lead card, chief of staff, orbit face, click for chat | done | agents.test.ts: "Mercury leads the list as chief of staff and a click opens the chat" |
| Lists | #agents | Rooms +, Agents show/filter and +, outside agents +, name, age, title changes to Replying, sidebar button, ⌘backslash | code only |  |
| Hire | #agents | Describe role or choose example, change name and look, choose where, Hire with ⌘Enter, setup cards | partly | `first-hour.test.ts` "drafts a schedule from a hiring sentence". No test for name and look, where, ⌘Enter or setup cards |
| Import | #marketplace | File or folder, paste instructions, preview omissions, confirm or cancel, ignore sensitive files | code only | paste, sensitive names and cancel are tested by places.test.ts; folder, ZIP and confirm are not |
| Discover | #marketplace | History scan, progress, offline pause, background, stop, skip, retry, hire selected | code only | discovery.rs covers saving and hiring; the scan worker is untested |
| Edit | #agents/agent | Change look, job, title, instructions, rules, tools, history, sharing, publish | partly | no public publishing |
| Reporting | #brain/org | Reports to changes presence in org chart without transferring ownership | done | places.test.ts "moves an agent in the org chart without changing its owner"; roster::org_history_cycle_and_revocation |
| Archive | #marketplace | Archive stops hand-offs, schedules and chat, restore, protect Mercury | code only | roster::archiving_stops_dependent_work_and_mercury_stays covers stopping; its new restore lines are not compiled yet |
| AgentShare | #agents/agent | Workspace sharing, separate configuration export, preview privacy omissions, revocable links | partly | no revocable links |
| Outside | #settings/connected | Outside agents, linked tools, scopes, revoke, no past room messages | open |  |
| Rooms | #rooms | Create, members, lead or @mention, editable goal, status and tasks, rename, leave, delete | code only |  |
| RoomShare | #rooms | Private by default, member list, shared-only sources, refuse private agents, restore privacy, cancel removed work | code only |  |
| RoomRules | #rooms/memory | Rules and feedback from refusals, private preferences excluded, score approvals | code only |  |
| Workflow | #rooms/workflows | Workflow roles, cards, version, review, pause, lead assignment | code only |  |
| Intro | #agents | Thread heading, main chat selector, centered identity, job, maker/date, day separator, welcome bubble | partly | `apps/desktop/src/test/first-run.test.ts` "returns to each chosen app" checks name, maker and day. No test for thread heading, chat selector or welcome bubble |
| Messages | #agents | Durable history, user on right, assistant on left, scrolling, day groups | code only |  |
| Threads | #agents | Main chat drop-down, per-job and side conversations, context on resume | code only |  |
| Composer | #agents | Message field, +, shield, permission, model, mic, disabled arrow, active square stop, queue while running | done | agents.test.ts: "the composer offers adding, the permission, the model, the microphone and send or stop" |
| Attach | #agents | Pick or drop files, remove before send, per-request attachment, image and document limits | code only | runs.rs: attachments_stay_with_their_room_recipient_and_version covers scope; picking and dropping untested |
| Send | #agents | Return sends, Shift-Return newline, optional ⌘Return, show steps, links | done | agents.test.ts: "Return sends and Shift Return does not, or Command Return when chosen", "a link in a reply opens in Mercury or, when chosen, asks to open the browser" |
| Model | #agents | Model for this thread, OpenCode selected in sample, plan, fallback, quotas and location | partly | no OpenCode, plan fallback or quotas |
| RunPlace | #agents/agent | This Mac, Cloud computer or hosted cloud, paid with plan, key or credits | partly | this Mac only, no cloud computer or payment choice |
| Effort | #agents/agent | Thinking and defaults, Auto, Low, Medium, High | done | agents.test.ts: "agent settings open where it runs, how hard it thinks and what it may do" |
| Permission | #agents/agent | Read only, Ask me first, Just do it owner only, shared constraints | done | agents.test.ts: "the permission page offers three rights...", "a shared agent is never offered Just do it..."; tools.rs: read_only_agents_are_never_offered_a_write_and_cannot_force_one; runs.rs: a_shared_room_always_asks_and_may_be_stricter |
| Handoff | #agents | Direct, Mercury delegation, member mention, task context, progress and report | code only |  |
| Split | #agents | Drag a row, modifier-click, context menu, up to eight, close or open alone | done | agents.test.ts: "up to eight chats open side by side, and each closes or opens alone" |
| Queue | #agents | Serial local and room work, queued follow-up, concurrent elsewhere, throttle | done | queueing.rs: one_chat_accepts_a_long_queue_and_each_turn_can_be_stopped, a_local_room_uses_its_hosts_capacity_and_keeps_the_requester_as_owner, three_run_across_workspaces_beside_an_independent_peer, a_lower_saved_ceiling_holds_until_it_is_reset |
| Progress | #agents | Thinking, steps, active tool, reply, footer and sidebar update together | code only |  |
| Question | #agents | Wait on question, answer from item, reopen, resume, attention count | done | agents.test.ts: "a question is answered on its card and counts as needing you"; tools.rs: a_question_is_answered_in_the_same_run; runs.rs: delegation_question_approval_edit_and_restart_leave_one_receipt |
| Approval | #agents | Explain operation, show all before approval, No left, optional Edit, action right, explicit press only | done | agents.test.ts: "an approval puts No on the left...", "a long request is read to the end before it can be approved..." |
| Revise | #agents | Feedback, edit, dismiss, Ctrl-Enter to approve, Escape to decline, fold to result | done | agents.test.ts: "a request can be replaced with other words...", "an approval puts No on the left...", "Command Return approves a focused request and Escape declines it" |
| Allow | #agents | Scoped approval, persistent exceptions, list and revoke, risky writes always ask | code only |  |
| Stop | #agents | Stop queued, active or waiting job, no late effects, failed and denied cases, retry linked to original | done | runs.rs: stop_denial_and_retry_never_leave_a_late_effect; tools.rs: a_stop_while_waiting_ends_the_run_for_good; queueing.rs: one_chat_accepts_a_long_queue_and_each_turn_can_be_stopped |
| Receipt | #agents | Open steps, provenance and durable result from Handled, chat or file | code only |  |
| Recovery | #agents | Restart during work, no duplicate effect, retain prompt, failure and retry | done | models.rs: a_restart_during_a_call_asks_for_a_retry_instead_of_repeating_it; folder_output.rs: a_restart_during_the_write_is_never_replayed |
| Rail | #agents | Header left/right toggles, strip, active marker, close X, resizing, narrow takeover, right strip remains | code only |  |
| AboutAgent | #agents/agent | Face, right now, how it works, owner, settings | partly | no "right now" section |
| Browser | #agents/browser | Address, back, forward, reload, empty, location, clear, take over, hand back, sign-in failure | partly | no website sign-in, so no sign-in failure state |
| Computer | #agents/computer | Screen, Use this Mac off, folder, quota, awake, sleep, take over and hand back, terminal | partly | no screen view, Use this Mac switch, quota, awake, sleep, take over or terminal in this panel |
| Files | #agents/files | Show in Finder, empty state, kind chips, newest first, next, previous and Escape | partly | no Show in Finder |
| Drafts | #agents/drafts | Draft list, one by one, whole draft, edit, dismiss, sending and unconfirmed states | partly | nothing is sent, so no sending or unconfirmed states |
| Side | #agents/side | Bubble icon, independent side conversations, promote, sync with floating and full chat | code only |  |
| Schedules | #agents/schedules | Recurring icon, create, owner, time zone, once, hourly, weekday, monthly, room scope | code only |  |
| ScheduleRun | #agents/schedules | Pause, change, run now, last and next run, skip while waiting, recent receipts, retry | code only |  |
| CalendarFeed | #settings/run | 60 day read-only calendar subscription, copy and reset private feed | open |  |
| Memory | #agents/memory | Brain icon, scoped memory, review, history | code only |  |
| SkillsRail | #agents/skills | Wand icon, agent switches, + or slash to run | done | agents.test.ts: "the skill panel has a switch for each agent", "slash and the plus menu offer assigned skills..." |
| AppsRail | #agents/apps | Grid icon, connect, agent access, disconnect | code only |  |
| LowerRail | #agents | Gauge target unknown, sliders open agent settings | code only |  |
| Dock | #settings/dock | Mercury fixed first, +, face, context menu, pins, reorder, drag vertically, left/right, size, hide and strip, unread dots | open |  |
| Floating | #agents | Small chat, close outside, open full, remove, keep, clear dot, real message box | code only | "a floating chat ..." covers all but keeping a temporary face on the dock |
| DockOS | #settings/dock | Above all apps and desktops, display choice, fall back when detached | open |  |
| Notch | #settings/notch | Hover or Option-Space, working, count, Review, Dismiss, temporary success or longer failure, pause | open |  |
| NotchOS | #settings/notch | 80–130 width, 100–125 height, reset, idle, live, cards, haptics, hide details while sharing | open |  |
| SideStart | #agents/side | New or Start a side chat, snapshot at stated time, list back, independent composer | done | agents.test.ts: "a side chat starts from the panel and has its own message field"; history.rs: branches_copy_only_past_completed_turns_and_answers |
| SideOpen | #agents/side | Ellipsis, Open as a page, Close, full width chat without Main chat selector, return to main | done | agents.test.ts: "a side chat opens as a page or closes from its menu, and leads back to the main chat" |
| SchedulePrefill | #agents/schedules | New schedule inserts Set up a schedule to and focuses, no submission | done | agents.test.ts: "new schedule puts the opening words in the message and sends nothing" |
| Tell | #agents/memory | Tell it something, Back, Title and Text, disabled Save, Cancel, no saved outcome | done | agents.test.ts: "tell it something has a way back, two fields and a save that needs words" |
| DraftEmpty | #agents/drafts | Loading card to nothing waiting message | done | agents.test.ts: "an empty Drafts panel shows its loading card and then says nothing is waiting" |
| AgentSettings | #agents/settings | Runs on, Model, Thinking, Permission, two Soon rows, Share, Plan, Archive and X | partly | the two future rows carry no Soon mark |
| AgentPlace | #agents/settings | Runs on opens subpage with Back, local indicated, per-chat override and schedule context | done | agents.test.ts: "agent settings open where it runs, how hard it thinks and what it may do" |
| ModelSheet | #agents/settings | Search, three initial options, Show all 14, Show fewer, no limits reported, disabled Save, Cancel | done | agents.test.ts: "the model sheet searches, shows three then all, and saves only a change" |
| AgentPermission | #agents/settings | Subpage, back, checkmark, Ask me first, Read only and Just do it menu | done | agents.test.ts: "the permission page offers three rights and marks the current one" |
| Skeleton | #agents | Memory 3 single rows, Skills 4 double rows, Apps 3 double rows then empty and CTA | partly | Skills shows 3 placeholder rows, not 4 (LoadSkills says 3) |
| Canvas | #canvas | Title, Layout Overview, Customize, greeting and zero counts | done | places.test.ts "opens Canvas with its title, layout controls, a greeting and zero counts" |
| Customize | #canvas | Widget picker, add, remove, reorder and resize with keyboard, save per user, restore | done | places.test.ts "adds, removes, moves, resizes and restores widgets and saves the layout for the member"; settings::layout_and_pins_are_checked_and_defaults_are_complete |
| Needs | #canvas | Empty inbox, decision queue, review in context, narrow All, per-agent list | done | places.test.ts "queues decisions, shows four with All on a narrow Canvas and lists them by agent", places.test.ts "shows empty Needs you, Working now and Handled, then running work and receipts that open" |
| Triage | #canvas | Done, tomorrow, next week, dismiss, mute sender, delegate, history, restore, check now | partly | no mute sender; Mercury reads no inbox, so there is no sender to mute |
| Working | #canvas | Empty sparkles, running details, open source conversation | done | places.test.ts "shows empty Needs you, Working now and Handled, then running work and receipts that open" |
| Handled | #canvas | Empty checklist, finished work with receipts | done | places.test.ts "shows empty Needs you, Working now and Handled, then running work and receipts that open" |
| Health | #canvas | No website, daily speed, accessibility, SEO and basics described only | done | places.test.ts "offers the site, the daily briefing, the Brain count and the calendar from an empty Canvas"; updates::a_daily_check_catches_up_once_after_a_restart_through_failure_and_recovery |
| Today | #canvas | Day selector, meetings and agents timeline, 08–19 labels, current time rule, connect calendar | done | places.test.ts "draws the day by agent with its hours, now, overlaps and links, and lists it as an agenda", places.test.ts "offers the site, the daily briefing, the Brain count and the calendar from an empty Canvas" |
| Brief | #canvas | Schedules suggests a daily 7 AM briefing with Add | done | places.test.ts "offers the site, the daily briefing, the Brain count and the calendar from an empty Canvas" |
| KnowledgeCount | #canvas | Brain count, empty state and Open link | done | places.test.ts "offers the site, the daily briefing, the Brain count and the calendar from an empty Canvas" |
| Overview | #brain | Ask the Brain, labeled source-to-knowledge-to-agent connections, counts, add source, connect another AI | done | places.test.ts "draws the Brain overview from sources through areas to agents, with counts" |
| Business | #brain/business | What we sell, why customers choose us, Add it, muted Mercury actions, Saved here and Who uses it Soon | done | places.test.ts "shows each Brain area with its sections, muted Mercury actions, saved items and users" |
| Customers | #brain/customers | Accounts table, Company, Plan, A year, target customer, competitors | done | places.test.ts "shows each Brain area with its sections, muted Mercury actions, saved items and users" |
| Directory | #brain/people | Search and chips Everyone, Team, Customers, Prospects, Partners, Investors, Vendors, empty hint | done | places.test.ts "searches the people directory and filters it by relationship" |
| Voice | #brain/voice | How we sound, preferences and things to avoid, empty and add | done | places.test.ts "shows each Brain area with its sections, muted Mercury actions, saved items and users" |
| Playbooks | #brain/playbooks | How to do the work, what good work looks like, Add it opens contextual drawer | done | places.test.ts "shows each Brain area with its sections, muted Mercury actions, saved items and users" |
| Learnings | #brain/learnings | What we have learned, what we have decided with dates | done | places.test.ts "shows each Brain area with its sections, muted Mercury actions, saved items and users" |
| Org | #brain/org | Org chart, search, chain, room filter, reporting lines, cycle prevention, historical scrubber | code only | search, chain, room filter and cycles are tested; the month scrubber is not |
| Sources | #brain/sources | Folders on this Mac with status, company profile, all documents, notes, add a source | done | places.test.ts "lists what the Brain learns from and offers a source" |
| SourcePicker | #brain/sources | Add a source, X, focused search, two columns, Files and notes, Import from ChatGPT or Claude, Website, scroll apps and Connect | done | places.test.ts "lists what the Brain learns from and offers a source" |
| MemoryForm | #brain/add | Context, textarea, optional title and description, workspace scope, disabled Add memory, Cancel and X | done | places.test.ts "adds a memory, a web page, documents and images from one drawer with their limits" |
| WebForm | #brain/add | URL, page vs whole site, Keep it up to date, disabled Add webpage | done | places.test.ts "adds a memory, a web page, documents and images from one drawer with their limits" |
| DocForm | #brain/add | Drop or browse PDF, DOCX, XLSX, PPTX, CSV, TSV, MD, TXT, JSON, YAML, HTML and Pages up to 50 MB each | done | places.test.ts "adds a memory, a web page, documents and images from one drawer with their limits" |
| ImageForm | #brain/add | Drop or browse PNG, JPEG, GIF and WebP up to 3.75 MB each, Add image | done | places.test.ts "adds a memory, a web page, documents and images from one drawer with their limits" |
| AIImport | #brain/add | Paste memories from another assistant, skip duplicates, bulk progress and resume | done | places.test.ts "imports pasted memories from another assistant and shows progress that can be resumed"; imports::a_durable_import_pauses_resumes_deduplicates_and_cancels |
| Review | #brain/review | All caught up, inferred knowledge withheld until Keep it, Not right, unreadable source, edit | done | places.test.ts "holds inferred knowledge for review with Keep it, Not right and Edit, and says when all is caught up"; library::knowledge_is_found_only_while_it_is_approved_and_its_source_is_on |
| Scope | #brain | Only you vs workspace, source visibility, agent scope, personal mail never shared | partly | no mail capture, so the personal mail rule has nothing to act on |
| Citations | #brain | Search, provenance, citation back to source, edit, delete, restore versions | code only | restoring an earlier version of a knowledge item is untested |
| Sync | #brain/sources | Disconnected, resync, folder sync, mail capture and failure | partly | no mail capture |
| Library | #artifacts | All files then types, Made by list, empty, blank Grid and List, ellipsis | done | places.test.ts "filters Artifacts by type, kind and maker, and switches between a blank Grid and List" |
| Kind | #artifacts | Kind All, Pages, Images, Video, Audio, Documents, Text and code, active tick | done | places.test.ts "filters Artifacts by type, kind and maker, and switches between a blank Grid and List" |
| Maker | #artifacts | Anyone, Me, Any agent, Mercury, Support, accessible agents | done | places.test.ts "filters Artifacts by type, kind and maker, and switches between a blank Grid and List" |
| View | #artifacts | Grid or List, more, working files, search, newest first, From opens chat | done | places.test.ts "filters Artifacts by type, kind and maker, and switches between a blank Grid and List" |
| Preview | #artifacts | Upload, author, open, previous and next, preview or download, delete, room readonly | done | places.test.ts "previews a file with its author, neighbors, download and delete, and uploads more" |
| Page | #artifacts | Editor, history, restore, sharing, export Markdown, text, PDF, Word, related chat | done | places.test.ts "offers a page its editor, history, sharing, exports and page chat"; library::text_is_kept_exactly_with_its_history_and_exports |
| Live | #artifacts | Dynamic pages, slides, chart, diagram, dashboard, regenerate, older formats read-only | code only | slides, chart, diagram and dashboard are tested; regenerate and read-only older formats are not |
| Market | #marketplace | Three-column cards, scroll, search/filter, agent setup, already hired opens agent | done | places.test.ts "browses the marketplace in cards with search, sections and agents already hired" |
| AllTeams | #marketplace | Ready-made teams, All 6 and arrows, agent faces, app marks, count, Build with Mercury and See the team | done | places.test.ts "shows three ready teams at a time with arrows, faces, app marks and counts" |
| Build | #marketplace | From your chats, Build your own, agent or team, proposal in chat, nothing hired before confirmation | done | places.test.ts "builds from your chats or your own words, and hires nothing before the confirmation"; rooms::a_listed_team_is_hired_with_chosen_roles_and_paused_schedules |
| TeamHire | #marketplace | Roles, reuse or omit, scope, location, final review, atomic hire, room and schedules | done | places.test.ts "walks a team hire through roles, tools, place and a last look before hiring"; rooms::a_listed_team_is_hired_with_chosen_roles_and_paused_schedules |
| YourAgents | #marketplace | Mine, Workspace and Archived filters, restore, share | done | places.test.ts "lists your agents by Mine, Workspace and Archived, with restore and share" |
| SkillList | #marketplace | Built-in skills, switches, max 25 active, write or import, edit, remove and assign | code only | switches, limit and assignment are tested; writing, importing, editing and removing are not end to end |
| AppList | #marketplace | Names and categories in connector-index, search, details, connect, configure, remove, failed and offline | done | places.test.ts "lists the directory, searches it and says when nothing outside may be contacted", places.test.ts "connects with a key, then shows the tools and which agents may use them", places.test.ts "disconnects only after a yes", places.test.ts "shows a broken connection with its error and a retry", places.test.ts "shows every app of the ledger in the marketplace with an honest state"; apps::the_directory_can_be_searched_and_says_what_an_app_needs |
| Updates | #marketplace | Version/update behavior unverified | missing | no version or update state for agents, teams or skills |
| SettingList | #settings | Search settings, slash focuses, match control names, Enter opens, section anchors, scope labels, undo | open |  |
| Profile | #settings/profile | Name, photo, time zone, call name, role, activity, shortcuts, sign out | open |  |
| Look | #settings/appearance | Graphite, Harbor, Umber, Dusk, Light with preview, immediate selection and Undo | open |  |
| Accent | #settings/appearance | Default, Iris, Sky, Lagoon, Orchid, Rose, Steel, focus and active tint | open |  |
| Icon | #settings/appearance | Six choices, Graphite, Paper, Harbor, Umber, Dusk, Sage | open |  |
| Sizing | #settings/appearance | Their own or Tinted, Smaller, Default, Larger, Largest scales 90/100/110/125, sample | open |  |
| Language | #settings/appearance | Automatic English, menu and assistant language | open |  |
| Notify | #settings/notifications | Pause, notch link, Mac banners, content, quiet hours, count, open OS settings | open |  |
| Levels | #settings/notifications | Every agent and overrides, Everything, Needs you, Nothing, sound preview, finish and send sounds | open |  |
| Devices | #settings/devices | Startup, stay awake, quit warning, permissions status and recheck, updates, storage, phone, signed-in devices | open |  |
| Privacy | #settings/privacy | Always allowed list, browser data, export, analytics cookie and usage switches, delete account | open |  |
| Account | #settings/privacy | ZIP, 7 days, delete requires identity and sole ownership checks | open |  |
| Mercury | #settings/mercury | Voice, wake word, mic, talk, mute, interruption | open |  |
| NotchSettings | #settings/notch | Show, preview on two displays, sliders, reset, behavior, feedback, test card | open |  |
| Plans | #settings/plans | Claude, ChatGPT, OpenCode, Google AI and Grok, add account, limits, check again, keys, upgrade, fallback | open |  |
| RunDefaults | #settings/run | Thinks with, Works, Auto through High, cloud 5, Mac 3, queued up to 20 | open |  |
| ChatSettings | #settings/run | Send with, Show steps, Open links in, calendar link | open |  |
| Connected | #settings/connected | Outside agents empty, Agent Card, request code, connect AI app | open |  |
| DockSettings | #settings/dock | Show, position, display, edge, 60–160%, hide, strip, new replies and temporary agents, pins | open |  |
| Connections | #settings/connections | Add app, import, custom MCP local or remote, tools reading Brain and new key | open |  |
| Billing | #settings/billing | Plan, usage, credits, upgrade, invoices and limits | not offered | Needs a hosted service |
| Vault | #settings/vault | Conditional Vault, secrets, restricted use, replace and delete | open |  |
| Support | #support | Report bug, categories, optional screenshot, support chat, tickets, human follow-up | open |  |
| Background | system | Close to menu bar, show, quit warning, continue in cloud | open |  |
| Phone | system | Phone pairing, notifications, response gestures, takeover | not offered | Needs a hosted service |
| Slack | system | Workspace chat sync, mentions, approval actions | not offered | Needs a hosted service |
| Focus | all | Tab order, focus ring, Escape, keyboard alternatives, accessible names, reduced motion, screen readers | code only |  |
| Transitions | all | Panel appearance, switching, hover, selected, disabled, loading, error recovery | code only |  |
| Specialist1 | #marketplace | Meeting prep | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Specialist2 | #marketplace | Research partner | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Specialist3 | #marketplace | Company writer | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Specialist4 | #marketplace | Security review | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Specialist5 | #marketplace | Launch desk | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Specialist6 | #marketplace | Pricing desk | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Specialist7 | #marketplace | Collections | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Specialist8 | #marketplace | Bookkeeper | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Specialist9 | #marketplace | Ops runner | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Specialist10 | #marketplace | Recruiter | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Specialist11 | #marketplace | Customer success | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Specialist12 | #marketplace | Inbox triage | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Specialist13 | #marketplace | Weekly numbers | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Specialist14 | #marketplace | Bug triage | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Specialist15 | #marketplace | Social | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Team1 | #marketplace | Sales team | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Team2 | #marketplace | Content studio | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Team3 | #marketplace | Finance team | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Team4 | #marketplace | Customer support | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Team5 | #marketplace | Recruiting | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Team6 | #marketplace | Investor updates | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Playbook1 | #marketplace | Revenue report | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Playbook2 | #marketplace | Investor update | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Playbook3 | #marketplace | Pipeline review | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Playbook4 | #marketplace | Cash position brief | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Playbook5 | #marketplace | Calendar prep | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Playbook6 | #marketplace | Customer health check | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Playbook7 | #marketplace | LinkedIn post | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Playbook8 | #marketplace | sales-outreach | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Playbook9 | #marketplace | content-marketing | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Playbook10 | #marketplace | deep-research-digest | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Playbook11 | #marketplace | competitor-analysis | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Playbook12 | #marketplace | inbox-triage | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Playbook13 | #marketplace | x-post | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Playbook14 | #marketplace | x-article | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| Playbook15 | #marketplace | refresh-active-page | code only | name check catalog::the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names is not compiled yet |
| App1 | #brain/sources and #marketplace | HubSpot · CRM, sales & calls · listed · position 1 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App2 | #brain/sources and #marketplace | Slack · Messaging & social · listed · position 2 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App3 | #brain/sources and #marketplace | Outlook · Email & calendar · listed · position 3 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App4 | #brain/sources and #marketplace | Superhuman · Email & calendar · listed · position 4 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App5 | #brain/sources and #marketplace | Gmail · Email & calendar · listed · position 5 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App6 | #brain/sources and #marketplace | Notion · Docs, files & knowledge · listed · position 6 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App7 | #brain/sources and #marketplace | Google Calendar · Email & calendar · listed · position 7 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App8 | #brain/sources and #marketplace | Stripe · Finance & commerce · listed · position 8 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App9 | #brain/sources and #marketplace | Linear · Projects & code · listed · position 9 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App10 | #brain/sources and #marketplace | Intercom · Customer support · listed · position 10 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App11 | #brain/sources and #marketplace | Google Drive · Docs, files & knowledge · listed · position 11 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App12 | #brain/sources and #marketplace | GitHub · Projects & code · listed · position 12 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App13 | #brain/sources and #marketplace | X (Twitter) · Messaging & social · listed · position 13 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App14 | #brain/sources and #marketplace | LinkedIn · Messaging & social · listed · position 14 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App15 | #brain/sources and #marketplace | Jira · Projects & code · listed · position 15 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App16 | #brain/sources and #marketplace | Jira Data Center · Projects & code · listed · position 16 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App17 | #brain/sources and #marketplace | Confluence · Docs, files & knowledge · listed · position 17 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App18 | #brain/sources and #marketplace | Asana · Projects & code · listed · position 18 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App19 | #brain/sources and #marketplace | Attio · CRM, sales & calls · listed · position 19 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App20 | #brain/sources and #marketplace | Dropbox · Docs, files & knowledge · listed · position 20 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App21 | #brain/sources and #marketplace | Airtable · Docs, files & knowledge · listed · position 21 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App22 | #brain/sources and #marketplace | Gong · CRM, sales & calls · listed · position 22 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App23 | #brain/sources and #marketplace | Fireflies · CRM, sales & calls · listed · position 23 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App24 | #brain/sources and #marketplace | Granola · CRM, sales & calls · listed · position 24 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App25 | #brain/sources and #marketplace | Freshdesk · Customer support · listed · position 25 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App26 | #brain/sources and #marketplace | Coda · Docs, files & knowledge · listed · position 26 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App27 | #brain/sources and #marketplace | Ashby · HR & recruiting · listed · position 27 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App28 | #brain/sources and #marketplace | Apollo · CRM, sales & calls · listed · position 28 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App29 | #brain/sources and #marketplace | Klaviyo · Marketing & email · listed · position 30 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App30 | #brain/sources and #marketplace | SendGrid · Marketing & email · listed · position 31 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App31 | #brain/sources and #marketplace | Instantly · Marketing & email · listed · position 32 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App32 | #brain/sources and #marketplace | Kustomer · Customer support · listed · position 33 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App33 | #brain/sources and #marketplace | Mixpanel · Analytics & SEO · listed · position 34 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App34 | #brain/sources and #marketplace | Amplitude · Analytics & SEO · listed · position 35 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App35 | #brain/sources and #marketplace | PostHog · Analytics & SEO · listed · position 36 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App36 | #brain/sources and #marketplace | Metabase · Analytics & SEO · listed · position 37 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App37 | #brain/sources and #marketplace | Datadog · Developer & ops · listed · position 38 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App38 | #brain/sources and #marketplace | Expensify · Finance & commerce · listed · position 39 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App39 | #brain/sources and #marketplace | Make · Automation · listed · position 40 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App40 | #brain/sources and #marketplace | Cal.com · Email & calendar · listed · position 41 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App41 | #brain/sources and #marketplace | Shortcut · Projects & code · listed · position 42 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App42 | #brain/sources and #marketplace | Luma · Email & calendar · listed · position 43 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App43 | #brain/sources and #marketplace | Twilio · Messaging & social · listed · position 44 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App44 | #brain/sources and #marketplace | Discourse · Messaging & social · listed · position 45 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App45 | #brain/sources and #marketplace | Chargebee · Finance & commerce · listed · position 46 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App46 | #brain/sources and #marketplace | WooCommerce · Finance & commerce · listed · position 47 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App47 | #brain/sources and #marketplace | Recharge · Finance & commerce · listed · position 48 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App48 | #brain/sources and #marketplace | Greenhouse · HR & recruiting · listed · position 49 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App49 | #brain/sources and #marketplace | HiBob · HR & recruiting · listed · position 50 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App50 | #brain/sources and #marketplace | Lattice · HR & recruiting · listed · position 51 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App51 | #brain/sources and #marketplace | Teamtailor · HR & recruiting · listed · position 52 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App52 | #brain/sources and #marketplace | Workable · HR & recruiting · listed · position 53 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App53 | #brain/sources and #marketplace | Salesforce · CRM, sales & calls · listed · position 54 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App54 | #brain/sources and #marketplace | Calendly · Email & calendar · listed · position 55 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App55 | #brain/sources and #marketplace | GitLab · Projects & code · listed · position 56 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App56 | #brain/sources and #marketplace | GitLab (self-managed) · Projects & code · listed · position 57 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App57 | #brain/sources and #marketplace | Front · Customer support · listed · position 58 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App58 | #brain/sources and #marketplace | SHOPLINE · Finance & commerce · listed · position 62 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App59 | #brain/sources and #marketplace | Shopify · Finance & commerce · listed · position 63 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App60 | #brain/sources and #marketplace | Brevo · Marketing & email · listed · position 66 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App61 | #brain/sources and #marketplace | Braze · Marketing & email · listed · position 67 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App62 | #brain/sources and #marketplace | Customer.io · Marketing & email · listed · position 68 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App63 | #brain/sources and #marketplace | Loops · Marketing & email · listed · position 69 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App64 | #brain/sources and #marketplace | Canny · Customer support · listed · position 70 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App65 | #brain/sources and #marketplace | Plain · Customer support · listed · position 71 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App66 | #brain/sources and #marketplace | Crisp · Customer support · listed · position 72 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App67 | #brain/sources and #marketplace | Pendo · Analytics & SEO · listed · position 73 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App68 | #brain/sources and #marketplace | Grafana · Developer & ops · listed · position 74 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App69 | #brain/sources and #marketplace | Cloudflare · Developer & ops · listed · position 75 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App70 | #brain/sources and #marketplace | Vercel · Developer & ops · listed · position 76 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App71 | #brain/sources and #marketplace | incident.io · Developer & ops · listed · position 78 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App72 | #brain/sources and #marketplace | Telegram · Messaging & social · listed · position 80 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App73 | #brain/sources and #marketplace | Paddle · Finance & commerce · listed · position 81 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App74 | #brain/sources and #marketplace | Google Search Console · Analytics & SEO · listed · position 82 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App75 | #brain/sources and #marketplace | Google Analytics · Analytics & SEO · listed · position 83 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App76 | #brain/sources and #marketplace | ActiveCampaign · Marketing & email · listed · position 29 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App77 | #brain/sources and #marketplace | Gorgias · Customer support · listed · position 59 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App78 | #brain/sources and #marketplace | Lever · HR & recruiting · listed · position 60 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App79 | #brain/sources and #marketplace | BambooHR · HR & recruiting · listed · position 61 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App80 | #brain/sources and #marketplace | Copper · CRM, sales & calls · listed · position 64 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App81 | #brain/sources and #marketplace | PandaDoc · Docs, files & knowledge · listed · position 65 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App82 | #brain/sources and #marketplace | Supabase · Developer & ops · listed · position 77 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App83 | #brain/sources and #marketplace | Jotform · Docs, files & knowledge · listed · position 79 | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App84 | #marketplace | Basecamp · Projects & code · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App85 | #marketplace | Bitbucket · Projects & code · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App86 | #marketplace | Bitly · Marketing & email · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App87 | #marketplace | Box · Docs, files & knowledge · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App88 | #marketplace | ClickUp · Projects & code · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App89 | #marketplace | Close · CRM, sales & calls · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App90 | #marketplace | Discord · Messaging & social · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App91 | #marketplace | Docusign · Docs, files & knowledge · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App92 | #marketplace | Eventbrite · Email & calendar · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App93 | #marketplace | Harvest · Finance & commerce · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App94 | #marketplace | Help Scout · Customer support · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App95 | #marketplace | Mailchimp · Marketing & email · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App96 | #marketplace | Miro · Docs, files & knowledge · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App97 | #marketplace | monday.com · Projects & code · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App98 | #marketplace | PayPal · Finance & commerce · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App99 | #marketplace | Pipedrive · CRM, sales & calls · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App100 | #marketplace | Productboard · Projects & code · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App101 | #marketplace | Reddit · Messaging & social · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App102 | #marketplace | Smartsheet · Projects & code · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App103 | #marketplace | Square · Finance & commerce · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App104 | #marketplace | Todoist · Projects & code · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App105 | #marketplace | Trello · Projects & code · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App106 | #marketplace | Typeform · Docs, files & knowledge · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App107 | #marketplace | Vimeo · Marketing & email · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App108 | #marketplace | WordPress.com · Marketing & email · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App109 | #marketplace | Wrike · Projects & code · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| App110 | #marketplace | Zendesk · Customer support · coming | done | places.test.ts "shows every app of the ledger in the marketplace with an honest state" |
| PlanCheck | #settings/plans | OpenCode checking → free warning, Ollama, Copilot sign in, Zen, Go, model list, browser and disconnect | open |  |
| PlanKey | #settings/plans | Add key → empty field, Get a key, Cancel and disabled Save for OpenAI. Anthropic, Gemini, OpenRouter, xAI, Groq, DeepSeek and Mistral rows | open |  |
| PlanAccounts | #settings/plans | Signed-out ChatGPT plan, Default, ellipsis, Add account, Disconnect, Codex host and Remove | open |  |
| PlanInstall | #settings/plans | Claude Code, Antigravity CLI and Grok Build, setup and install or use another installation | open |  |
| Usage | #agents/usage | UTC seven-day chart, zero credits with two runs, Chats, payer and hover highlight | partly | no credits or payer |
| ModelFilter | #agents/settings | Typing narrows model rows, clear search icon, Save disabled with no selection, Cancel | done | agents.test.ts: "the model sheet searches, shows three then all, and saves only a change" |
| AgentNext | #agents/settings | Local plan change applies on next run. Chat override wins. Permission explains exceptions | code only |  |
| PlainConfirmation | #agents | Plain agent reply asks for confirmation in text. Conditional follow-up → Thinking and queued composer. No visible approval card or final result | code only |  |
| DockChat | #agents | Edge dock floating Mercury, three-dot menu, close, steps disclosure, numbered reply, pill composer with caret and disabled send | code only | "a floating chat ..." covers menu, close, steps, numbered reply and disabled send; the pill and caret are looks only |
| DockOverlay | system | Dock face then plus visible on top of a second app and plan sheet. Notch face and three dots | open |  |
| WorkspaceReport | #settings/workspace | Workspace name and logo, teams, people, invite Member or Admin, delete confirmation | open |  |
| RoomGate | #agents/<room> | Local override requires the owner to allow one member run. Saving needs a separate decision | done | rooms/rooms.rs: a_local_member_request_waits_for_the_owner_and_feedback_stays_in_the_room, a_declined_room_run_needs_a_fresh_decision_and_a_stricter_room_cancels_it |
| RoomStatus | #agents/<room> | Status, goal, active tasks, earlier work, approval share and feedback this week | code only |  |
| WorkflowRoles | #agents/<room> · Workflows | Roles, limits and which agent checks work | code only |  |
| WorkflowPause | #agents/<room> · Workflows | Pause all work or propose Start again | done | rooms/workflows.rs: proposals_versions_pause_restore_and_stale_decisions |
| WorkflowVersions | #agents/<room> · Workflows | Change proposal, explain differences, Bring back as new version | code only |  |
| WorkflowCards | #agents/<room> · Workflows | Check assigned tasks, return results and save on approval | done | rooms/workflows.rs: two_parallel_cards_are_reviewed_and_saved_only_after_a_person_approves |
| LiveRoster | #settings/workspace | Team editor while membership changes | open |  |
| LateRead | #agents | Out-of-order poll after a new side chat | done | agents.test.ts: "an older copy of the workspace arriving late changes nothing" |
| Context | #agents | Branch cutoffs, delegation scope, earlier answers and revocation of sources | done | history.rs: branches_copy_only_past_completed_turns_and_answers, a_handoff_and_a_delayed_save_keep_the_original_restrictions, evidence_is_checked_again_after_the_model_answers, only_the_last_seven_turns_are_replayed |
| DockWindow | #settings/dock | Detach chat, switch pinned agent, return dock to main window | open |  |
| HealthSchedule | #canvas | Daily health, history, pause, failure, start after restart | done | updates::a_daily_check_catches_up_once_after_a_restart_through_failure_and_recovery, updates::losing_the_role_or_membership_clears_checks_and_cadence |
| SourceUpdate | #brain/sources | Check frequency, disable, changed content and review, provenance | done | updates::a_changed_page_keeps_history_waits_for_review_and_stops_when_disabled, updates::frequency_is_only_changed_by_the_owner_of_an_enabled_webpage |
| NarrowBrowser | #agents/browser | Reader replaces chat, Back to chat restores it | code only |  |
| PrefUndo | #settings | Save notice with Undo, overlapping edits, permissions | open |  |
| ProfileZone | #settings/profile | Time zone, personal clock, day rollover | open |  |
| NoticePause | #settings/notifications | Not paused, hour, tomorrow 9, indefinite, resume, quiet hours and overnight custom times | open |  |
| MacNotice | #settings/notifications | Behind window, locked, unanswered question after 2 minutes, macOS settings, phone handoff | open |  |
| PrivateNotice | #settings/notch | Hide content and decisions while sharing | open |  |
| DecisionCount | #canvas | Who needs to decide before the room run and before a resulting action | done | attention::a_room_gate_moves_from_the_owner_to_the_requester |
| RoomBrowser | #agents/browser | Separate room and agent browser data, active sign-ins, clear only one, private reader-to-Brain scope | partly | no website sign-ins to keep apart or clear |
| LoadComputer | #agents/computer | Three 36 pt placeholders, two lines at 56 pt intervals before the empty state | code only |  |
| LoadFiles | #agents/files | Four file placeholders, title widths decrease from 230 to 161, 115 pt subtitle | done | agents.test.ts: "Files shows its placeholders while loading" |
| LoadDrafts | #agents/drafts | 340 × 160 bordered card, three rows, 28 pt icon and 48 pt intervals | code only |  |
| LoadSide | #agents/side | Four rows against outer edge, no inset card | code only |  |
| LoadSchedule | #agents/schedules | Three rows with switch-shaped placeholders and New schedule visible | done | agents.test.ts: "Schedules shows its placeholders while loading" |
| LoadMemory | #agents/memory | Three single-line placeholders with 52 pt intervals | code only |  |
| LoadSkills | #agents/skills | Three two-line rows before empty skills panel | done | agents.test.ts: "Skills shows its placeholders while loading" |
| LoadApps | #agents/apps | Three two-line rows before empty apps panel | done | agents.test.ts: "Apps shows its placeholders while loading" |
| ReadAll | #agents | Show all, read to end, reconsideration after editing, keyboard review, stale version | done | agents.test.ts: "a long request is read to the end before it can be approved, and a changed one closes" |
| ScheduleDecision | #canvas | Review opens the schedule question or approval without leaving Canvas. Same card on schedule details | code only | decisions::a_question_on_a_schedule_is_answered_in_place; the Canvas card is untested |
| ScheduleExpiry | #agents/schedules | Replace an unchanged pending action, expire in seven days without denial, show reason | done | decisions.rs: a_scheduled_request_expires_after_a_week_and_a_manual_one_stays, an_identical_scheduled_request_replaces_the_old_card_once_it_is_ready |
| ImportReview | #marketplace | Preview instructions, sensitive name filtering, Review these lines, optional files, skills and schedules, Bringing over, Hire, Open | code only | preview and omissions are tested; extras, Bringing over and Open are not |
| ImportCrew | #marketplace | Choose crew roles, name, lead and private room. Cancel before Hire team. Open the room | code only | agent_imports::a_private_crew_is_created_at_once_with_recurring_plans_off; the screens are untested |
| ImportProject | #marketplace | Claude projects, chat-only fallback to Find my agents, schedule opt-in, inactive copies | code only | |
| SessionDraft | #agents | Keep unsent text grouped by thread across reload, restart and workspace switch. Persistence semantics unobserved | partly | kept per window: unsent text is lost when the app quits |
| SendRecovery | #agents | Commit succeeds and reply is lost, request never delivered, explicit retry, typing during reconnection | done | agents.test.ts: "a message whose reply was lost...", "a message that never arrived stays typed...", "words typed while the connection comes back are kept" |
| MCPShared | local stdio | External client can read workspace knowledge and shared notes, never private notes | done | brain_mcp::only_approved_enabled_shared_material_is_readable_and_revocation_is_immediate |
| MCPSearch | local stdio | search by query and limit with passages, score, source and dates | code only | new test brain_mcp::a_search_hit_and_a_note_carry_their_passage_source_path_revision_and_dates is not compiled yet |
| MCPNotes | local stdio | list_memories and read_memory with item ID, path, revision and date | code only | new test brain_mcp::a_search_hit_and_a_note_carry_their_passage_source_path_revision_and_dates is not compiled yet |
| MCPSkills | local stdio | list_skills and get_skill, built-in naming precedence and SKILL.md or JSON | done | brain_mcp::skills_follow_the_current_workspace_switches |
| MCPPrompts | local stdio | catch_me_up, company_context, recall, capture_for_team and skill prompts | partly | no capture_for_team prompt |
| MCPWrite | local stdio | remember, forget, prepare_brain_capture, save_page, version checks, restore, private pages | missing | the local client is read only: no remember, forget, prepare_brain_capture or save_page |
| MCPAuth | #settings/connections | Issue or revoke API key with read or write permission, connect AI app, OAuth consent, credit tracking | open |  |
| CustomName | #settings/connections | Connect a custom MCP, name, server URL, this-computer notice | open |  |
| CustomAuth | #settings/connections | Sign in or API key header, advanced client ID, reconnect and pending states | open |  |
| CustomTools | #settings/connections | Connected tool list and refresh, individual switches, Read-only and Asks first | open |  |
| CustomReview | #settings/connections | Call a tool from an agent, show exact request, wait for approval, allow or decline | open |  |
| CustomFailure | #settings/connections | Disconnect, error and retry, new or undescribed tools and schedule restrictions | open |  |
| MailCompose | #agents/drafts | Compose recipient, CC, subject and whole body from an agent chat | done | agents.test.ts: "an email draft is written with recipient, copy, subject and the whole text, and nothing is sent" |
| MailReview | #agents/drafts | One by one, Show whole draft, Edit, Dismiss, Next, review long drafts before saving | done | agents.test.ts: "drafts are reviewed one by one, edited, dismissed, and a long one is read first" |
| MailReplace | #agents/drafts | Start from the edited version, close the prior draft with Replaced by a newer draft | done | agents.test.ts: "drafts are reviewed one by one, edited, dismissed, and a long one is read first"; money/mail.rs: edit_replace_dismiss_and_retry_keep_the_edited_body |
| MailCanvas | #canvas | One item per draft under Needs you, Review, Not now, synchronized rail and chat | code only | mail::not_now_is_never_an_approval_and_restore_obeys_current_access covers Not now; rail and chat sync untested |
| MailExport | #agents/drafts | Keep a local draft, download a message with headers and body, open from receipt | code only |  |
| MailDelivery | #agents/drafts | Send, Send all, sending animation, sent or accepted, unconfirmed delivery and Check again | missing | no sending at all (drafts stay local, money/mail.rs: nothing_is_ever_sent) |
| MailThread | #agents/drafts | Gmail or Outlook draft links, reply and reply-all quoting, thread history and recipients | missing | no Gmail or Outlook draft links, quoting or history |
| ExportScope | #settings/privacy | ZIP of all owned messages, notes, pages, uploads and records as JSON and Markdown, exclude private content of others | open |  |
| ExportRequest | #settings/privacy | Request export, notification, download from the same place within seven days, confirm identity by email | open |  |
| DayRows | #canvas | Team and calendar, agent rows, 8 am through 7 pm, current time and shaded future | done | places.test.ts "draws the day by agent with its hours, now, overlaps and links, and lists it as an agenda" |
| DayBlocks | #canvas | Overlapping work, hourly runs, content before 8 am and after 8 pm, time order and deep links | code only | drawing is tested; no test of the hourly times the server lists for a day |
| DayAgenda | #canvas | Day menu, chronological alternate display and empty view. Only the closed Day control is observed | done | places.test.ts "draws the day by agent with its hours, now, overlaps and links, and lists it as an agenda" |
| NeedsMenu | #canvas | Header hover, Check now, Clear all, How it ranks and filtered, snoozed or handled entries | done | places.test.ts "offers every to-do choice, Clear all, Check now and the handled and deferred lists", places.test.ts "orders decisions by keyboard, resets the order and explains the ranking" |
| NeedsCompact | #canvas | Show four rows and open All on a narrower Canvas | done | places.test.ts "queues decisions, shows four with All on a narrow Canvas and lists them by agent" |
| NeedsAgent | #agents | Per-agent waiting list, same items as the Canvas | done | agents.test.ts: "the count in the list of agents opens what waits, grouped by agent" |
| ScheduleAway | #agents/schedules | Wait until next due time or skip a late run, never move automatically to cloud | done | people/schedules.rs: after_a_long_gap_only_the_latest_time_runs, skipped_times_are_grouped_and_never_made_up_for |
| ScheduleGaps | #agents/schedules | Consecutive skipped times, reasons, expand each group to every individual time | code only |  |
| ScheduleManual | #agents/schedules | Run now during an existing wait, retain questions, block duplicate active work and retry a failure | done | people/schedules.rs: a_run_by_hand_leaves_an_open_question_and_retries_run_one_at_a_time |
| ScheduleLead | #agents/schedules | Start a job for a room lead, room confirmation and pause with reason when the lead changes | code only |  |
| ScheduleShare | #agents/schedules | Switch between personal and workspace visibility, distinguish a room audience | done | people/schedules.rs: a_shared_schedule_shows_its_plan_and_nothing_else, a_room_schedule_follows_the_lead_and_a_missing_owner_stops_nobody_else |
| ScheduleNotify | #agents/schedules | Notify me for personal schedules, no switch in rooms, failed and quiet states | code only |  |
| ScheduleRow | #agents/schedules | Personal switch and last outcome on each row, room participant, status and reason | code only |  |
| ScheduleLanguage | #agents/schedules | Every Monday at 8, weekday, hourly and monthly prompts, preview frequency and time | done | agents.test.ts: "previews how often and when for: ..." (5 sentences) |
| ScheduleChange | #agents/schedules | Change asks in chat, before and after, recheck on confirmation | done | agents.test.ts: "a change to a schedule typed in the chat shows before and after, and saves only the reviewed version" |
| ScheduleLimits | #agents/schedules | Daily credit limit, plan exhausted, eligible for cloud run or retry, quiet when no changes | missing | no credits, plans or cloud runs |
| ReviewLine | #brain | Overview shows pending count and Review leads to Upkeep | done | places.test.ts "draws the Brain overview from sources through areas to agents, with counts" |
| ReviewFile | #brain/review | Unreadable files, retry text extraction, show original and recovery | done | places.test.ts "offers to read an unreadable file again and to open its original"; library::reading_a_file_again_brings_its_text_back_for_review |
| ContactForget | #brain/people | Forget company contact limited to owner or admin. Private contacts remain private | done | library::shared_knowledge_changes_only_through_an_admin_or_its_owner, library::an_admin_cannot_read_personal_notes_or_approve_a_source_that_is_off |
| SharedReview | #brain/review | Shared note editing, review of profile changes, privileges on Delete and Restore | done | library::shared_knowledge_changes_only_through_an_admin_or_its_owner |
| OldNote | #canvas | Out-of-date note, field, old and new value, source, date and a correction for one’s own note | done | places.test.ts "shows an out-of-date note with old and new values, source, dates and the choice"; note_checks::a_private_note_is_offered_only_to_its_writer_and_updating_keeps_its_history, note_checks::a_shared_note_goes_to_managers_without_a_correction_and_stops_with_the_role |
| OldKinds | #canvas | Renewal date, discount, budget, deal stage and deal value. Skip ambiguous wording, three per week | code only | only the discount kind and the weekly limit are tested |
| OldChoice | #canvas | Update the note or Discard, only people with permission to edit | done | places.test.ts "shows an out-of-date note with old and new values, source, dates and the choice"; note_checks::a_private_note_is_offered_only_to_its_writer_and_updating_keeps_its_history, note_checks::a_shared_note_goes_to_managers_without_a_correction_and_stops_with_the_role |
| NoteRequest | #agents | Mercury corrects or forgets the item, asks first when needed | done | note_requests.rs: that_is_wrong_targets_only_the_last_citation_and_keeps_history, a_retry_keeps_the_same_note_and_forgetting_needs_its_own_choice |
| NoteSingle | #agents | Tell Mercury that a single cited fact is wrong. Pin one personal note and compare the proposed replacement | code only |  |
| NoteForget | #agents | Forget a specific record through Mercury with a separate destructive decision | done | note_requests.rs: a_retry_keeps_the_same_note_and_forgetting_needs_its_own_choice |
| NoteStale | #agents | Retry, answer, cancel, stale or inaccessible note and inferred correction awaiting review | done | note_requests.rs: read_only_or_a_changed_note_stops_before_and_after_the_answer, only_the_requester_decides_and_an_inferred_note_waits_for_review_again |
| PagePrivate | #pages | A page has a conversation with its creator or Mercury, preserve the existing chat across reopen | done | page_edits::a_page_chat_keeps_its_agent_and_a_shared_page_keeps_the_chat_private, page_edits::an_unavailable_creator_falls_back_to_the_lead_only_for_the_maker |
| PageEdit | #pages | Ask the agent to edit an existing document in place from its originating chat or beside the page | done | page_edits::a_follow_up_revision_can_be_edited_undone_and_survives_a_restart, page_edits::a_page_chat_keeps_its_agent_and_a_shared_page_keeps_the_chat_private |
| PageUndo | #pages | Edited by the agent, Undo, Earlier versions and restore | done | places.test.ts "names the agent that edited a page and undoes the edit after a yes"; page_edits::a_follow_up_revision_can_be_edited_undone_and_survives_a_restart |
| PageScope | #pages | Change audience between personal and workspace. Conversation and prompt access remain separate | done | page_edits::a_page_chat_keeps_its_agent_and_a_shared_page_keeps_the_chat_private |
| PageUnavailable | #pages | Waiting Mac offers Ask Mercury now when cloud can take over | missing | Mercury has no cloud to take over |
| SiteScope | #brain/website | Just this page or The whole site and Add website | done | places.test.ts "adds a memory, a web page, documents and images from one drawer with their limits" |
| SitePlan | #brain/website | Keep website content up to date and send new knowledge to review | done | sites::a_linked_import_keeps_provenance_exclusions_review_refresh_and_removal |
| SiteControls | #brain/website | Read progress, warnings, pause, resume, cancel, check now, frequency, disconnect and excluded pages | done | places.test.ts "shows a website read with its progress, excluded pages and controls"; sites::a_late_reply_after_pause_or_cancel_is_discarded_and_check_now_reads_again, sites::a_pause_targets_the_same_pass_even_while_the_cursor_moves |
| SiteRecovery | #brain/website | Restart mid-read, reject changed or removed input, suspend when user leaves or access changes | done | sites::a_linked_import_keeps_provenance_exclusions_review_refresh_and_removal, sites::a_late_reply_after_pause_or_cancel_is_discarded_and_check_now_reads_again, sites::roles_membership_and_audience_are_rechecked_while_the_worker_reads |
| SetupModel | #agents | First card at the top of the window for the thinking provider, including Claude and ChatGPT plans | partly | `apps/desktop/src/test/first-run.test.ts` "says what each way of thinking needs and looks again when asked". Claude and ChatGPT plans cannot be set up yet and are shown as not available |
| SetupWebsite | #agents | Owner or admin company website, with a follow-up only if supplied | partly | `apps/desktop/src/test/first-run.test.ts` "shows a teammate who joins only what applies to them" (no website step). Follow-up card for a read site is only in `crates/crew-core/tests/people/first_run.rs` (not run in this change) |
| SetupApps | #agents | Pick app names during setup, then return to them in Mercury’s chat one at a time | done | `apps/desktop/src/test/first-run.test.ts` "keeps an edited first task across a quit", "returns to each chosen app in Mercury's chat, one at a time" |
| SetupAgents | #agents | First agents based on the kinds of work selected, accept or skip before hiring | done | `apps/desktop/src/test/first-run.test.ts` "suggests first agents for the chosen kinds of work, which can be accepted or skipped" |
| SetupExit | #agents | Skip step, Skip setup, Escape exits, do not repeat across workspaces, first joined member | partly | `apps/desktop/src/test/first-run.test.ts` "skips one step, and Escape leaves setup", "shows a teammate who joins"; `first-hour.test.ts` covers Skip setup. No repeat across workspaces is in `crates/crew-core/tests/people/first_run.rs` (not run in this change) |
| FindConsent | #marketplace | Offer newest or all, no read until requested. Progress in background, stop, working list and ready indicator | code only | the scan worker is untested |
| FindReview | #marketplace | Details, task, app reach, repeated rules, possible schedule and room suggestion | code only | |
| FindHire | #marketplace | Hire or skip, Hire all omits inaccessible apps, Open chat, revisit or read again, no duplicate hires | code only | discovery::bulk_hiring_is_atomic_with_unique_names_accepted_rules_and_a_paused_schedule; Hire all leaving out apps is untested |
| FindAgain | #agents | Best two checked, re-offer at most once a week, under Mercury suggests and his chat, expire 30 days from read | code only |  |
| FindMinimum | #marketplace | Fewer than three chats, empty state, retry and malformed export | code only | the interface states are untested |
| FindPrivacy | #marketplace | User messages only, remove addresses, links, numbers, keep kinds of jobs and accepted rules, omit input text | code only | discovery::input_carries_no_free_text_and_needs_distinct_supported_values; the scan worker is untested |
| FindVolume | #marketplace | Newest 1,000, all from an export, newest 300 in setup | code only | |
| FindExpiry | #marketplace | Stop, clear, interrupted read recovery, competing read, switch and expiry without losing hired agents | code only | expiry and clear are tested in discovery.rs; stop and interrupted reads are not |
| PreviewFile | #artifacts | Step through read-only uploaded documents and older formats, download the original, previous and next file shortcuts | code only | arrow keys and download are tested; older formats and Page keys are not |
| PreviewPDF | #artifacts | Page navigation, fit, zoom, text and failed render in a PDF preview | partly | no rendered pages, page navigation or zoom: PDF is offered as text and download only |
| PreviewGrid | #artifacts | Spreadsheet from CSV or Excel. Newer Help describes legacy sheets as read-only. Native formulas and edit support uncertain | code only | library::the_viewer_shows_one_sheet_or_slide_at_a_time; row filter and sheet steps untested |
| PreviewDeck | #artifacts | Older presentation read-only with download. No reference capture of the deck layout | code only | slide text is tested in the viewer; older format read-only is not |
| PreviewWord | #artifacts | Document layout and semantics, tables, headings, original download and extracted text | code only | no test of a readable DOCX layout in the viewer |
| PreviewChange | #artifacts | Restrict preview to accessible artifacts. Stop displaying revoked content and reject late requests after switching or replacement | code only | removal closing the preview and late replies are untested |
| DeckNotes | #artifacts | Read deck text, speaker notes and tables by slide. Exact renderer, hidden slides and citation format unknown | code only | slide text is tested; speaker notes and tables are not |
| ReadImage | #brain/review | Provide a searchable description for an uploaded image, allow corrections and review. The guide does not identify the recognition method | done | transcription::a_reading_changes_nothing_and_saved_text_waits_for_review_with_its_author, transcription::a_gif_says_what_to_do_instead |
| ReadScan | #brain/review | Recover text from a scanned PDF. No guide establishes optical recognition or the UI | missing | a scanned PDF is refused: this build cannot draw PDF pages |
| ReviewImage | #brain/review | Check scope before reading and before saving. Preserve the uploaded bytes and withhold new text until review | done | transcription::a_reading_changes_nothing_and_saved_text_waits_for_review_with_its_author, transcription::members_cannot_read_or_add_text_and_a_withdrawn_source_stops_both |
| FolderList | #brain/sources | Folders on this Mac, Connect folder, per-folder state and last scan, unavailable or replaced | done | places.test.ts "lists folders with their state and offers the folder menu and file-change runs"; folders::renames_edits_pauses_and_removals_on_disk_follow_into_the_copies, folders::forgetting_a_copy_keeps_the_file_and_leaves_it_out_until_chosen_again |
| FolderChoose | #brain/sources | Find a file, Select all, Deselect all, checked folders follow new files, exact file and Choose files… | code only | server rules tested in folders.rs; the file picker is not |
| FolderSync | #brain/sources | Personal copy follows additions, edits, moves and removal once a minute while running. Brain edits stay local | done | folders::only_the_selected_files_become_private_copies_that_wait_for_review, folders::renames_edits_pauses_and_removals_on_disk_follow_into_the_copies |
| FolderSkip | #brain/sources | Synced with skips, View reasons, old Office versions, file size, hidden entries, links, unreadable, missing or replaced folder retains copies | code only | old Office, links, hidden and unreadable are tested; size limit and View reasons wording only partly |
| FolderMenu | #brain/sources | Sync now, pause, resume and disconnect with copies retained. Delete from Brain keeps the original unchanged | done | places.test.ts "lists folders with their state and offers the folder menu and file-change runs"; folders::renames_edits_pauses_and_removals_on_disk_follow_into_the_copies, folders::forgetting_a_copy_keeps_the_file_and_leaves_it_out_until_chosen_again |
| FolderEvent | #brain/sources | On file changes, choose an active schedule and enable automatic runs. At most once a minute per folder. No initial run or file names delivered | done | places.test.ts "lists folders with their state and offers the folder menu and file-change runs"; folders::a_change_starts_its_private_schedule_without_names_or_knowledge |
| FolderWrite | #agents/agent | Save a new file to a connected folder from a private conversation. Replace only when explicitly requested. Saved from chat list | partly | new files only, replacing is not offered |
| FolderTarget | #agents/agent | Choose a named local folder, new file name, output type and content in a private chat. Chat replies confer no file authority | code only |  |
| FolderProof | #agents/agent | Exclusive save, review edited contents, deny, stop, preserve existing destination, confirm a receipt and re-ingest to review | done | folder_output.rs: denying_leaves_nothing_and_just_do_it_still_asks, a_new_file_is_only_created_after_an_answer_an_edit_and_an_approval, the_receipt_links_the_synced_copy_to_its_job_and_it_waits_for_review, names_that_leave_the_folder_or_hide_are_refused_and_nothing_is_overwritten, stopping_during_the_write_cannot_be_retried |
| FolderUncertain | #agents/agent | If a write is interrupted before a committed receipt, do not replay or assume successful completion | done | folder_output.rs: a_restart_during_the_write_is_never_replayed |
| Storage | #settings/devices | Space by kind, free space and Measure again, disable Clear when no inactive runtimes or logs | open |  |
| DeviceFiles | #settings/devices | File permission explanation, allowed folders and system status refresh | open |  |
| BrowserData | #settings/privacy | Agent browsers list, sites, empty state, clear sign-ins for one agent, keep other agents and rooms separate | open |  |
| BrowserRun | #agents/browser | Watch an agent use Browser, close the panel, progress with source links, Stop and receipts | code only |  |
| BrowserTake | #agents/browser | Take over an agent’s Browser during a run, work with it, then Hand back. Hide handoff controls at rest. | code only |  |
| BrowserBlock | #agents/browser | Sign-in needed, Take over, Go on without, I’ve signed in, explain exclusions and expire the card | partly | no sign-in, I have signed in, or card expiry |
| BrowserScope | #agents/browser | May read pages with panel closed. File access, uploads, images and input fields depend on permission and site session | partly | text reading only: no file access, uploads, images or input fields |
| BrowserRecovery | #agents/browser | Switch windows or restart during handoff, do not repeat a read interrupted mid-request, ignore late results | done | web/browsing.rs: a_request_interrupted_by_restart_fails_and_a_retry_reads_again, a_reply_arriving_after_take_over_is_ignored_and_the_address_can_be_replaced |
| DockUnread | #settings/dock | Mark new replies, temporary agents, keep, clear dots and synchronize across open chats | open |  |
| DockKeys | #settings/dock | Keyboard traversal, open, return focus, context menu, reorder, scroll and move on edge | open |  |
| DockDrag | #settings/dock | Drag vertically from the edge, align to the active agent, bound height and persist across restart | open |  |
| DeletePlan | #settings/privacy | Review account removal, exact address, transfer ownership first and handle plan conflicts | open |  |
| DeletePrivate | #settings/privacy | Delete sign-in, private data, singleton workspaces and local identity | open |  |
| DeleteShared | #settings/privacy | Deleted user attribution, shared work stays, paused schedule succession | open |  |
| QueueCapacity | #settings/run | Fixed three per member on Mac, cloud maximum five, up to 20 cloud jobs waiting. Chats, schedules, work cards and oldest-first starts | open |  |
| QueueWait | #agents | What uses a slot during input waits, concurrent room cards, stop and restart | done | queueing.rs: the_oldest_eligible_job_starts_and_a_waiting_decision_frees_its_slot, a_coordinator_holds_its_chat_for_its_own_cards_without_using_a_slot |
| NeedsOrder | #canvas | Drag items, positions for a day and longer-term agent preferences. Keyboard alternatives and reset are local. | done | places.test.ts "orders decisions by keyboard, resets the order and explains the ranking"; attention::positions_last_a_day_and_the_preference_survives_until_reset |
| NotchShortcut | #settings/profile | Change, key capture, enable, Use default, system key conflicts | open |  |
| ProfileActivity | #settings/profile | Workspace tokens, active days, current streak, peak day and messages sent | open |  |
| SignOut | #settings/profile | Current session, confirmation, clear browser data, return after restart | open |  |
| LocalSessions | #settings/devices | This device, last active, sign out another or all others, stale and denied confirmations | open |  |
| TaskAssignment | #canvas → #agents | Delegate with instructions, Mercury chat, job review, stop, denial or retry | done | todos::delegation_stop_retry_denial_and_an_approved_page |
| NeedsClear | #canvas | Clear all target list, preservation of promises and approval controls | done | places.test.ts "offers every to-do choice, Clear all, Check now and the handled and deferred lists"; todos::a_bulk_clear_is_bound_to_the_reviewed_set_and_leaves_everything_else |
| Commitment | #brain → #agents → #canvas | A promise is past due, promise to you, Done, Not a promise and Dismiss | code only | todos::a_promise_tracks_one_approved_source_and_follows_up_privately; Mark done on a promise is untested |
| FollowUp | #agents | Follow up on a promise made to you, then review and decide | done | money/todos.rs: a_promise_tracks_one_approved_source_and_follows_up_privately, a_changed_replacement_or_source_revokes_an_old_follow_up |
| NeedsBrief | #agents | Ask Mercury “What needs me?” | done | money/todos.rs: the_brief_is_personal_and_dates_are_strict |
| NotchDismiss | Activity → #canvas | Review and Dismiss leave the approval waiting until a decision in the app | open |  |
| NotchNudge | #settings/notifications | One additional banner for an unanswered question after two minutes | open |  |
| PaletteActions | ⌘K | Enter for Ask, New agent, New room, Invite people, Billing and Talk to Mercury, action by keyboard | open |  |
| ComposerSkills | #agents | Slash and skill name, plus then Use a skill, assignment and revocation, plain instruction routing | done | agents.test.ts: "slash and the plus menu offer assigned skills, until the skill is taken away"; people/roster.rs: skill_switches_limits_and_routing |
| RoomMentions | #agents/<room> | Type @ and pick a member, direct request and task owner | done | agents.test.ts: "@ picks a member for a direct request or gives a person a task" |
| RoomLimits | #rooms | First agent ticked leads, one lead, up to 12 agents and 50 total participants | done | agents.test.ts: "the first ticked agent leads and a room takes no thirteenth agent"; rooms/room_editor.rs: limits_include_the_owner_and_there_is_one_current_lead |
| RoomShareReview | #agents/<room> | Review history visibility, identify private agents, Settings or Take out, share or return to private | code only |  |
| RoomPeople | #agents/<room> | Goal and open tasks bar, yours count, status and assignment to a person, Needs you | code only |  |
| RoomFollowup | #agents/<room> | Three quiet follow-ups, blocked, record outcome, stop on removal | done | rooms/room_tasks.rs: follow_ups_are_opt_in_recover_once_and_block_after_three, only_the_assignee_records_progress_and_the_outcome, leaving_removal_and_room_deletion_stop_reminders |
| RoomBrief | #agents | Mercury proposes creation with roster and brief, approval creates and posts, change confirmation | done | rooms/room_requests.rs: a_reviewed_room_is_created_once_and_its_brief_is_posted_as_the_requester, owner_changes_keep_other_fields_and_never_widen_access_by_themselves |
| RevenueMeasures | #agents | /revenue-report for October, ordinary language, MRR, ARR, new and churned business, expansion, growth, failed payments, top accounts | done | money/revenue.rs: currencies_are_filtered_and_split_and_each_movement_is_computed, the_documented_question_needs_an_assigned_skill_and_a_source |
| RoomChange | #agents | Grouped changes, lead, location, room or agent access, sharing, people, removal, private, permissions, no standing approval | code only |  |
| RoomDeleteCard | #agents | Separate irreversible delete from Mercury requires owner approval and lists effects | code only |  |
| RoomOpen | #agents | Offer Open on private room cards and allow current room only in shared conversation | done | rooms/room_requests.rs: natural_phrases_pick_unique_names_and_show_a_link_to_open, a_member_may_rename_and_add_agents_but_not_override_lead_or_scope |
| RoomRestrictions | #agents | No schedule changes, non-lead in-room requests, adding to full-access room, removing owner or removing lead without successor | code only |  |
| SourceScroll | #brain/sources | 83 listed sources, scroll positions, hover, Connect and app-specific scope claims | code only | the 83 listed apps are tested; scroll and hover are visual |
| HireSteps | #marketplace → #agents | Add agent, location confirmation, Apps and Later, schedule and Not now, checks, editable first question or missing-app explanation | code only | first_job.rs covers the first question; the setup cards are untested |
| StartDraft | #agents | An offered first task can be edited before sending. Missing services and absent inputs must be identified. No job created by setup alone. | done | `apps/desktop/src/test/first-run.test.ts` "keeps an edited first task across a quit and only leaves it in the chat", "names the app a first task cannot reach and starts nothing" |
| CollectInvoices | #agents → Drafts | Collections, aging and escalation, disputed invoices excluded, no changes, discounts or automatic sending | done | money/invoices.rs: statuses_age_disputes_missing_contacts_and_duplicate_ids_are_checked, a_later_dispute_withdraws_open_drafts_and_keeps_earlier_receipts, ownership_scope_and_tools_are_mandatory |
| MonthClose | #agents | Bookkeeper, month end payments, payouts, refunds, exceptions and open questions | done | money/statements.rs: a_monthly_breakdown_separates_payouts_and_asks_about_gaps |
| WeekReport | #agents | Weekly numbers, comparison to the prior week, revenue and paying customers, Monday at 8 | code only |  |
| MeetBrief | #agents | Meeting prep, participants, deal context, questions and missing facts. Read only. | partly | only a Meeting prep agent template, no dedicated brief; needs a model |
| M-Notes | #mind/notes | Three-pane notes studio: folders, smart folders, pin, search, checklists, attachments, links, mentions, locked notes | open | |
| M-Meetings | #mind/meetings | Record microphone and system audio, transcribe on this computer, notes, action items, auto-stop, floating pill | open | |
| M-Tasks | #mind/tasks | Board and list, create, edit, move, due dates, link to notes and meetings | open | |
| M-Mind | #mind/graph | Knowledge graph, search, reflect, evidence, corrections | open | |
| M-Ask | #agents | Ask about notes, meetings and messages with citations through the lead agent | partly | citations proven for Brain and notes (tools.rs); messages only through a connected app |
| M-Automations | #mind/automations | Trigger, instructions and tools run by the real agent engine on a real scheduler, with receipts | open | |
| M-Connectors | #mind/connections | Apple Notes, Reminders, iMessage, Obsidian, Things, WhatsApp, Podcasts, folders: read-only, incremental | open | |
| M-Enterprise | #mind/enterprise | Pair, preview redactions, push, routing rules, receipts | open | |
| M-MCP | #settings/connections | Serve Mercury to Claude, Cursor and others with per-client access | open | |
| M-Privacy | #settings/privacy | On-device only enforced in Rust, keep data local, what assistants can see | open | |
| M-Insights | #canvas | Proactive insight cards computed from real data only | missing | Canvas has no insight cards |
| M-Quick | system | Global quick ask and quick capture | open | |
| M-Import | #mind/notes | Import and export the vault as a zip | open | |

## Mercury 0.2.0 features from the owner’s Field Guide

Their source code is not on `main`, so these are built from the guide.

| ID | Where | What must work | Status | Evidence |
| --- | --- | --- | --- | --- |
| G-Today | #mind/today | Today view with My day, Urgent tasks and Meetings first; suggested actions open their source and become a reviewed task | open | |
| G-Orb | everywhere | Drop orb: type, photo, camera, voice note, link or file up to 10 MB, with a destination review before saving | open | |
| G-Cortex | #mind/graph | 3D map with orbit, pan and focus, plus Network and List; each link says whether it comes from Markdown, a mention, similar text or timing; confirm a suggested link | open | |
| G-Ask | #mind/ask | Answers with numbered sources, and Draft task or Draft note that needs a confirm | open | |
| G-Recall | #mind/recall | Recall search with filters and adjustable weights; live briefs save the question and filters, never the answer; exclude a note from recall | open | |
| G-Hold | system | Hold to talk: quick note, insert into a field, or to-do draft; Escape cancels; failed saves keep the text for retry; shortcuts can be changed | open | |
| G-Listen | #mind/listen | Live dictation with a consent box, transcript import (VTT, SRT, TXT, Markdown), playback of notes, review before saving | open | |
| G-Style | #mind/voice | Writing style profile from up to 12 of the person’s own notes; Adapt draft | open | |
| G-Assistant | system | Mac assistant, off by default: wake name, listen once, preview, confirm or discard, undo, 30-second expiry, action history | open | |
| G-Sync | #mind/connections | Background sync for Mail, Calendar, Notes, Reminders, Safari, Things, Messages, watched folders and exports, with an interval, pause and disconnect | open | |
| G-Share | #settings/connections | Temporary read access to up to eight chosen notes for one named client, expiring within 15 minutes | open | |
| G-CLI | #mind/tools | Run a local program or stdio MCP tool with an approval for every launch and exact inputs shown | open | |
| G-Enterprise | #mind/enterprise | Inspect locally, cloud privacy preview, submit or discard each department copy, submission history | open | |
| G-Canvas | #mind/canvas | GenUI Canvas and View together for selected people or projects | open | |

## Hover, voice and look

| ID | Where | What must work | Status | Evidence |
| --- | --- | --- | --- | --- |
| H-Control | system | Control the desktop by voice or text through hover: find the control, check the action, ask before anything risky, show what changed | open | |
| H-Private | system | Hover never reads password managers, private browser windows or locked notes, and stops at once when told | open | |
| H-Speak | everywhere | Spoken answers: Mercury reads a reply aloud, with stop and voice choice | open | |
| H-Dictate | system | Dictation into any app through the same speech engine as Hold to talk | open | |
| H-All | #settings and system | Every other hover feature works from Mercury: research, image making, workflows, shopping help, connections, phone companion pairing, action trace |
| D-Palette | everywhere | Dark background and grays from the current Mercury palette on the reference layout | open | |
| D-Motion | everywhere | Transitions and animations match the owner’s recordings, and respect Reduce Motion | open | |
| D-Logo | everywhere | Rain logo in window, menu bar, onboarding and app icon, replaceable only in the source | partly | `apps/desktop/src/test/first-run.test.ts` checks setup shows `/mark.svg`. The workspace button draws another glyph (`icons.js` mark) or the workspace logo; menu bar and app icon not checked |
