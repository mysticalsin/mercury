# Agently for Mac: screens, transitions and animation, from 15 screen recordings

How to read this file
- Times are recording+second (103236@4.2s). Sizes are logical points (recording pixels / 2). Window 1728x1084; the last four recordings are 1728x1117 and include the macOS menu bar (app content sits about 34 pt lower).
- Capture is variable frame rate, usually 16.7 ms per frame. Every duration is +/- one frame (about 17 ms) unless said otherwise. "1 frame" = no animation, one-frame change. "Ease-out" is judged from per-frame opacity or offset samples, not from source code.
- Colours are sampled from decoded video frames, so compression and colour-matrix error of a few levels applies.
- The last four recordings carry overlays from the screen-automation tool (blue blob, "Capture remaining ... views" pill, "Checking this action for safety" chip). Label Inferred: they are not part of Agently and must not be rebuilt. The small face-plus-"+" tab on the right screen edge is Agently's agent dock.
- Private content (people, messages, account and billing details, local model names, file paths) is deliberately left out.

## 103236: chat with a working agent; Browser, Computer and Files panels
Clicks: close Browser (1.04) - hover Browser in right strip (3.14) - open Browser (3.22) - Computer (4.24) - Files (5.02).

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| RC001 | Chat | While the agent works: header/status bar "1 working", sidebar row says "Replying" with shimmer, composer placeholder "Queue a message for when <agent> finishes", send becomes a square Stop button; "Ask me first" and engine pill "OpenCode" stay | Sent turn in progress | 103236@0.0s | Observed | local |
| RC002 | Chat | "Thinking..." row: agent face plus grey text with a light band sweeping left to right | While working | 103236@1.1-3.2s | Observed | local |
| RC003 | Panels | Closing a right panel is instant; the chat column recentres in the same frame and the strip highlight and indicator vanish | Click x | 103236@1.04s | Observed | local |
| RC004 | Right strip | Hover tooltip with the panel name fades in while sliding about 4 pt left; it disappears at once on click | Hover Browser | 103236@3.14-3.20s | Observed | local |
| RC005 | Panels | Opening: chat recentres in one frame, panel content fades in over about 210 ms, strong ease-out | Click Browser | 103236@3.22-3.45s | Observed | local |
| RC006 | Browser | Very short loading state "Connecting browser..." with a sentence that it will open automatically (visible about one frame here) | Open Browser | 103236@3.22s | Observed | mac |
| RC007 | Browser | Empty state "<agent>'s browser", explains sign-ins belong to this agent's browser on this Mac and that some sites need a regular browser; footer "On this Mac" and "Clear browser data"; address placeholder "Enter a website address" | No page loaded | 103236@3.45s | Observed | mac |
| RC008 | Right strip | Active indicator: 1.5-2 pt bar at the strip's right edge grows from its centre (8 to 18 pt) while fading in, about 110 ms; previous button's highlight fades out over about 5 frames | Switch panel | 103236@4.24-4.35s | Observed | local |
| RC009 | Panels | Switching between open panels swaps content in one frame | Computer, Files | 103236@4.24s, @5.02s | Observed | local |
| RC010 | Computer | Empty state "<agent> isn't using your Mac" / "Every app it opens and every click shows here."; toggle "Use this Mac" with note that it reads the screen and works with files, one agent at a time | Open Computer | 103236@4.3s | Observed | mac |
| RC011 | Files | "Show in Finder"; empty "No files yet" / "What <agent> makes or reads for you lands here." | Open Files | 103236@5.1s | Observed | mac |

## 103416: Canvas (customize mode), then Brain
Clicks: hover Brain in rail (3.1) - Brain (3.44) - "Org chart" (6.49). Progress bar and status text animate throughout.

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| RC012 | Canvas | Customize mode: every widget gets a drag handle, a remove x and a resize corner | Customize on | 103416@0.0s | Observed | local |
| RC013 | Canvas | Widgets: "Needs you" (empty "Nothing needs you yet"), "Working now" (agent row + progress bar), "Handled" ("Nothing handled yet"), "Site health" ("No website yet"), "Today" (8 am-7 pm timeline with current-time pill, team/calendar, "Meetings" + "Connect your calendar"), "Schedules" (suggested schedule + "Add"), "Brain" (count of things known, "Nothing saved yet") | Canvas | 103416@0-3s | Observed | local, cloud |
| RC014 | Canvas | Indeterminate progress bar: track 48x4, white segment 16 wide travels from -16 to +48 (clipped), period 1.60 s, strong ease-in-out (about 100 pt/s mid-travel) | Agent working | 103416@0-3s | Observed | local |
| RC015 | Navigation | Switching rail section: old content gone in one frame, about 30 ms near blank, then sidebar and main fade in (about 180 ms, ease-out), no movement | Rail Brain | 103416@3.44-3.62s | Observed | local |
| RC016 | Brain | Left list: "Ask the Brain" (Cmd K), "Overview", "Areas" (Org chart, Business, Customers, People, Voice, Playbooks, Learnings), "Upkeep" (To review, Sources) | Brain | 103416@3.7s | Observed | local |
| RC017 | Brain | Overview: title "<workspace>'s Brain", one-line description, "N things from N source", "Add a source"; three columns Sources / What it knows (six "Nothing yet" rows) / Agents joined by curves; "Connect another AI" | Brain > Overview | 103416@3.7s | Observed | local, cloud |
| RC018 | Brain | Org chart loading: main area blank for at least 240 ms, then a skeleton bar begins | Click Org chart | 103416@6.49-6.75s | Observed | local |
| RC019 | Status bar | Bottom-left "N working" counter updates live ("1 working" to "0 working") | Agent finishes | 103416 contact sheet | Observed | local |

## 103432: macOS preview zoom of a Canvas screenshot
Not an app recording of Agently interaction (498x460). The zoom at 1.43-1.66 s and black from 2.06 s are macOS preview behaviour (Inferred). Most text is too small to read.

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| RC020 | Canvas | Normal (non-customize) mode: header "Canvas", a layout selector, "Customize" button; widgets have no handles; "Day" selector on Today; "Open" on Brain | Canvas | 103432@0-1.4s | Observed | local |

## 103451: Brain areas, Add knowledge sheet, Add a source dialog
Clicks: Business, Customers (1.86), Voice (2.76), Playbooks (3.48), "Add it" (4.38), tabs Memory/Webpage/Document/Image (about 5.5 on), close (8.12), Sources, "+ Add a source" (12.6), scroll, close (17.38).

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| RC021 | Brain | Switching area inside Brain is instant (no fade, unlike rail section switch) | Sidebar item | 103451@1.86s, 2.76s | Observed | local |
| RC022 | Brain areas | Empty page: icon tile, title, description, "Nothing here yet", "Edit with Linus"; sections with dashed box "Nobody has written this yet." + hint, "Add it", "Draft it with Linus"; aside "Saved here 0", "Who uses it" ("Soon") | Open area | 103451@0-4s | Observed | local |
| RC023 | Brain areas | Sections: Business (What we sell, Why customers choose us); Customers (Accounts table Company/Plan/A year/Next, Who we target, Who we compete with); Voice (How we sound, Preferences and things to avoid); Playbooks (How to do the work, What good work looks like); Learnings (What we have learned, What we have decided) | Areas | 103451@0-4s | Observed | local |
| RC024 | Brain upkeep | To review: holds items the Brain will not use until approved; empty "All caught up." Sources: rows Folders on this Mac, Company profile, All documents, Your notes, "+ Add a source" | Upkeep | 103451@9-12s | Observed | local |
| RC025 | Sheet | Right sheet (576 wide, 12 pt margins, bg about #222) fades in and slides about 12 pt from the right, about 200 ms ease-out; scrim fades to about 50% black | "Add it" | 103451@4.38-4.58s | Observed | local |
| RC026 | Add knowledge | Segmented tabs Memory / Webpage / Document / Image with a caption each; content swaps in one frame, pill highlight cross-fades about 100 ms (does not slide) | Tab click | 103451@5.54-5.63s | Observed | local |
| RC027 | Add knowledge | Memory: "What should <agent> know?" textarea; Webpage: URL field, "Just this page"/"The whole site", "Keep it up to date: By hand", optional title and description; "Who can use this?"; Cancel + primary button disabled while empty | Tabs | 103451@4.6-8.1s | Observed | local, cloud |
| RC028 | Add knowledge | Document drop zone: PDF, DOCX, XLSX, PPTX, CSV, TSV, MD, TXT, JSON, YAML, HTML, Pages, up to 50 MB each. Image: PNG, JPEG, GIF, WebP, up to 3.75 MB each; "Browse files" | Tabs | 103451@6-8s | Observed | local |
| RC029 | Sheet | Close (Cancel or x) is instant | Click | 103451@8.12s | Observed | local |
| RC030 | Sources | "Add a source" modal (768 wide, about 23 pt from top and bottom) fades and scales from about 0.98, about 210 ms ease-out, darker scrim; search box; "Add your own" (Files and notes, Import from ChatGPT or Claude, Website); "Apps" two-column list with "Connect"; row hover highlight | "+ Add a source" | 103451@12.63-12.83s | Observed | local, cloud |
| RC031 | Sources | Dialog closes instantly | Close | 103451@17.38s | Observed | local |

## 103517: Marketplace, Artifacts, Brain People
Clicks: scroll Marketplace (3.1, 3.85), rail Artifacts (4.99), Kind menu (5.9), Made by menu (6.9), Grid/List (7.95, 8.99), rail Brain (9.82), People (10.81).

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| RC032 | Marketplace | "Ready-made teams" carousel with count and arrows, "See the team"; "Ready-made agents" grid with "Add agent" or "Open <name>"; cards for finding agents from AI history and building your own; "Works with" icons; sticky header; card hover lightens background | Rail Marketplace | 103517@0-5s | Observed | cloud |
| RC033 | Artifacts | Left filters: All files, Pages, Images, Video, Audio, Documents, Text and code; "Made by" agents. Header pills "Kind All", "Made by Anyone", Grid/List, overflow | Rail Artifacts | 103517@5.1s | Observed | local |
| RC034 | Artifacts | Empty state "Nothing here yet" / uploads, documents and agent output land here | No files | 103517@5.1s | Observed | local |
| RC035 | Menu | Dropdown (200 wide, 32 rows, radius about 12, check on selected) fades and scales about 0.97 to 1 from the trigger, about 140 ms ease-out; closes instantly | Kind / Made by | 103517@5.93-6.06s, close 6.90s | Observed | local |
| RC036 | Artifacts | Kind options: All, Pages, Images, Video, Audio, Documents, Text and code. Made by: Anyone, Me, Any agent, then each agent | Menus | 103517@6-7.2s | Observed | local |
| RC037 | Artifacts | Grid/List highlight changes over about 100 ms | Toggle | 103517@7.95s | Observed | local |
| RC038 | Brain People | Description of who belongs, "Search N people", chips Everyone, Team, Customers, Prospects, Partners, Investors, Vendors with counts (zero-count Prospects and Vendors dimmed); empty-state sentence pointing to Sources | People | 103517@10.81s | Observed | local |

## 103545: Settings
Clicks: nav items Appearance, Notifications, Devices, Privacy, then the Agents group and Agent dock, scrolling each.

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| RC039 | Settings | Nav: "Search settings" ("/" key hint); You (Profile, Appearance, Notifications, Devices, Privacy), Agents (lead agent, Notch, Plans and keys, How agents run, Connected agents, Agent dock), Workspace (Workspace, Billing, Connections) | Settings | 103545@0s | Observed | local |
| RC040 | Settings | Page change is instant; the anchor-pill row appears a frame or two later (about 50 ms layout settle) | Nav click | 103545@2.01s | Observed | local |
| RC041 | Settings | On scroll a 48 pt sticky header appears: background and pills in one frame, pills jump about 96 pt right next frame, title fades in about 150 ms | Scroll | 103545@2.87-3.06s | Observed | local |
| RC042 | Appearance | Looks: Graphite, Harbor, Umber, Dusk, Light; 7 accent dots; 6 app icons; agent colours "Their own/Tinted"; text size Smaller/Default/Larger/Largest; language "Automatic"; live sample line | Appearance | 103545@0-1.9s | Observed | local, mac |
| RC043 | Notifications | Pause; Notch link; Mac banners, Say what it's about, Quiet hours, Count on the Dock icon, "Open System Settings"; per-agent Everything/Needs you/Nothing; sounds on finish (with Play, choice) and on send/approve | Notifications | 103545@2-4s | Observed | mac |
| RC044 | Devices | "This MacBook Pro": open at login, keep awake, ask before quitting; Permissions rows Accessibility, Microphone, Screen Recording, work with files (Allow), Notifications, "Check again"; anchors Updates, Storage, Your phone, Signed in on | Devices | 103545@4.3s | Observed | mac |
| RC045 | Privacy | Always allowed (empty "Nothing yet"), Agent browsers per agent (cookie state, "Sign out of all"), Request export, Analytics cookies, Usage analytics, Delete account | Privacy | 103545@5.75s | Observed | local, cloud |
| RC046 | Notch | Show the notch; previews with and without a physical notch; width and height sliders with Reset; behaviour toggles (live in notch, answers as cards, at-rest face, displays without notch, haptics); cards toggle and "Send a test" | Notch page | 103545 mid | Observed | mac |
| RC047 | How agents run | Defaults for every new agent (thinks with, works, effort Auto/Low/Medium/High), concurrency numbers for cloud (5) and per Mac (3), send with Enter or Cmd Enter, show steps, where links open | Page | 103545 mid | Observed | local |
| RC048 | Connected agents | "Add an outside agent"; sections Outside agents (empty), Access code ("Make a code"), Your AI apps ("Connect") | Page | 103545 mid | Observed | cloud |
| RC049 | Agent dock | Show dock, position above other apps, display, screen edge Left/Right, size 60-160% (default 100%), hide when not in use, edge strip (disabled), mark new replies, show agents with new messages, pinned agents list | Page | 103545 late | Observed | mac |

## 103607: agent side panels, agent settings, model dialog, permission menu
Clicks: Memory (2.25), Skills (about 4.1), Apps (8.75), Agent settings (9.93), Runs on (11.17), back, Model (13.34), Show all (14.73), close (15.73), Thinking, Permission, permission menu (19.26).

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| RC050 | Loading | Skeleton: 4 rows of a 44 pt rounded square plus two bars, about #262626 on #1b1b1b, static (no pulse or shimmer) | First open of a panel | 103607@2.4s | Observed | local |
| RC051 | Loading | Skeleton durations here: Memory about 920 ms, Skills about 700 ms, Apps about 580 ms | Panel open | 103607@2.25-3.17, 4.11-4.81, 8.75-9.33 | Observed | local |
| RC052 | Panels | Panel content fades in about 110-150 ms after the one-frame layout | Open | 103607@2.25-2.39s | Observed | local |
| RC053 | Memory/Skills/Apps | Empty states: "Nothing learned yet" + "+ Tell it something"; "No skills on yet" + "+ Add from Marketplace"; "No apps yet" + "+ Connect an app", with note that deleting and paying always ask first | Panels | 103607@3-10s | Observed | local, cloud |
| RC054 | Agent settings | Rows: Runs on, Model, Thinking, Permission, Tell me (Soon), While it works (Soon), Share ("Share..."), Plan, "Archive <agent>..." | Agent settings | 103607@9.93s | Observed | local |
| RC055 | Agent settings | Sub-pages have back chevron and title; change is instant (no slide) | Row click | 103607@11.17s | Observed | local |
| RC056 | Agent settings | Runs on: "Local" on the Mac using the member's plan; Thinking: Auto/Low/Medium/High segmented; Permission: "Ask me first", "Read only", "Just do it" with explanation | Sub-pages | 103607@11-19s | Observed | local |
| RC057 | Model dialog | "Model for <agent>" about 386 wide: note, "Search models", provider group with limit note, 3 models, "Show all N", Cancel, Save disabled until change; fades and scales from about 0.98, about 220 ms ease-out | Model row | 103607@13.34-13.56s | Observed | local |
| RC058 | Model dialog | Show all expands instantly to 14 rows ("Show fewer"); row hover fades about 3 frames; close instant | Click | 103607@14.73s, 15.73s | Observed | local |
| RC059 | Menu | Permission menu fades with about 3 pt drop/slight scale, about 130 ms; anchored right of and below trigger | Dropdown | 103607@19.26-19.39s | Observed | local |
| RC060 | Chat | Hover action row under a bubble: copy, speaker (dim), branch, overflow, time | Hover message | 103607@15.8s on | Observed | local |

## 103951: right strip tour
Clicks: Browser, Computer (1.83), Files (3.17), Drafts (4.45), Side chat (5.73), Schedules (8.05), Memory (9.38), Skills, Apps.

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| RC061 | Right strip | Order: agent face, Browser, Computer, Files, Drafts, Side chat, divider, Schedules, Memory, Skills, Apps; bottom Usage, Agent settings | Always | 103951@0-10s | Observed | local |
| RC062 | Loading | Static skeleton then content: Computer about 430 ms, Files 460 ms, Side chat about 650 ms, Schedules 630 ms; already-loaded Memory/Skills/Apps show at once | Panel switch | 103951@1.83-9.4s | Observed | local |
| RC063 | Drafts | Two-stage load: skeleton, then bordered card with 3 skeleton rows, then "Nothing waiting. <agent> never sends on its own." (about 660 ms) | Open Drafts | 103951@4.45-5.11s | Observed | local |
| RC064 | Side chat | Empty "No side chats yet", explanation that it is a throwaway branch not touching the main chat, "Start a side chat"; header "+ New" | Open | 103951@6.38s | Observed | local |
| RC065 | Schedules | Empty "No schedules yet" / ask in chat and it runs on its own / "+ New schedule" | Open | 103951@8.7s | Observed | local |
| RC066 | Focus | Keyboard focus shows a light outline ring on a settings row | Focus | 103951@0.0s | Observed | local |
| RC067 | Window | Title bar with traffic lights drops over the top (macOS full-screen behaviour) | Pointer at top | 103951@12.86s | Observed | mac |

## 104013: composer prefill, memory form, side chat
Clicks: "New schedule" (about 4.0-4.5), Memory (5.81), "Tell it something" (6.80), Cancel (7.87), Side chat (8.83), New (10.45), overflow (11.65), "Open as a page" (12.82), back to main chat (about 15.2).

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| RC068 | Schedules | "New schedule" prefills the composer with "Set up a schedule to " with caret; send turns white/enabled; dim when empty | Click | 104013@4.0-5.6s | Observed | local |
| RC069 | Memory | "Tell it something" swaps (instantly) to a form: back title, "Title" input, "Text" area, Save (disabled when empty), Cancel | Click | 104013@6.80s | Observed | local |
| RC070 | Side chat | New side chat: about 390 ms of message-shaped skeletons, then header with back, "New side chat", overflow, "+ New"; caption that it picks up from the main chat as of a time; own composer "Ask on the side" (about 340x48, mic, send) | Start | 104013@10.45-10.84s | Observed | local |
| RC071 | Side chat | Overflow menu "Open as a page", "Close" (about 200 wide, fades 100-150 ms, closes instantly) | Overflow | 104013@11.65-11.75s, 12.80s | Observed | local |
| RC072 | Side chat | "Open as a page": instant; panel closes and the side chat becomes the main page (no "/ Main chat" in header) | Menu | 104013@12.82s | Observed | local |
| RC073 | Chat | Returning to the main chat shows a full-page skeleton (header, strip, bubbles) for only about one or two frames, then content | Navigate | 104013@15.20-15.23s | Observed | local |

## 104117: new room, new agent job prompt, outside agent
Clicks: "New room" (0.2), tick a member (1.59), close (2.68), add agent (3.78), suggestion chip (4.86), "Not now" (12.86), "+" at Outside agents (15.87), "Add an outside agent", button (17.07), sign-in dropdown (18.31), choose (19.47), close (20.68).

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| RC074 | Rooms | Rooms empty page: sentence about agents and people in one room, "@" asks one of them; "+ New room" | Rooms | 104117@0s | Observed | local |
| RC075 | New room | Modal about 520x376: name field focused (placeholder "What's it for? e.g. ..."), "Who's in it" agent rows with checkboxes (lead agent pre-ticked), Cancel, "Create room" disabled; fades and scales from about 0.99, about 200 ms ease-out | "+ New room" | 104117@0.22-0.42s | Observed | local |
| RC076 | New room | Checkbox toggles instantly; dialog closes instantly | Click | 104117@1.59s, 2.68s | Observed | local |
| RC077 | New agent | Job prompt modal 580 wide, about 278 tall: textarea "Describe the job, the way you'd tell a person", six example chips, "Not now", "Draft" disabled; fades in while rising about 4 pt, about 170-200 ms ease-out | Add agent | 104117@3.78-3.95s | Observed | local |
| RC078 | New agent | Picking a chip fills the field, removes the chips (modal shrinks to about 200 tall, instantly, re-centred) and Draft turns white over about 150 ms | Chip | 104117@4.86-5.1s | Observed | local |
| RC079 | Text input | Caret blinks 500 ms on, 500 ms off, hard switching | Focused field | 104117@6.37-12.4s | Observed | local |
| RC080 | Menu | "+" beside Outside agents opens a one-item menu "Add an outside agent"; choosing it goes to Connected agents (blank frame, then fade about 125 ms) | Click | 104117@15.87-16.03s | Observed | cloud |
| RC081 | Outside agent | Modal about 450 wide: "Agent Card address" (https://, hint about the agent-card.json path), "Who runs it" (optional), "How it signs you in", Cancel, "Add agent" disabled; fades in about 140-170 ms | Button | 104117@17.07-17.23s | Observed | cloud |
| RC082 | Outside agent | Sign-in options None, An API key, A bearer token, OAuth client credentials (menu fades about 100 ms); choosing "An API key" instantly adds a key field and a note that it is stored encrypted and never shown again; dialog grows | Dropdown | 104117@18.31-19.47s | Observed | cloud |

## 104336: invite member, new team, billing
Clicks: Invite (2.0), role menu (3.43), choose (4.34), close (4.51), Create team (5.43), close (6.56), Billing nav (7.68), anchor pills and scroll (8.58, 9.26).

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| RC083 | Workspace | Page: logo upload, name field, custom logo note, Teams ("New team", Create), People with role, Danger zone delete with typed confirmation note; anchor pills | Settings > Workspace | 104336@0s | Observed | cloud |
| RC084 | Invite | "Add team member" modal 400 wide: email field, Role (Member/Admin), explanation, Cancel, "Send invitation"; fades and scales from about 0.99, about 200 ms ease-out, scrim about 45% black | Invite | 104336@2.00-2.23s | Observed | cloud |
| RC085 | Invite | Role menu fades about 120 ms, closes instantly; dialog closes instantly | Click | 104336@3.43-3.55s, 4.34s, 4.51s | Observed | local |
| RC086 | New team | Right sheet 450 wide: "Name" field, "Create team" disabled at bottom right; fades and slides from about 10 pt right, about 220 ms ease-out; closes instantly | Create | 104336@5.43-5.65s, 6.56s | Observed | cloud |
| RC087 | Billing | Page structure: current plan card, credits by agent, storage usage bar, upgrade card with feature grid and comparison table, invoices (empty "No payments yet"); anchors Plan, Credits by agent, Usage, Upgrade, Invoices | Billing | 104336@7.68-10s | Observed | cloud |

## 104441: Plans and keys
Clicks: OpenCode row (1.25), scroll sheet (2.56, 2.82), "Add key" (4.33), close (6.32), "Set up" ChatGPT (7.27), Cancel (8.58), ChatGPT row (9.5), close (10.78), Claude row (12.2), close (13.16), Google row (14.25), close (15.0), Grok row (16.15).

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| RC088 | Plans | "Your plans": Claude, ChatGPT, local/free models (OpenCode, Ollama), Google AI, Grok, "Add an account"; "Set up" buttons and chevrons; "Check again"; "Your API keys" (gated, "Upgrade"); "On Agently"; "When your plan runs out" | Page | 104441@0s | Observed | local, cloud |
| RC089 | Plan sheet | Right sheet 450 wide fades and slides in from the right, about 190 ms ease-out (first visible offset 3.5 pt or more); closes instantly | Row click | 104441@1.25-1.45s, 6.32s | Observed | local |
| RC090 | Providers | Loading line "Checking providers..." then list: free models, Ollama ("On this Mac"), GitHub Copilot (Sign in), then "Add key" rows (OpenCode Zen and Go, OpenAI, Anthropic, Google Gemini, OpenRouter, xAI, Groq, DeepSeek, Mistral), LM Studio ("Not running"), Models, Agent browser, Disconnect | OpenCode sheet | 104441@1.3-5.4s | Observed | local |
| RC091 | Providers | "Add key" expands inline (instantly): password field "Paste the key", note that it stays in the app's own OpenCode on this Mac, "Get a key", Cancel, "Save key" disabled | Add key | 104441@4.33s | Observed | local |
| RC092 | Sign-in | "Set up" swaps to "Finish in your browser" + Cancel; Cancel restores | Set up | 104441@7.27s, 8.58s | Observed | cloud |
| RC093 | Engines | Sheet shows the local engine card: status (Ready / Signed out / Not set up), version, "tested copy checked against published checksum", Remove or "Install ... copy" with size, "Use another installation" / "Choose installation", account and "Sign in", Disconnect | Plan sheets | 104441@9.5-16.9s | Observed | mac |

## 104503: screenshot thumbnail opened over the app
macOS screenshot thumbnail expanding into a Quick Look style editor ("Done", player bar). System behaviour, not Agently (Inferred). Underneath, the Thinking row keeps running.

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| RC094 | Chat | Working state persists behind an OS overlay: "Thinking...", "Replying", Stop button, queue placeholder | Agent working | 104503@0-1.0s | Observed | local |

## 104516: Usage, agent settings, model search, permission, Plans and keys
Clicks: click to clear a text selection (2.05), Agent settings (6.51), Runs on (7.42), back (8.45), Model (9.42), Show all (10.51), search (12.47), close (13.20), sub-pages (14.12, 15.05, 15.98), permission menu (16.74), Plan row to Plans and keys (20.56), back to agents (21.95).

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| RC095 | Usage | Panel: large credit total "this week", 7-day letter chart with today marked, note on the window (UTC); "Where it went" (Chats, run count, credits); "Who paid" (own AI plan) | Usage | 104516@2.1s | Observed | local, cloud |
| RC096 | Agent face | Working agent's face blinks: eyes flatten over about 95 ms, stay shut about 70 ms, reopen about 120 ms; eyes also drift about 1-1.5 pt sideways just before | Idle during Thinking | 104516@3.92-4.37s | Observed | local |
| RC097 | Thinking | Shimmer passes of about 0.75-0.85 s; pass starts alternate 0.86 s and 1.73 s apart, repeating every 2.59 s (autocorrelation 0.97) | Working | 104516@1.9-9s | Observed | local |
| RC098 | Model dialog | Opens about 140 ms (fade + slight scale); "Show all" instant; typing filters the list instantly with a clear x; close instant | Model | 104516@9.43-9.56s, 12.47s, 13.20s | Observed | local |
| RC099 | Menu | Permission menu: fade + scale about 0.97, about 110 ms; check on current | Dropdown | 104516@16.74-16.86s | Observed | local |
| RC100 | Navigation | Plan row opens Settings > Plans and keys: one near-blank frame, fade about 110 ms; going back to the agent is the same | Click | 104516@20.56-20.68s, 21.95-22.09s | Observed | local |
| RC101 | Rail | Tooltip with section name ("Agents") on hover | Hover | 104516@22.6s | Observed | local |

## 104652: type a reply and send
Actions: composer filled (before 1.2), send (4.89).

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| RC102 | Composer | Placeholder "Message <agent>"; with text the send button is white | Typing | 104652@0-4.8s | Observed | local |
| RC103 | Send | Composer clears, user bubble appears and the thread jumps to the bottom within 2 frames (about 33 ms); no smooth scroll and no bubble entrance animation; Thinking row and Stop button on the next frame | Send | 104652@4.89-4.91s | Observed | local |
| RC104 | Composer | Placeholder switches to "Queue a message for when <agent> finishes" with caret kept | Working | 104652@4.91s | Observed | local |
| RC105 | Sidebar | Row status "Done" becomes "Starting on your Mac" about 590 ms after send (one frame); face changes from closed happy eyes to open eyes; relative time reads "now" then "1m" | Run starts | 104652@5.48s | Observed | local |
| RC106 | Status bar | "0 working" to "1 working" | Run starts | 104652@5.44-5.53s | Observed | local |

## Visual constants measured (from RC recordings)

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| RC107 | Colour | Main chat #181818; top bar, rail, sidebar #191715; composer #282828; agent bubble #222222; user bubble #292929; selected agent row #292728; active rail button #2c2a2b; lead card #211f1d; search field #242421; sheet #222222; modal scrim result about #0f0f0f; skeleton about #262626 | Dark "Graphite" look | 104013@15.4s, 104652@6.0s, 103451@5s | Observed | local |
| RC108 | Colour | Text: primary #f5f5f5, description #cacaca, secondary status #a19f9d, section label #898785, placeholder #979797, meta/date #808080 | Same | 104013@15.4s | Observed | local |
| RC109 | Type | Chat body 14 pt on 20 pt lines; identity title 18 pt semibold; agent name in list 14 pt, status 12 pt; section labels and meta 12 pt | Chat | 104013@15.4s | Observed (sizes estimated from line pitch and cap height) | local |
| RC110 | Layout | Composer 640x81, radius about 16; agent bubble 579 wide at cap; 3-line bubble 76 tall, about 12 pt padding; side sheets 450 or 576 wide with about 12 pt margin | Chat, sheets | 104013@15.4s, 104441@1.5s | Observed | local |

## Limits
- Uploads: documents up to 50 MB each; images up to 3.75 MB each (103451).
- How agents run: cloud concurrency 5, per Mac 3 shown as current values (103545).
- Agent dock size 60-160%, default 100% (103545). Notch width and height sliders shown at 100%.
- Model dialog shows 3 models before "Show all N" (103607, 104516).
- Privacy export is kept 7 days (short text on the Privacy page, 103545).

## Not established
- Streaming assistant text: no reply streams in any recording (only Thinking and finished bubbles), so token cadence, cursor and auto-scroll during streaming are unknown.
- Approval cards, error states, offline states, retry: none appear.
- Cmd K search, message editing, attachments, voice input: not exercised.
- Hover styling: no pointer is visible in the first 11 recordings; hover timings are only known where a tooltip or row highlight changed.
- Exit animations: every close seen was one frame; a sub-frame or very faint exit cannot be ruled out.
- Easing curves and nominal CSS durations: only sampled shapes, not source values.
- 103432: almost all text unreadable at 498x460.
- Light and other looks, narrow window sizes: not shown.

## Motion table

| Transition | Where | Start-end (s) | Duration (ms, +/-17) | What moves | Curve |
|---|---|---|---|---|---|
| Right panel open from closed | 103236 | 3.22-3.45 | 210 | content opacity; layout 1 frame | strong ease-out |
| Same, other panel | 103607 | 2.25-2.39 | 110-150 | opacity | ease-out |
| Panel close / panel switch | 103236, 103951 | 1.04, 4.24 | 1 frame | none | none |
| Strip indicator bar | 103236 | 4.24-4.35 | 110 | height 8 to 18 from centre, opacity; old highlight fades about 80 | ease-out |
| Tooltip in | 103236, 103416 | 3.14-3.20 | 50-80 | opacity, about 4 pt slide left | eased |
| Rail section switch | 103416 | 3.44-3.62 | 180 (includes about 30 blank) | opacity | ease-out |
| Rail section switch | 103517 | 4.99-5.13 | 130-150 (includes about 40 blank) | opacity | ease-out |
| Settings/agent cross-navigation | 104117, 104516 | 15.9-16.03, 20.56-20.68 | 110-125 | opacity after 1 blank frame | ease-out |
| Brain sidebar item, Settings nav, sub-pages | 103451, 103545, 103607 | - | 1 frame | none | none |
| Settings sticky title | 103545 | 2.92-3.06 | 150 (bg and pills 1 frame, pills jump 96 pt) | title and pill opacity | eased |
| Side sheet in (576) | 103451 | 4.38-4.58 | 200 | opacity, about 12 pt from right, scrim | ease-out |
| Side sheet in (450) | 104336, 104441 | 5.43-5.65, 1.25-1.45 | 190-220 | opacity, about 10-12 pt from right | ease-out |
| Modal: Add a source | 103451 | 12.63-12.83 | 210 | opacity, scale 0.98 to 1 | ease-out |
| Modal: model | 103607 / 104516 | 13.34-13.56 / 9.43-9.56 | 220 / 140 | opacity, scale about 0.98 | ease-out |
| Modal: new room | 104117 | 0.22-0.42 | 200 | opacity, scale about 0.99 | ease-out |
| Modal: invite | 104336 | 2.00-2.23 | 200-230 | opacity, scale about 0.99 | ease-out |
| Modal: job prompt | 104117 | 3.78-3.95 | 170-200 | opacity, rises about 4 pt | ease-out |
| Modal: outside agent | 104117 | 17.07-17.23 | 140-170 | opacity | ease-out |
| Menu in | 103517, 103607, 104013, 104117, 104336, 104516 | various | 100-140 | opacity, scale about 0.97 from trigger (or about 3 pt drop) | ease-out |
| Any close (menu, sheet, modal) | all | various | 1 frame | none | none |
| Segmented pill | 103451 | 5.54-5.63 | 100 | highlight cross-fade, no slide | eased |
| Button disabled to enabled | 104117 | 4.9-5.05 | about 150 | colour | eased |
| Skeleton | 103607, 103951, 104013 | - | stays 390-920; static | no shimmer | none |
| Thinking shimmer | 103236, 104516 | loop | pass 750-850; starts 860 or 1730 apart | 18 pt light band over about 55 pt text at about 80-90 pt/s, base about 155, peak about 245 luma | linear |
| Progress bar | 103416 | loop | 1600 period | 16 pt segment across 48 pt track | strong ease-in-out |
| Caret blink | 104117 | loop | 500 on / 500 off | hard toggle | step |
| Face blink | 104516 | 4.08-4.36 | about 290 (95 close, 70 shut, 120 open) | eye height; 1-1.5 pt gaze drift | eased |
| Message send and scroll | 104652 | 4.89-4.91 | 33 | jump | none |
| Scrolls in 103451/103517/103545 | - | - | 1-frame jumps (automation scrolling) | - | not evidence about the app |

## Differences from REFERENCE.md

Agree
- Browser closes between adjacent frames; reopens at 103236@3.220 with chat already recentred; panel luma ramp ends about 3.43-3.45.
- Computer (4.237) and Files (5.020) show new content at the first switch frame, no fade.
- Active strip mark grows to full 18 pt height in about 90-120 ms.
- Composer 640 wide (81-82 tall) with about 14-15 pt bottom gap; agent bubble cap 580 (579 measured); user bubble under the 460 cap (452).
- Right sheet 450 (P) and 576 (K) wide; Add a source dialog 768; model dialog about 386; new-room modal about 522x376; job prompt 582 shrinking 278 to 200; outside agent form 450; menu width 200.

Differ
- Colours read slightly darker or warmer here: main #181818 (ref #1a1a1a), chrome #191715 (ref #1b1a19), composer #282828 (ref #2e2e2e), bubble/cards #222222 (ref #202020). Small gaps may be decode error; the composer gap (6 levels) is worth checking.
- The eight "pending" loading states: they are static skeletons lasting roughly 0.4-0.9 s, not permanent states; cached panels skip them, and Drafts has two stages.
- REFERENCE says reference timing is unknown beyond V. It is measurable: see the motion table.

Missing from REFERENCE (add to Mercury checks)
- "Connecting browser..." state (RC006).
- Panel fade-in, tooltip motion, section cross-fade, and the rule that closes are instant.
- Sheet, modal and menu entrance values; segmented pill cross-fade.
- Thinking shimmer, sidebar "Replying" shimmer, progress bar motion, caret blink, face blink and gaze, Done-state happy eyes.
- Send behaviour and status sequence "Done" to "Starting on your Mac" to working counters.
- Settings sticky header behaviour; inline "Add key"; "Finish in your browser" state; side chat "Open as a page".

Not re-measured here: REFERENCE's home/Canvas grid, Settings column, Marketplace and People widths, floating dock chat, model search modal (L).
