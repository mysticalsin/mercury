# hover (reflexdesk 0.9.0, head b25bccc): inventory and Mercury embedding plan

Source: promptadvisers/hover. Unless a path starts otherwise, evidence is relative to `src-rust/src/`.
Labels: Observed = read in code; Documented = README/SECURITY text; Inferred = reasoned, not run.
Needs "cloud+mac" etc. means both. Nothing was run on macOS; no provider was called.

## 1. Feature inventory

| ID | Area | Behaviour (testable) | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| HV001 | IPC | One Tauri command `control(window,state,op,data)`; only windows widget/confirm/console/overlay are served | any other label is refused | shell.rs:1701 | Observed | local |
| HV002 | IPC | Core pushes everything to the UI as event `desk` {kind,payload} | UI listens, never polls for steps | shell.rs:537 | Observed | local |
| HV003 | IPC | research, studio, propose_code, memory, workspace, agent_verify hold a connection guard; settings cannot change mid-call; slow ops are interruptible by Stop | error instead of credential swap mid-task | shell.rs:1713 | Observed | local |
| HV004 | IPC | Errors returned to the UI are redacted of keys | failed op shows scrubbed text | shell.rs:1701-1750, guard.rs:76 | Observed | local |
| HV005 | Ops | `appearance` for confirm/overlay; confirm window may only call `card`, `review` | confirm window gets theme and pending card | shell.rs:974-991 | Observed | local |
| HV006 | Ops | `snapshot` returns full UI state; `smoke_ready` writes a readiness receipt (HOVER_SMOKE_FILE, isolated profile only) | UI boot | shell.rs:992,1019,2120 | Observed | local |
| HV007 | Ops | `move_widget`, `widget_size`, `resize_widget`, `focus_command`, `dismiss_intro` (widget) | drag, resize, focus, hide welcome | shell.rs:1019-1113 | Observed | local |
| HV008 | Ops | `permission{capture,accessibility,monitor,microphone}` opens the matching Privacy pane | button opens System Settings | shell.rs:1078, platform/macos.rs:427-440 | Observed | mac |
| HV009 | Ops | `reveal_app` shows the .app in Finder; `open_asset` opens a produced asset | button | shell.rs:1080-1112 | Observed | mac |
| HV010 | Chat | `conversation`, `chat_index`, `new_chat`, `switch_chat`, `clear_chat`: multiple persistent chats; new_chat refused during a voice call | chat menu | shell.rs:1113-1137 | Observed | local |
| HV011 | Chat | `open_chat_link` opens only public URLs up to 2048 chars | click link in reply | shell.rs:1138 | Observed | local |
| HV012 | Models | `select_model` from the floating picker changes one named field (vessel/model/voice); never accepts endpoint, key or access flag; Device only limits it to the local server | picker | shell.rs:1149, connections.rs:113-141 | Observed | local |
| HV013 | Ops | `enable_screen` turns on window reading; `ack` acknowledges a UI delivery | prompt button | shell.rs:1163-1184 | Observed | local |
| HV014 | Ops | `show{widget,console; tab, panel}`, `hide` | opens/hides a surface at a tab | shell.rs:1185-1204 | Observed | local |
| HV015 | Ops | `stop`, `resume`, `mode` | stop button, resume paused run, mode menu | shell.rs:1205-1215 | Observed | local |
| HV016 | Ops | `run{id,goal}`: the one entry for typed requests; also handles "change voice" requests | composer Return | shell.rs:1216 | Observed | local |
| HV017 | Ops | Voice ops: `voice_open/close/offer/stream/input/tool`, `voice_mute`, `voice_interrupt`, `voice_workspace`, `voice_minimize`, `voice_meter`, `voice_transcript`, `voice_toggle`, `change_fish_voice`, `set_fish_voice`, `direct_permission/start/pull` (mac); each restricted to widget or console | call controls | shell.rs:1217-1468 | Observed | cloud |
| HV018 | Ops | Console only: `ui_ack`, `history`, `clear`, `prefs`, `key`, `local_key`, `reload_keys`, `auth_status`, `login`, `login_state`, `login_control`, `setup_guide`, `list_models`, `test_provider` | Connections tab | shell.rs:1469-1475, connections.rs:142-300 | Observed | local/cloud |
| HV019 | Ops | Console only: `list_voices`, `list_fish_voices`, `preview_voice`, `cancel_preview`, `agent_setup`, `agent_verify` | voice tab | shell.rs:1476-1532 | Observed | cloud |
| HV020 | Ops | Console only: `research{query,mode,limit=5,columns}`, `memory{save,query}`, `workflows`, `forget{id}`, `propose_code`, `studio{prompt,ratio,size,reference}` | tabs | shell.rs:1533-1578 | Observed | local/cloud |
| HV021 | Ops | Console only: `datasets`, `forget_datasets`, `export` (jsonl, png <50M base64, patch/txt <=150000, csv/tsv/json/ndjson of a dataset) into ~/Downloads/Hover | export buttons write a new timestamped file | shell.rs:1579-1619 | Observed | local |
| HV022 | Ops | Console only: `workspace{mail,calendar,draft+confirmed}`, `client_command`, `phone{start,stop,status,show}`, `bridge{enabled,access{desktop,research}}`, `quit` | Connections/Workspace | shell.rs:1620-1700 | Observed | local/cloud |
| HV023 | Window | Console 1220x806 (min 940x660), starts hidden | tray "Open console" | shell.rs:1754-1826 | Observed | local |
| HV024 | Window | Floating bar/widget: states compact 100-332x72, compose 424x52-208, rest 254x42, pebble 44x44, welcome 472x130, controls 472x232, setup 472x204, expanded 472x368; saved width 316-640 | shortcut; position persists | shell.rs:260,1754; widget-position.json | Observed | local |
| HV025 | Window | Overlay 100x82, click-through: step-numbered reticle on the target plus caption; retires after 850ms (review 46s, blocked/preview 4.7s, label 3.5s) | during desktop steps | shell.rs:605-800 | Observed | mac |
| HV026 | Window | Confirm 424x226: the approval card (what, where, reason, Cancel focused, "Approve once") | sensitive action | shell.rs:1754; public/app.js:600-615; README "Safety" | Observed | local |
| HV027 | Window | All four are frameless, transparent, always-on-top, on all Spaces, content-protected unless HOVER_ALLOW_CAPTURE; navigation limited to app origin | not visible in screen recordings | shell.rs:1754-1826 | Observed | mac |
| HV028 | Window | Temporary private "catalog-*" webview for a Best Buy search; denies permissions, downloads, new windows; may stay open on the chosen product | shopping request | engine/retail/browser.rs | Observed | cloud |
| HV029 | Console | Tabs session, voice, research, studio, memory, workspace, code, connections (execution/voice, permissions, keys, integrations) | tab arrows work in Connections | public/layout.js, public/connections.js; controls.rs:28 | Observed | local |
| HV030 | Shell | Global shortcut mac Alt+Space, fallback Alt+Shift+Space; else Ctrl+Alt+Space; HOVER_SHORTCUT override; none on Wayland | toggles bar | shell.rs:1853 | Observed | local |
| HV031 | Shell | Tray: Open console, Show controls, Stop current task, Quit; left click toggles; Dock reopen toggles bar or console | menu bar | shell.rs:2040-2070,2222 | Observed | mac |
| HV032 | Shell | Single instance; second launch with --toggle/--console acts on the first; isolated profile uses instance.lock | relaunch | shell.rs:2125-2160 | Observed | local |
| HV033 | Shell | Closing confirm or widget stops the task and ends the call; closing any hover window hides it; closing console mid-voice brings the bar back | close button | shell.rs:2170-2208 | Observed | local |
| HV034 | UI keys | Escape cancels confirm; hold Space/Enter = push-to-talk; typing focuses composer | keyboard | public/app.js, public/hold-to-talk.js | Observed | local |
| HV035 | Theme | system/light/dark/omarchy, applied to all windows with contrast checks | Appearance setting | theme.rs:301,465; shell.rs:764 | Observed | local |
| HV036 | CLI | `reflexdesk doctor`, `--version`, `mcp` (stdio proxy) | terminal | main.rs, doctor.rs:44 | Observed | local |
| HV037 | Providers | Execution models: Codex CLI, Claude CLI, OpenAI, Anthropic, Gemini (default), Carbon, OpenAI/Anthropic-compatible (OpenRouter), Local (Ollama/LM Studio) | model setting | settings.rs:96; providers.rs | Observed | cloud |
| HV038 | Providers | Compatible/local protocols: chat, responses, messages, ollama; JSON-mode toggle per endpoint | Connections | settings.rs:96-200 | Observed | cloud |
| HV039 | Providers | Codex presets standard, astra_fast, sol_ultrafast; custom model ids | picker | providers.rs preset_tests; connections.rs:126-132 | Observed | cloud |
| HV040 | Providers | CLIs run with a cleared environment (allowlist, validated proxy vars), tools and file access off | subscription use without API key | providers.rs:152; README "Models" | Observed | local |
| HV041 | Accounts | Sign-in/out, status, model list and setup guide for codex, claude, gws; login URLs restricted to vendor hosts; cancel/reopen; isolated account profiles | Connections buttons | accounts.rs:250-660 | Observed | cloud |
| HV042 | Voice | Fish Audio Live 3 agent (WebRTC/LiveKit), private agent created from the app, recording off; verify and auto-adopt | Voice tab | fish.rs:33; shell.rs:1502-1532 | Observed | cloud |
| HV043 | Voice | Fish Realtime (`realtime-1-mini` websocket + TTS) | speech = FishRealtime | voice/realtime.rs:8 | Observed | cloud |
| HV044 | Voice | Gemini Live 1 and Gemini 4 Live, half duplex; Space interrupts | speech setting | voice.rs:286-290 | Observed | cloud |
| HV045 | Voice | Gemini Live Duplex 1 (WebRTC), full duplex; blocks new actions after release | speech setting | voice/duplex.rs:35; README | Observed | cloud |
| HV046 | Voice | Voice catalogue and audition for Gemini and Fish voices; "change voice to X" by speech or text | picker | voice/catalog.rs:80; shell.rs:817-860 | Observed | cloud |
| HV047 | Voice | Text-only mode | speech = Text | settings.rs:109 | Observed | local |
| HV048 | Voice | Local mic test (max 8s, never opens a provider) and device choice; missing saved mic means start muted | "Test mic" | public/mic-check.js; SECURITY.md 6 | Observed | local |
| HV049 | Voice | Start muted; hold-to-talk; mutes on focus loss or after 30s | bar button | public/hold-to-talk.js; README | Documented | cloud |
| HV050 | Voice | Direct input: native mic capture feeding the call | `direct_mic` | voice/direct.rs:8-70 | Observed | mac |
| HV051 | Voice | Meters, live transcript, activity receipts for tools and workflows | voice workspace | public/voice-receipts.js, soundfield.js | Observed | local |
| HV052 | Voice | Idle 300s / total 1800s caps, ping 25s, write timeout 5s, teardown if webview heartbeat stops | call ends itself | voice.rs; SECURITY.md 6 | Observed | cloud |
| HV053 | Voice tools | run_desktop_task, research_with_firecrawl, inspect_screen, recall_memory, save_memory, pause_or_stop_agent (input <=1600); Gemini adds generate_image, control_app_ui, control_studio | model tool calls | tools.rs:12-25 | Observed | cloud |
| HV054 | Routing | Exact local phrases handled without a model: stop words, memory save/recall, "label X", volume/dark mode, scroll, reload, back, forward, new tab, escape, tab names | instant result | engine.rs:47,71,118; controls.rs:54,116 | Observed | local |
| HV055 | Routing | Ordered preview routes (voice switch, research, close tab, workflow, stop, codex thread, X research, Grok, open links, displays, memory, system, window, shortcut, screen question, open app/site, studio, click sequence, code, answer, model) | each request takes one lane | engine/preview.rs:44+ | Observed | local |
| HV056 | Routing | Gemini Decision 2: one call for intent (28 intents) and click choice/risk/injection/verify/clarity; off with Device only, no key or setting | faster clicks, receipts in UI | decision.rs:13,61,132,285 | Observed | cloud |
| HV057 | Agent | Up to 12 turns of observe/plan/act/verify; 35s per planner call; exact-button "then" sequences planned once (<=10 steps) | multi-step task | engine/agent.rs:297-360 | Observed | mac |
| HV058 | Desktop | Read active window: AX tree, OCR (Vision), optional JPEG (ScreenCaptureKit); max 240 targets | observation | platform/macos.rs; model.rs MAX_TARGETS | Observed | mac |
| HV059 | Desktop | Gestures: click, double click, scroll, type (with submit), drag, shortcut, Enter, open URL, open app | agent actions | model.rs:625 | Observed | mac |
| HV060 | Desktop | Verifies the effect afterwards; says "unverified" rather than claiming success | step status | engine.rs:3480-3560; README | Observed | mac |
| HV061 | Desktop | Type literal text into an empty TextEdit document, text checked before and after | "Type X" with TextEdit front | engine/agent.rs (textedit_literal); README | Observed | mac |
| HV062 | Desktop | Open apps and sites from an index of /Applications and ~/Applications | "Open Notes" | navigation.rs:160; engine/launch.rs | Observed | mac |
| HV063 | Desktop | Window actions left, right, maximize, center, minimize, move to display | "tile left" | platform/macos.rs:848 | Observed | mac |
| HV064 | Desktop | System: mute, unmute, volume +-12 or 0-100, dark, light, toggle | voice/text command | platform/macos.rs:61 and system_command | Observed | mac |
| HV065 | Desktop | Multi-display targeting and screen questions per display; native source picker with "source correction" | "on the left screen ..." | engine/displays.rs:73; shell.rs:547 | Observed | mac |
| HV066 | Desktop | Tab batches: open N posts/headlines/links in tabs or windows (skool, reddit, hacker news, linkedin, substack, medium) | "open the top 5 ..." | engine/post_tabs.rs:66 | Observed | mac |
| HV067 | Desktop | Open the links just listed; close only the tabs Hover opened | follow-up commands | engine/preview.rs; engine/post_tabs.rs:990-1140 | Observed | mac |
| HV068 | Desktop | Close one Chrome tab by exact title (2..256 tabs, English "Close"), verifies others survive | "Close the X tab" | engine/chrome.rs:91; README | Observed | mac |
| HV069 | Desktop | Start a new Codex thread and open it | "codex thread ..." (135s timeout) | engine/codex_thread.rs:10 | Observed | mac |
| HV070 | Web | X research via signed-in browser and Grok | "ask grok ..." | engine/grok.rs:58; engine/discovery.rs:8 | Observed | mac+cloud |
| HV071 | Web | Best Buy Canada comparison and Amazon public-page comparison (11 country domains, 5MB page cap) | shopping request shows cards | engine/retail.rs:14; engine/shopping.rs:19,70 | Observed | cloud |
| HV072 | Web | YouTube public search / latest video | "latest video from X" | engine.rs:840-845; youtube.rs:28 | Observed | cloud |
| HV073 | Research | Firecrawl search/scrape/extract/dataset, limit up to 20 in core, typed table, last 5 datasets kept | Research tab, export | firecrawl.rs:17,164,509 | Observed | cloud |
| HV074 | Research | Only public URLs: no IP, custom port, userinfo, private suffixes or token query params | refusal message | firecrawl.rs:78 | Observed | local |
| HV075 | Studio | Image generation (ratios 16:9, 9:16, 1:1, 4:5; 1K/4K) with optional reference image | Studio tab | providers.rs:843; controls.rs:226 | Observed | cloud |
| HV076 | Studio | Edits: warmer/cooler/brighter/darker, colour grade (+-75), draw circle, drop pin, add text <=100, compare, undo, load/prepare image | typed or spoken | controls.rs:17; public/studio.js | Observed | local |
| HV077 | Code | Propose a code change as a reviewable patch (not applied), exportable | Code tab | shell.rs:1553; public/coding.js | Observed | cloud |
| HV078 | Workspace | Gmail search (max 5), Calendar (7 days, 20), create draft after confirmation with read-back; never sends | Workspace tab | shell.rs:1620; providers.rs (gws) | Observed | cloud |
| HV079 | Safety | Modes DryRun, Guide, Background, Safety ("Drive"), YOLO; origins Local, Voice, Mcp | mode menu | model.rs:316,334 | Observed | local |
| HV080 | Safety | Always blocked: password managers/keychain windows and protected fields, private-browsing windows (shield on by default) | "blocked" | guard.rs:47,330; SECURITY.md 1 | Observed | mac |
| HV081 | Safety | Block on injection score >=0.45 or failed previous step <0.5; escalate on confidence <0.70 or low clarity | "blocked"/escalation | guard.rs:282,330; decision.rs:13 | Observed | local |
| HV082 | Safety | Card required for external effect >=0.35, sensitive app, risk words, MCP origin, partial scan, Enter, Type, fallback model; YOLO skips only for local/voice | confirm window | guard.rs:330-470 | Observed | local |
| HV083 | Safety | Optional "skip routine approvals in YOLO" for MCP clients (off by default) | `client_yolo` | settings.rs:262; guard.rs:330 | Observed | local |
| HV084 | Safety | Approval is single-use and expires in 45s; window and target re-checked before input | stale -> refused | guard.rs:480; SECURITY.md | Observed | mac |
| HV085 | Safety | Physical mouse/keyboard input pauses; Escape twice within 480ms emergency-stops, ends calls, revokes phone | "Paused"/stopped | platform/macos.rs:445-600; SECURITY.md 2 | Observed | mac |
| HV086 | Safety | Keys, emails and secrets redacted from logs, exports, prompts and display | masked text | guard.rs:76 | Observed | local |
| HV087 | Safety | Corrupt settings -> recovery: Device only, text, no screen; original backed up | settings-recovery-*.json | settings.rs:912-940 | Observed | local |
| HV088 | Guard ext | MV3 "Hover Browser Guard" 0.1.3 scans text, comments, alt/title/aria, shadow roots (<=2,000,000 chars), rescans on mutation and every 30s | popup: paste port:secret, "Watching this page" | browser-guard/watch.js, manifest.json | Observed | local |
| HV089 | Guard ext | On a hit posts to /guard and Hover stops desktop control (90s alert) | "Stopped control..." | bridge.rs:105; engine.rs web_block; popup.js | Observed | local |
| HV090 | Bridge | MCP over loopback HTTP POST /mcp: random port, bearer, rejects Origin, exact Host, JSON only, 32000-byte body | Start bridge | bridge.rs:40-104,126 | Observed | local |
| HV091 | Bridge | Tools status, stop, run_desktop_task (on by default), research_with_firecrawl (off by default; 96000-byte result) | external agent calls | mcp.rs:115 | Observed | local |
| HV092 | Bridge | Protocol versions 2026-07-28, 2025-11-25, 2025-06-18, 2025-03-26, 2024-11-05; stdio proxy (180s) | `reflexdesk mcp` | mcp.rs:20; bridge.rs:207 | Observed | local |
| HV093 | Bridge | Copyable client configs: desktop JSON, Codex TOML, VS Code JSON, Antigravity command, executable path | Connections | public/client-config.js | Observed | local |
| HV094 | Phone | Loopback page + POST /api: pair/status/click/stop/disconnect; one phone; code 5min/5 tries; session 30min; heartbeat 30s; 60 requests; label <=80 | "Pair phone" | phone.rs:25,99,326 | Observed | local |
| HV095 | Phone | Remote use only through Tailscale Serve (*.ts.net:8743 with tailscale-user-login); phone never sees screen or approves | physical desktop review | phone.rs:99-135; README | Observed | cloud |
| HV096 | Memory | Explicit "remember/recall" facts (<=4096 bytes), FTS5 search, secrets and injections refused; forget by id | Memory tab | store.rs:118; engine.rs:71 | Observed | local |
| HV097 | Memory | Optional semantic recall with gemini-embedding-2 (scans newest 10000) | `embedding` toggle | providers.rs:839 | Observed | cloud |
| HV098 | Learning | After the same task succeeds twice, offers to save; "save this workflow as X", "list workflows", "use workflow X"; <=24 steps, literals redacted; hint only, never approves | suggestion and Memory tab | workflow.rs; store.rs (workflow_repetitions); README "Saved workflows" | Observed | local |
| HV099 | History | Action journal, usage records, actions.jsonl rotated at 8MB; history/clear | Session tab | store.rs:118,297-325 | Observed | local |
| HV100 | Trace | Per-request timing/model receipts ("asked once, N ms") | step detail | trace.rs:29; README | Observed | local |
| HV101 | Settings | Provider/model/voice: vessel, voice, codex_model, codex_preset, claude_model, openai_model, anthropic_model, local_url/model/protocol/json, compatible_*, agent_id, fish_voice, gemini_voice, gemini_locale, duplex_voice | Connections | settings.rs:262 | Observed | local |
| HV102 | Settings | Privacy/control: local_only, reflex, screen (off), incognito_shield, pixels, thumbnails, client_yolo, control_mode, embedding, workspace, claude_use_token, codex_profile, claude_profile | toggles | settings.rs:262 | Observed | local |
| HV103 | Settings | UI: mic, direct_mic, start_muted, onboarded, display_name (<=32), timezone, budget (0..10000), theme | toggles | settings.rs:262 | Observed | local |
| HV104 | Secrets | Keys in macOS Keychain (service app.reflexdesk.desktop) or Windows Credential Manager; compatible/local keys bound to sha256 of base URL; Linux has none | save key | settings.rs:485-560 | Observed | mac |
| HV105 | Secrets | Also reads keys from environment and ~/.env (HOVER_ENV_FILE in isolated profile) | reload_keys | settings.rs:590-700 | Observed | local |
| HV106 | Secrets | Key test must succeed (no redirect) before a compatible/local key is bound | test/forget | connections.rs:166-215; tests/local_credentials.rs | Observed | local |
| HV107 | Profile | HOVER_DATA_DIR isolated profile: no Keychain, no ~/.env, own lock | dev/testing | settings.rs:590-610 | Observed | local |
| HV108 | Platform | Capabilities table hides what the OS lacks (mac all; Windows no tab batches/displays/window/system/Grok; Linux control opt-in HOVER_HYPRLAND_CONTROL=1) | UI adapts | platform/mod.rs:37-140 | Observed | local |

Automations/scheduling: none found (see "Not established").

## Limits
- Turns 12; plan steps <=10; workflow steps <=24; targets 240; goal <=4096 chars; request id <=100; 256 recent ids deduped.
- Approval 45s; UI delivery ack 45s; decision 10s (intent 2.2s, suggest 1.8s); planner 35s; settle 150ms; emergency Escape window 480ms.
- HTTP: no redirects, connect 7s, total 55s, 32MB reply; images 150s; Firecrawl 85s; decision reply 4MB.
- Chat keeps 4 turns (800/1600 chars); memory fact 4096 bytes; datasets 5 kept, <=10000 rows, 64 columns, 4MB.
- settings.json <=8192 bytes. Bridge body 32000 bytes; stdio 32/36 pending, 180s.

## Storage and formats
Data dir `~/Library/Application Support/ReflexDesk` (dirs::data_local_dir()/ReflexDesk):
settings.json; workspace.sqlite (WAL, schema v3: facts+embedding F32 blob, FTS5 "terms", journal, usage, conversation, chats, active_chat, workflows, workflow_repetitions);
actions.jsonl + previous.jsonl; bridge.json {port,token} (temp file, 0600, removed on drop); widget-position.json; instance.lock; accounts/{codex,claude,gws}/...; Codex/.
Exports in ~/Downloads/Hover/. Keychain service app.reflexdesk.desktop. Temp files for gws draft body and provider image.

## Network hosts
generativelanguage.googleapis.com (REST + wss live/interactions); api.fish.audio (https/wss) and *.livekit.cloud; api.firecrawl.dev/v2; api.openai.com/v1, api.anthropic.com/v1 (endpoint.rs:42,49); openrouter.ai/api/v1; 127.0.0.1:11434/1234/8317 (local servers; 8317 proxy may forward off-device per README); user-set compatible URL; bestbuy.ca, amazon.*, youtube.com, x.com; vendor CLIs' own hosts (auth.openai.com, chatgpt.com, claude, accounts.google.com). Startup HEAD pre-warm to Google/Firecrawl/Fish unless Device only. No telemetry endpoint found.

## Permissions
Accessibility, Input Monitoring (ListenEvent), Screen Recording, Microphone, Apple Events (dark/light). Info.plist: NSMicrophoneUsageDescription, NSScreenCaptureUsageDescription, NSAppleEventsUsageDescription. Entitlements (scripts/release.entitlements): device.audio-input, automation.apple-events. Capability file: windows console/widget/overlay/confirm; core:event:allow-listen, allow-unlisten, core:window:allow-start-dragging.

## 2. Architecture

- Size: 40,433 lines Rust in src, 8,361 in tests, 2,583 Objective-C/header. Largest: engine.rs 3964, shell.rs 2272, voice.rs 1851, platform/linux/mod.rs 1672, voice/realtime.rs 1492, engine/post_tabs.rs 1354, settings.rs 1333, providers.rs 1141, platform/linux/atspi.rs 1129, platform/macos.rs 1177, engine/agent.rs 1124, accounts.rs 1031; native/desktop.m 2447.
- Modules: engine (routing, agent loop, web skills), guard/model (policy, types), decision, platform (DesktopDriver trait; mac/windows/linux), providers/settings/connections/accounts, voice/fish/tools, bridge/mcp/phone, store/workflow/trace/workspace, controls/navigation/utterance, firecrawl/youtube, theme, doctor, shell (feature `desktop`).
- Features: default=["desktop"]; desktop = tauri 2 (macos-private-api, image-png, tray-icon), tauri-plugin-global-shortcut 2, tauri-plugin-single-instance 2, tauri-build 2; custom-protocol. Behind `desktop`: shell, engine/retail catalog webview (Runtime.catalog, attach_catalog), phone page router (include_bytes of built assets), voice/direct (mac), linux widget, the reflexdesk bin.
- NOT behind `desktop`: platform/macos.rs and the Objective-C compile in build.rs (runs on every macOS build).
- Locked versions (hover / Mercury root): rusqlite 0.44.0 / 0.37.0 (CONFLICT, libsqlite3-sys 0.41.0 / 0.35.0); tokio 1.54.2 same; axum 0.8.9 same; reqwest 0.12.28 same (hover also pulls 0.13.5); tokio-tungstenite 0.26.2 / 0.29.0 (two copies, harmless); dirs 6.0.0 + 7.0.0; base64 0.22.1 same; uuid 1.29.3 same; flate2 1.1.11 same; cc 1.14.0 same. Mercury desktop lock: tauri 2.13.1, tauri-build 2.8.1, wry 0.58.2, tao 0.38.0 (same as hover). Others: image 0.25.10, dom_query 0.30.0, time 0.3.55, sha2 0.10.9, security-framework 3.7.0 (mac), windows 0.62.2, zbus 5.19.0.
- MSRV: rust-version 1.95 (Mercury's toolchain here 1.97; Mercury edition 2024, hover 2021, mixing is fine).
- unsafe/FFI: platform/macos.rs (~55 occurrences), windows.rs (~39), shell.rs (8: rd_move_widget, rd_dock_control, rd_source_display_picker, rd_widget_layout, rd_track_widget, rd_track_overlay, rd_widget_active), voice/direct.rs (hv_direct_*), guard.rs (rd_set_incognito_shield), accounts.rs (rd_login_browser; ShellExecuteW), settings.rs (Windows Credential), main.rs (AttachConsole). About 50 distinct rd_/hv_ symbols.
- Build: Xcode command line tools (`xcrun`, clang, -fobjc-arc, min macOS 14.0), links clang_rt.osx and AppKit, CoreGraphics, QuartzCore, Foundation, ApplicationServices, Vision, ImageIO, ScreenCaptureKit, CoreMedia, CoreVideo, VideoToolbox, AVFoundation, CoreAudio, AudioToolbox. No Swift.
- Front end: esbuild via scripts/build.mjs (Node at build time only) writes dist/ and phone-dist/.
- Global state: statics for incognito shield, permission cache, AX scan lock, takeover monitor, app index, auth/executable/env caches, verified Fish agents, overlay id, display picker AppHandle, profile locks, loopback HTTP client. Process-wide, so one Runtime per process.
- Threads: tauri async runtime + many tokio spawn_blocking calls for native work; mac "physical-input" listener thread and permission threads; shell permission watcher thread (every 1600ms).

## 3. Embedding plan

### 3.1 Proven (Linux, scratch copy rea/embed-test)
Crate copied to crates/hover-core (Cargo.toml, build.rs, src, tests, native, examples, icons, capabilities, tauri.conf.json, Info.plist, LICENSE).
1. Add "crates/hover-core" to root members. `cargo check --workspace` FAILS: two `links="sqlite3"` crates (rusqlite 0.44 vs 0.37).
2. Set workspace `rusqlite = "0.44"`. No Mercury source change needed. Next failure: gdk-3.0 missing, because hover's default feature `desktop` pulls Tauri (a Linux system-library problem, would also hit Mercury's ubuntu CI).
3. Set hover-core `default = []`; removed its [profile.*] blocks (only silences a "non root package" warning; move release settings to the root if wanted). `cargo check --workspace` PASSES.
4. `cargo test` then fails on include_str!("../../public/theme.css") and app.css in theme.rs tests (lines 721, 749-750). Copied hover/public to crates/public. In the real move use a proper path, e.g. crates/hover-core/public and edit the three paths.
Result: `cargo test --workspace` passes. hover crate: 178 (2 ignored) + 53 (1 ignored) + 1 + 5 + 1 (filtered run, 119 filtered out) + 116 (4 ignored) + 3 = 357 passed; Mercury crates 13+2+1+19 = 35 passed. `cargo clippy -p reflexdesk --all-targets` and `cargo fmt -p reflexdesk --check` clean. Clippy does report style warnings in Mercury's own crates (its CI uses -D warnings; I did not run clippy on the untouched original).
Alternative also proven: leave Mercury on 0.37 and lower only hover-core's rusqlite to 0.37: check passes and the same hover tests pass, no hover source change. Recommendation: bump Mercury to 0.44 (one newer bundled SQLite); fall back to 0.37 if anything on Mac objects.
Cargo.lock grows from 257 to 564 packages (optional Tauri deps are locked even when off). In apps/desktop/src-tauri, adding hover-core with features desktop,custom-protocol RESOLVES (cargo metadata, same tauri 2.13.1) with rusqlite 0.44; it was NOT compiled.

### 3.2 Crates
- Step A (as proven): whole crate as crates/hover-core, `default=[]`, package name kept at first so tests' `use reflexdesk::` still compile. Keeps every feature.
- Step B (to satisfy rule "native code in one crate"): create crates/macos-bridge (does not exist yet): move native/*.m, system-plane.h, the build.rs native part, platform/macos.rs FFI, voice/direct.rs FFI, the shell.rs window functions, rd_set_incognito_shield, rd_login_browser; export safe wrappers. platform types (DesktopDriver) stay in hover-core or a small hover-types crate to avoid a cycle. Windows FFI: move to a sibling windows-bridge or drop only if the owner agrees Mercury is mac-only (that would drop features). Then add #![forbid(unsafe_code)] to hover-core.
- shell.rs: move to apps/desktop/src-tauri (or keep in hover-core behind `desktop`).

### 3.3 Tauri shell
- Do not call shell::run() (it owns the Builder). Split into: pub setup(app) (= startup), pub control command, pub on_window_event, pub on_run_event, plugin registration. Register `generate_handler![control]` in Mercury's main.rs (Mercury registers no commands today, so no clash). Keeping it an app command avoids renaming every invoke to plugin:hover|control.
- MUST filter hover's on_window_event by label {console,widget,overlay,confirm}: as written it prevents close and hides every window except catalog-*, so Mercury's "main" would stop closing. Reopen (Dock click) handler also needs to decide between Mercury main and hover bar.
- single-instance plugin first; global-shortcut plugin. Alt+Space may clash with other launchers and Mercury's planned Cmd+Shift+Space is free of it.
- Cargo (src-tauri): tauri features ["macos-private-api","image-png","tray-icon"]; tauri.conf app.macOSPrivateApi=true (rules out Mac App Store). Its Cargo.lock is separate and needs the same rusqlite.
- Capabilities: add capabilities/hover.json (windows console, widget, overlay, confirm; the three permissions). Keep Mercury's default.json for "main".
- Assets: one frontendDist. Emit hover UI into apps/desktop/dist/hover/ and change the window URL to hover/index.html?surface=…; phone-dist stays for include_bytes! (phone.rs:275-315 expects ../../phone-dist and ../../dist relative to src; fix paths). Run its esbuild step from pnpm before vite build.
- Info.plist + entitlements: merge the three usage strings, audio-input and apple-events; minimumSystemVersion 14.0.
- CSP is app-wide: merge connect-src (ipc:, http://ipc.localhost, https/wss *.livekit.cloud, *.fish.audio), media-src/img-src blob:, worker-src blob:, script-src 'self', object/frame none; keep Mercury's loopback entries. Merged CSP widens "main" too.
- Identity: identifier becomes dev.rain.mercury, so TCC grants and Keychain items of an existing Hover install do not carry over; migrate or ask to re-grant.
- `reflexdesk mcp|doctor|--version` need a home: add subcommands to Mercury's `local-brain` binary or keep a small bin; client-config.js writes the executable path.

### 3.4 Exposing `control` inside Mercury
Keep the four hover windows unchanged (they call invoke('control') and listen 'desk'). For Mercury's React "main" window: open the hover console from a button (`show{console}`), or add "main" to the label check with console rights plus event permissions. Do not expose `control` over Mercury's HTTP server: it includes approve paths, key saving and desktop input.

### 3.5 Rule conflicts (AGENTS.md) and fixes
1. Pure Rust core: Objective-C compiled by the core crate. Fix: macos-bridge (3.2). No Electron, no Node sidecar, no Python helper at run time. Node is build-time (esbuild) and test-only (accounts.rs:919 fixture); scripts/*.py are release helpers, do not carry them. Hover does shell out to codex/claude/gws/osascript/open (codex/claude may themselves be Node programs): owner decision whether that counts.
2. forbid(unsafe_code): violated (guard, settings, accounts, direct, platform). Fix: 3.2.
3. Rule 1 CORS: no CORS layer anywhere (good). Phone checks Origin itself.
4. Rule 2 Host 403: bridge wrong Host/bearer returns 401 not 403 (bridge.rs:78-104); phone accepts a *.ts.net:8743 Host/Origin via Tailscale, not loopback. Fix: return 403 for host; phone needs an explicit written exception or stays off by default.
5. Rule 3 headers: bridge sends none of the three; phone lacks X-Frame-Options (has CSP frame-ancestors none, nosniff, no-referrer). Fix: add a middleware to both (bridge and phone tests will need no change in behaviour).
6. Rule 4 secrets: reads ~/.env and env vars; bridge.json holds a bearer token in a 0600 file; Keychain service differs; no ring fallback; Linux has no vault. Fix: Keychain service dev.rain.mercury with Mercury keychain.rs, disable ~/.env read (import once, then ask), decide whether a session token file is acceptable (stdio proxy needs it) or move it to Keychain. Note Mercury's own fallback stores its vault key in a file.
7. Rule 6 SSRF: settings api_base only checks literal IPs and names, no DNS resolution (settings.rs:132; SECURITY.md 4 says resolution is left to TLS client); firecrawl::public_url same (the fetch happens at Firecrawl). Redirects are off. Fix: route compatible URLs, shopping, youtube fetches through Mercury's validate_outbound_url_ssrf (security.rs:156) and pin the resolved address.
8. Rule 7 on_device_only: hover defaults to cloud (Gemini, Fish) and knows nothing of Mercury's privacy.model_mode (default on_device_only). Fix: force prefs.local_only and Text voice whenever Mercury is on_device_only, enforced in Rust in settings load and connections save; also block voice, Decision 2, embeddings, studio, research, Codex/Claude CLIs, and do not treat the 127.0.0.1:8317 proxy as on-device. Test each.
9. Rule 8 append-only MCP: run_desktop_task lets an external client drive any app, so it could edit or delete notes via the UI. Fix: keep client_yolo forced off, default client desktop access off, and block destructive verbs in Mercury/Notes for MCP origin.
10. Rule 5 locked notes: desktop.m excludes windows of its own pid (lines 32-38, 197, 261), so embedded hover should not read Mercury's own windows (Inferred; this also means "ask about Mercury's screen" will not work). Verify on Mac, including the display capture path. Apple Notes app windows are NOT protected by this.
11. Rule 10 quarantine: hover has its own injection regex; also run workspace-core defense.rs on screen text, research results and gws mail before prompts.
12. "Single narrow cloud contract": direct calls to Google, Fish, OpenAI, Anthropic, OpenRouter, Firecrawl, stores. The rule is about Rain Enterprise only if read narrowly; get the owner's confirmation. Zero telemetry: none seen.
13. Rule 12: add hover's UI tests (scripts/*.test.mjs) to the pnpm gate.
14. "Zero fake features: every button has an automated test": Mac-only actions have no Linux CI test. Add a macOS CI job.

### 3.6 Naming
Product "Hover" in window titles, tray, UI strings, brand.svg, icons, Browser Guard name, Fish agent "ReflexDesk Private"; code name reflexdesk/ReflexDesk in crate, data folder, Keychain service, header x-reflexdesk-channel, REFLEXDESK_* and HOVER_* env vars; JS global __hoverReadStore. Rename UI to Mercury; keep protocol/env names in step A; migrate data dir and Keychain items once. Changing the Fish agent name breaks auto-adoption of an existing agent (Inferred). Browser Guard must show the new name; its version check text says "Hover 0.9.0".

### 3.7 Tests
Carry tests/ whole (boundaries, decision_trace, loop + loop/*, transports, local_credentials, interop, fixtures) plus unit tests: 357 in the no-default-features run. The 2 shell profile_tests and other desktop-gated tests need the desktop build on Mac. scripts/*.test.mjs and audit/mcp-sdk scripts need hover's npm deps (not run here). Ignored tests (7) are ignored in the original too.

## Licence and notices
- hover: MIT, "Copyright (c) 2026 Prompt Advisers" (LICENSE). Ship that text with Mercury.
- No NOTICE/third-party file in the repo; the UI generates one (scripts/notices.mjs) for @fishaudio/agent-client, agent-protocol, livekit-client, @tauri-apps/api, diff, dompurify, markdown-it, entities, linkify-it, mdurl, punycode.js, uc.micro, @phosphor-icons/core and fontsource Geist, Geist Mono, Newsreader (SIL OFL: keep copyright + full licence; phone ships fonts.txt). Keep that plugin in the build. Individual package licence texts were not read (node_modules absent).
- public/firecrawl.png is Firecrawl's logo (trademark; permission not established). README credits Skydive Mobile as inspiration (no code copy established).
- Rust crate licences not audited.

## Only checkable on a Mac
Compile of native/*.m and every cfg(target_os="macos") line (not type-checked here: Linux target only); linking next to Mercury; full Tauri desktop build with macOSPrivateApi and merged CSP; four windows, transparency, content protection, tray, shortcut; TCC prompts under the new identifier; AX/OCR/capture/input, takeover pause and double Escape; own-pid exclusion; Keychain; direct mic and live voice; universal build, signing, notarisation; 14.0 minimum.

## Not established
- Scheduled or recurring automations: searched src-rust/src and public for schedule/cron/automation; only UI Automation, AppleScript and voice tool-call scheduling found. Saved workflows are the only reuse mechanism.
- localStorage use in the UI: no match seen.
- Desktop-feature compile was not attempted on Linux after gdk failed; hover's Node tests and UI build not run.
- Behaviour with live providers, a real phone over Tailscale (README says unverified).
