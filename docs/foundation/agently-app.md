# Agently for Mac 0.1.65: feature inventory (app bundle)

Sources: release notes 0.1.40 to 0.1.65, the compiled Electron main process and its bundled `@agently/runner` and `@agently/shared` packages, Info.plist, and helper binary names and strings. Nothing was run and no vendor server was contacted.

Reading the evidence column: `dist/...` is inside app.asar (`dist/`); `runner/dist/...` and `shared/dist/...` are inside app.asar `node_modules/@agently/`; `vX.Y.Z` is a release note. The code is minified one-line JS, so evidence names a file and symbol, not a line.

Labels: Observed = seen in code or pixels (static reading, not run); Documented = release note says so; Inferred = reasoned from what was read (the row says why). The main web screens are served remotely and were not inspected.

## Account and session

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG001 | Account and session | The web UI hands its access token to the native side; it is verified against /auth/me and workspace access before use; dropped 60 s before expiry; refused tokens remembered (20); 401 drops the session | Sign-in | dist/session.js; member-session.js; session-verify.js | Observed | cloud |
| AG002 | Account and session | Each launch reports app and macOS version once per user to /workspaces/:id/desktop/opened | Signed in | dist/session.js reportLaunch | Observed | cloud |
| AG003 | Account and session | When not signed in, the notch offers "Sign in" (or the main window opens if notch hidden); signing out again opens the window; login-at-startup launches stay quiet | Launch | dist/sign-in-door.js | Observed | mac |
| AG004 | Account and session | A restart for update within 10 min keeps the app quiet (no window) if it was quiet | Update restart | dist/sign-in-door.js takeUpdateRestart, RESTART_FRESH_MS | Observed | mac |
| AG005 | Account and session | IPC accepts calls only from the named window kinds, main frame, trusted UI origin | Any IPC | dist/ipc.js desktopIpc | Observed | local |

## Environment and identity

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG006 | Environment and identity | Production user data lives under "@agently/desktop"; staging/e2e flavours use separate names and URL schemes; config (desktop-config.json: apiBaseUrl, supabaseUrl, uiUrl) must be https on non-loopback hosts without userinfo/query in packaged builds | Start | dist/app-identity.js, endpoints.js desktopEndpoints | Observed | local |
| AG007 | Environment and identity | Developer tools / reload menu entries only when dev tools are available | Menu | dist/dev-tools.js; menus.js viewMenu | Observed | local |

## Updates, install and setup

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG008 | Updates, install and setup | On launch with newer version, app updates before window opens ("Updating Agently" with progress, relaunches); only when "Download updates" = Automatically (default), never at login launch or offline; failure offers "Try again", "Open Agently anyway", "Download the latest version" | Launch | v0.1.63 | Documented | mac |
| AG009 | Updates, install and setup | Server requires minimum version (0.1.55): older app shows "Update Agently" in place of app, one press updates; fail offers "Try again" / "Download the latest version"; cloud agents keep working | Gate | v0.1.63 | Documented | cloud |
| AG010 | Updates, install and setup | Installer/Downloads launch offers to move into Applications; first launch from there closes installer window | Install | v0.1.47 | Documented | mac |
| AG011 | Updates, install and setup | Onboarding resumes at the step reached after quit; window shows until setup card ready; Back returns to previous step | Onboarding | v0.1.47, v0.1.48 | Documented | mac |
| AG012 | Updates, install and setup | Permission steps tick as soon as Accessibility/Screen Recording are enabled; app reopens after macOS "Quit & Reopen" | Onboarding | v0.1.51, v0.1.58 | Documented | mac |
| AG013 | Updates, install and setup | Owner/admin can use own API key on plan step; suggested agents: all that fit, strongest three ticked | Onboarding | v0.1.48 | Documented | cloud |
| AG014 | Updates, install and setup | Quitting (incl. restart for Screen Recording) closes every window; no JS error; opening during quit is safe | Quit | v0.1.40, v0.1.41 | Documented | mac |
| AG015 | Updates, install and setup | Stuck-quit and unresponsive windows are reported on next launch without messages or file contents | Reporting | v0.1.40 | Documented | cloud |
| AG016 | Updates, install and setup | App stays signed in while window hidden; opens even if first page load is interrupted | Session | v0.1.51, v0.1.57 | Documented | cloud |
| AG017 | Updates, install and setup | Any agent can file a support ticket about Agently on request | Chat | v0.1.64 | Documented | cloud |
| AG018 | Updates, install and setup | Agent request for a sign-in asks you to sign in and press "I've signed in"; chat from another workspace opens in that workspace's agent | Chat | v0.1.60 | Documented | cloud |
| AG019 | Updates, install and setup | electron-updater with auto download off at library level, no auto-install on quit, no prerelease/downgrade; updates enabled only in packaged builds flagged for updates whose bundle parent folder is writable | Launch | dist/main.js DesktopUpdates(...); updates.js; install.js updatableInPlace | Observed | mac |
| AG020 | Updates, install and setup | Checks 15 s after start and every 4 h; with automatic downloads on, at launch a user-opened, online app waits up to 3 s for a check (skipped at login launch, after an update restart, or with a pending deep link) | Launch | dist/updates.js start, atLaunch, LAUNCH_CHECK_MS; main.js | Observed | cloud |
| AG021 | Updates, install and setup | Install-when-idle: once downloaded, restarts when no local work and app not in front; rechecks every 60 s | Idle | dist/updates.js installWhenIdle, IDLE_RECHECK_MS | Observed | mac |
| AG022 | Updates, install and setup | Restart with work running asks "Restart when they finish" / "Restart now" / "Cancel"; waiting restart can be cancelled | Restart to update | dist/updates.js install, cancelRestart | Observed | mac |
| AG023 | Updates, install and setup | Update states disabled/idle/checking/available/downloading(percent)/ready/current/error (check or download), last checked time; manual check shows "You're up to date", "…is here" Download/Later, failure, "Updates are off in this build" | Check for updates | dist/updates.js show, set | Observed | mac |
| AG024 | Updates, install and setup | Launch update window 440x360, hidden title bar, "Updating Agently" with percent, "This is taking longer than usual." + "Open Agently anyway" after a stall, "Installing…"; error: "Open Agently anyway"/"Try again" + download link; loads only file: resources | Launch with update | dist/update-window.js | Observed | mac |
| AG025 | Updates, install and setup | What's-new: bundled release notes parsed into New/Improved/Fixed/After sections; pending = versions newer than last seen (only latest on first upgrade from unknown; none on fresh install); "all" shows last 5 | After update | dist/whats-new.js WhatsNew | Observed | local |
| AG026 | Updates, install and setup | Packaged app not in /Applications (and not opened at login) offers "Move to Applications"/"Not now" (notes it replaces existing copy); once there it detaches "Install Agently" disk images via hdiutil | First launch | dist/install.js; install-finish.js | Observed | mac |
| AG027 | Updates, install and setup | Signed list of allowed Claude Code/Codex/OpenCode versions fetched from a GitHub release (first 15 s, then every 6 h; <=256 KB, signature <=1 KB), verified against a built-in public key, kept newest, never older; rollout bucketed by a random installation id | Background | dist/harness-updates.js HARNESS_LIST_URL | Observed | cloud |
| AG028 | Updates, install and setup | Info.plist: bundle dev.agently.desktop, macOS 13+, URL scheme agently, usage strings for microphone, speech recognition, Apple events, Desktop/Documents/Downloads/removable/network volumes, local network (MCP servers), plus generic audio capture and Bluetooth strings; app transport allows arbitrary loads | Install | Contents/Info.plist | Observed | mac |
| AG029 | Updates, install and setup | Bundled helpers: jarvis-speech (on-device speech recognition with microphone), agently-native (accessibility and screen-capture checks), cua-driver (accessibility, event posting, ScreenCaptureKit), agent-desktop (accessibility, event posting), agently-secret (vault access for agents) | Run-time | Contents/Resources (binary strings/names only; inferred from embedded strings, internals not examined) | Inferred | mac |
| AG030 | Updates, install and setup | Build config names an API base URL, a Supabase URL and a web UI URL | Launch | Contents/Resources/desktop-config.json (keys only) | Observed | cloud |

## Onboarding and permissions

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG031 | Onboarding and permissions | Welcome flow steps plan, site, apps, mac, learned, agents in a 400 px card (440 px for plan/mac/learned/agents); appears once the card sizes itself or after 4 s; hides the main window | First sign-in per workspace | dist/onboarding.js; onboarding-flow.js STEPS | Observed | mac |
| AG032 | Onboarding and permissions | Required grants: Accessibility, Microphone, Screen Recording; recommended: Full Disk Access ("Let agents work with your files"); optional toggles Speech Recognition (for "Hey Linus", default off) and Notifications (default on) | Grant step | dist/onboarding-flow.js | Observed | mac |
| AG033 | Onboarding and permissions | Guided grant pass runs one permission at a time: opens the exact System Settings pane, polls every 800 ms, floats a "Click Allow" / "Switch on Agently" / "Press + and pick Agently" pointer over the real button (located by accessibility or estimate), skips on request, gives up after 20 min | Allow | dist/grants.js MacGrants; grants-flow.js | Observed | mac |
| AG034 | Onboarding and permissions | Card tucks away while a system prompt or Settings pane is open; "not listed" hint after 5 s; app can be dragged from the card into the list; stale grant can be reset with tccutil for this bundle | Stuck grant | dist/grants.js; onboarding.js tucked, dragApp | Observed | mac |
| AG035 | Onboarding and permissions | Screen/Full Disk grants that only apply after restart show a relaunch step; on return it resumes ("I'm back. Picking up where we were."); resumable 24 h | Relaunch | dist/onboarding.js; onboarding-flow.js RESUME_MS | Observed | mac |
| AG036 | Onboarding and permissions | After an update, grants recorded against an older code signature that are now missing are re-requested once ("All set again on this Mac"); adhoc signatures auto-reset the stale TCC row | Update | dist/grants.js GrantRecords.lost; onboarding.js afterUpdate | Observed | mac |
| AG037 | Onboarding and permissions | A permission needed mid-task opens the same guided pass for just that item; after declining, not asked again for 10 min ("Thanks. Carrying on." on success) | Agent hits missing permission | dist/onboarding.js need, ASK_AGAIN_MS | Observed | mac |
| AG038 | Onboarding and permissions | Setup reads existing Claude Code / Codex chat counts and says "I found your ... chats"; import can be started and stopped | Onboarding learned step | dist/onboarding.js chatsLine; preload onboarding | Observed | local |

## Deep links and sign-in

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG039 | Deep links and sign-in | URL scheme agently://app/<route> accepts only a fixed route list (auth, invitations, shared, market, workspace pages incl. needs-you, routines, rooms, brain/*, inbox, settings, skills, agents, chat) with ids [A-Za-z0-9_-]{1,64}, whitelisted query keys only, max 2048 chars; unknown links ignored | Open link | dist/deep-link.js ROUTES, QUERY_KEYS | Observed | mac |
| AG040 | Deep links and sign-in | agently://auth/verify?email=&code= (code 6-10 digits, exactly one of each) pre-fills email sign-in in the web UI | Email link | dist/deep-link.js authLink; links.js deliverEmail | Observed | mac |
| AG041 | Deep links and sign-in | Google/Apple sign-in opens the system browser with PKCE (S256) against the configured auth origin and returns via agently://auth/callback; 180 s timeout; newer attempt replaces older; unexpected callback says "That sign-in expired"; only packaged app (dev uses email code) | Sign in | dist/links.js register "desktop:auth", completeSignIn | Observed | cloud |
| AG042 | Deep links and sign-in | Sign-in trace goes to sign-in.log with secrets masked (long tokens replaced) | Sign in | dist/links.js reasonOf; main.js signInLog | Observed | local |
| AG043 | Deep links and sign-in | Links received before UI is ready are held and delivered after; a deep link reveals the window and hides settings | Cold start | dist/links.js deliverRoute, firstRoute | Observed | local |
| AG044 | Deep links and sign-in | Session change resets agent browsers, closes auth windows, restarts plan accounts and notifications; leaving a member clears notch cards | Workspace switch | dist/main.js registerSession callbacks | Observed | cloud |

## Main window

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG045 | Main window | Main window sits on macOS glass (top row, rail, agents list, foot bar) with solid chat sheet; goes solid at once when Reduce transparency is on; Light look stays solid | Appearance | v0.1.64 | Documented | mac |
| AG046 | Main window | Glass look does not cover rail/agents list with solid block | Appearance | v0.1.65 | Documented | mac |
| AG047 | Main window | Chats side by side: drag agent/room onto open chat, ⌘-click, or row menu; up to 4 columns, up to 8 as boxes (also in narrow windows); each has own message box; closing one leaves others | Gestures | v0.1.64 | Documented | cloud |
| AG048 | Main window | Foot bar counts needs-you and working, shows week left per plan; pressing a count filters list; waiting agents stay listed with ask and since when, open the asking chat | Foot bar | v0.1.64 | Documented | cloud |
| AG049 | Main window | ⌘\ or sidebar button hides agents list; "Show" menu groups agents into teams by kind of work | Key/menu | v0.1.64 | Documented | cloud |
| AG050 | Main window | ⌘N, + beside Agents and "New agent" all open the Hire sheet (job in a line or example jobs) | Hire sheet | v0.1.64 | Documented | cloud |
| AG051 | Main window | No title bar; window buttons in corner; top row shows workspace beside them; narrower sidebar; 12-hour times | Chrome | v0.1.45, v0.1.48 | Documented | mac |
| AG052 | Main window | Agents in one left list, Linus first, each with chat, files, schedules, skills, apps and working/waiting status | List | v0.1.44 | Documented | cloud |
| AG053 | Main window | Appearance settings: dark looks, accent colour, agent colours, text size | Settings › Appearance | v0.1.44 | Documented | cloud |
| AG054 | Main window | Videos go full screen (including dock chat); closing chat during video leaves full screen first | Video | v0.1.61 | Documented | mac |
| AG055 | Main window | Switching Browser tab in side panel hides the browser view | Panel | v0.1.61 | Documented | local |
| AG056 | Main window | Room Settings fit panel without horizontal scroll; closing "Confirm it's you" is not an error | UI | v0.1.61 | Documented | cloud |
| AG057 | Main window | Settings are searchable and changes undoable; this-Mac settings (notifications, quiet hours, notch, Dock count, permissions, updates, app icon) included | Settings | v0.1.48 | Documented | local |
| AG058 | Main window | "Keep this Mac awake" setting while agents work | Toggle | v0.1.44 | Documented | mac |
| AG059 | Main window | Chat settings: send key, steps shown, links, sounds (Settings › How agents run / Notifications) | Settings | v0.1.48 | Documented | local |
| AG060 | Main window | Links in agent chat open in its browser beside the chat; soft sound on work finished while app in background | Click/sound | v0.1.48 | Documented | local |
| AG061 | Main window | Artifacts and previews run isolated from app (no account or Mac access) | Sandbox | v0.1.44 | Documented | local |
| AG062 | Main window | Reply work products show under the reply (video plays inline, image shows, page preview); Mac agents can save a result to Files when ready; only documents, pictures, video, audio, archives auto-copied to Files | Chat | v0.1.58 | Documented | cloud |
| AG063 | Main window | Mac notification for schedule result opens that run; Slack link to schedule run too | Click | v0.1.53 | Documented | mac |
| AG064 | Main window | Main window 1320x900, min 900x650, hiddenInset title bar with traffic lights at (16,13), shown only after ready; web UI loaded from a remote origin (local dev URL when unpackaged) | Launch | dist/windows.js AppWindows constructor; main.js | Observed | mac |
| AG065 | Main window | Closing the main window hides it instead (leaves full screen first); first time, a silent notification "Agently is still running" says agents keep working and Agently is in the menu bar | Red button | dist/main.js r.on("close"); windows.js hideMain | Observed | mac |
| AG066 | Main window | Single instance: a second launch quits and forwards its arguments (deep link) to the running app | Second launch | dist/main.js requestSingleInstanceLock, second-instance | Observed | local |
| AG067 | Main window | App is a regular Dock app, forces dark native theme, has its own About panel | Launch | dist/main.js setActivationPolicy("regular"), themeSource="dark" | Observed | mac |
| AG068 | Main window | Full-screen enter/leave is pushed to the web UI so it can adjust for traffic lights | Full screen | dist/windows.js "desktop:full-screen" | Observed | mac |
| AG069 | Main window | If the UI cannot load, a built-in draggable page "Can't reach Agently" (check connection) replaces it; retries after 2,5,10,30 s (then every 30 s) only while online; a superseded navigation waits 5 s; failure while online is reported | Offline launch | dist/windows.js UNREACHABLE_PAGE, UNREACHABLE_RETRY_MS | Observed | local |
| AG070 | Main window | Only https:/mailto: links open in the system browser; other navigations/redirects off the trusted origin are blocked; webviews disabled | Click external link | dist/windows.js harden | Observed | local |
| AG071 | Main window | OAuth connect pop-ups: only https://api.nango.dev/oauth/connect/ (or blank) from the main window open as a 600x800 "Connect account" window; child opener must be connect.nango.dev, https-only navigation, no further pop-ups; destroyed on sign-out/quit | Connect app | dist/windows.js harden, closeAuthWindows | Observed | cloud |
| AG072 | Main window | Web permissions: only clipboard write and fullscreen for the trusted top frame, and audio-only media for the single current voice window when voice may capture; all else denied | Permission requests | dist/windows.js decidePermissions | Observed | local |
| AG073 | Main window | A separate hidden 360x240 "Linus" engine window runs voice (no background throttling, autoplay allowed); restarted 2 s after crash; voice released when it navigates or closes | Voice on | dist/windows.js openEngine, ENGINE_RESTART_MS | Observed | mac |
| AG074 | Main window | Settings window 680x560 (min 560x480), not full-screenable; close hides it and destroys it after 60 s hidden | Open settings | dist/windows.js showSettings, SETTINGS_IDLE_MS | Observed | mac |
| AG075 | Main window | Settings opens inside the main app (web route per workspace) with the separate window as fallback | Menu Settings | dist/main.js openSettings({fallback: showSettings}); settings-window.js | Observed | cloud |
| AG076 | Main window | Window renderers are sandboxed with context isolation, no Node; preload exposes the bridge only to the main frame of localhost or the hosted https origin, never to "artifact-frame" paths; context API only on some surfaces; step-up API only on main/settings where supported | Any page | dist/preload.js isAppDocument; windows.js preferences | Observed | local |
| AG077 | Main window | Onboarding card: frameless 400x320 transparent HUD-vibrancy window, not movable/resizable, centred under the notch (else top of primary display) with 8 px gap, min height 56, grows to fit work area; floats above all Spaces/full-screen, hidden from Mission Control | First-run setup | dist/windows.js ONBOARDING_CARD, fitOnboarding, floatOnboarding | Observed | mac |
| AG078 | Main window | Export text to .md/.txt (<=2 MB) and documents .md .txt .pdf .docx .xlsx .csv .pptx (<=50 MB) through a save dialog; extension must be kept; symlinks not followed; file mode 0600 | Save to your Mac | dist/files.js | Observed | mac |

## Menus, tray, badge

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG079 | Menus, tray, badge | Menu-bar item (template icon, tooltip "Agently · n needs you", count as title) with: Open Agently; "Needs you" up to 4 rows + "and N more"; "Working" up to 3 rows; Talk to Linus (+key); "Listen for “Hey Linus”" checkbox; Pause notifications; Folders submenu (count, needing attention, up to 12 with status / "Paused · storage full"); Sync folders now; Restart to update (when ready); Settings…; Quit | Menu bar | dist/menus.js trayTemplate | Observed | mac |
| AG080 | Menus, tray, badge | Pause notifications: 1 hour, 3 hours, until tomorrow; shows "Paused until <time>" / "until you turn them back on" with Resume | Submenu | dist/menus.js pauseItem | Observed | mac |
| AG081 | Menus, tray, badge | Dock icon badge = needs-you count (0-9999) if "Dock count" setting on; cleared when signed out | Attention update | dist/menus.js dockBadgeOf, readAttention | Observed | mac |
| AG082 | Menus, tray, badge | App menu: About, Check for updates…/Restart to update, Settings ⌘,, Show ⌘0, Talk to Linus, Open Linus in the notch, wake checkbox, Services, Hide, Quit ⌘Q; Edit; View (Show Notch, reload, zoom, full screen; force reload/devtools only if dev tools available); Window; Help (What's new, Guides, Keyboard shortcuts ⌘/, Report a bug, "Agently status" disabled, Slack community) | Menu bar | dist/menus.js appMenuTemplate, viewMenu | Observed | mac |

## Notch

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG083 | Notch | Settings › Notch first switch "Show the notch" and View menu "Show Notch"; off hides Linus from the top of every screen; cards then reach you in the window and as notification that opens the agent; "Hey Linus" waits; Talk to Linus opens chat with way to re-enable; switch only after setup | Toggle | v0.1.56 | Documented | mac |
| AG084 | Notch | Pointer leaving the notch immediately lets clicks pass through to what's underneath | Click-through | v0.1.65 | Documented | mac |
| AG085 | Notch | When Linus work waits for the Mac to pick it up the notch says e.g. "Starting on your Mac" instead of Thinking | Status text | v0.1.61 | Documented | mac |
| AG086 | Notch | Answer cards drop under the notch while Linus speaks (numbers with movement, rows to act on); "Show answers as cards" toggle in Settings › Notch | Card | v0.1.60 | Documented | mac |
| AG087 | Notch | Notch shows faces of working agents and says when a plan ran out or credits are gone; shows struck mic when muted; cleared on sign-out | Faces | v0.1.49 | Documented | mac |
| AG088 | Notch | At rest the notch shows Agently's mark or Linus (setting); keeps one width; glass cards follow Look and accent | Idle state | v0.1.49 | Documented | mac |
| AG089 | Notch | Side strips show listening/thinking/working/needs-you; while working shows logo of the app in use and, for a Mac plan, steps done count | Strip | v0.1.43 | Documented | mac |
| AG090 | Notch | Captions of speech on glass under notch; things to check (email) on actionable glass card | Caption/card | v0.1.43 | Documented | mac |
| AG091 | Notch | Hover shows Needs you items, one row for running work, and Talk to Linus; while working or just finished shows that task; no list over conversation while listening/thinking/speaking; finished/failed requests stay in chat | Hover | v0.1.46, v0.1.43, v0.1.50 | Documented | mac |
| AG092 | Notch | Notch Needs-you count excludes snoozed and matches list; decision/draft rows have no Done; empty list says how many still need you with "Open Needs you"; another user's sign-in clears old cards | List | v0.1.58 | Documented | mac |
| AG093 | Notch | Stale notch card clears when the page behind it goes away, even minimized | Card removal | v0.1.54 | Documented | mac |
| AG094 | Notch | On a screen without a notch Agently shows a small rounded capsule in the menu bar area even when idle | Capsule | v0.1.46 | Documented | mac |
| AG095 | Notch | Notch and dock stay in place across Spaces swipes and full-screen apps; glass stays glass | Persistence | v0.1.50 | Documented | mac |
| AG096 | Notch | Width (parts beside camera) and Height (depth) settings with live preview | Settings › Notch | v0.1.50 | Documented | mac |
| AG097 | Notch | Notch opens once and stays open while pointer rests on it | Hover behaviour | v0.1.41 | Documented | mac |
| AG098 | Notch | Long message in the pill under the notch keeps its first words (e.g. mic refused) | Truncation at end | v0.1.62 | Documented | mac |
| AG099 | Notch | Agent status lines change at readable pace (no several flips per second) | Throttled status | v0.1.62 | Documented | local |
| AG100 | Notch | Notch overlay window: up to 640x600 (width capped to display, height display-80, min 200), transparent non-activating panel, not focusable, accepts first mouse, click-through by default with mouse forwarding, level "status", on all Spaces and over full-screen, hidden from Mission Control, lifted into a private window space by a native add-on | Signed in | dist/island.js ensure; notch.js ISLAND_WINDOW; sky-space.js | Observed | mac |
| AG101 | Notch | Home display = a display with a real notch (built-in with a notch reported by the speech helper `--screens`, 3 s timeout), else primary; guessed notch 185 pt wide when menu bar >= 30 and probe missing; drawn capsule 136 pt wide x 22 pt when no notch; wings 64 (min 44) real, 56 (min 40) drawn; all scaled by width/height percentages | Display changes | dist/notch.js islandPlace, homeDisplay; island.js readProbe | Observed | mac |
| AG102 | Notch | Notch repositions on display add/remove/metrics change | Plug monitor | dist/island.js screen.on | Observed | mac |
| AG103 | Notch | If the lifted space is drawn away from its windows (checked every 5 s, 3 consecutive disagreements, 2 px slack) windows are moved to a new space | Self-heal | dist/sky-space.js checkSpace | Observed | mac |
| AG104 | Notch | Renderer toggles click-through as the pointer enters/leaves drawn shape; hover is re-verified every 250 ms against the real cursor and cleared after a 250 ms delay | Hover | dist/island.js watchHover, hoverFrom | Observed | mac |
| AG105 | Notch | Left click opens the thing the notch is showing (card or current conversation); right click toggles the peek list | Click | dist/island.js "island:press" | Observed | mac |
| AG106 | Notch | Scroll on the notch cycles through several working jobs; the picked one shows for 6 s | Scroll | dist/island.js "island:scroll"; island-frame.js PICK_MS | Observed | mac |
| AG107 | Notch | The notch shortcut toggles the peek; if an answer card is up it dismisses that instead | Hotkey | dist/island.js togglePeek | Observed | mac |
| AG108 | Notch | Haptic tap on notch/pill/card presses when haptics setting on | Press | dist/main.js pressed -> haptic.tap | Observed | mac |
| AG109 | Notch | Notch is hidden from screen captures: all overlay windows hide while the screen is being captured for the agent and return after | Screenshot | dist/island.js hideForCapture | Observed | mac |
| AG110 | Notch | Strip left/right indicators by priority: error; voice (mic/mic-off+clock listening, bars+clock speaking, spark+dots thinking); consent (ask icon+count); needs-you (app logo+count); agent needs-you (faces+count); job waiting ("hand" + "You"); Mac job (cursor+steps/Done/Failed/Stopped); receipt Done/Failed; offline (wifi-off); picked job; working agents (up to 3 faces + progress/count); other work (app logos, up to 3); onboarding progress; to-do count; wake off (mic-off); rest mark | State changes | dist/island-frame.js islandFrame | Observed | mac |
| AG111 | Notch | Visible only when signed in (and, on a bare capsule with other displays off, only when there is something to show) or when there is a line/panel/voice/error/work | State | dist/island-frame.js visible | Observed | mac |
| AG112 | Notch | Receipts ("Done"/"Failed" lines, max 120 chars) last 3.2 s on success, 6 s on failure | Action finishes | dist/island-frame.js RECEIPT_MS, FAILED_RECEIPT_MS; island.js receipt | Observed | mac |
| AG113 | Notch | Answer card lingers 6 s after it arrives or after the voice session ends, and stays while hovered; its pieces are reported as shown once | Spoken answer | dist/island-frame.js ANSWER_LINGER_MS, answerDown; island.js decide | Observed | mac |
| AG114 | Notch | Status lines: error text; "Your microphone didn't turn back on"; "Muted / Linus can't hear you"; live caption (user vs assistant tone); "Connecting…"; "<title> · needs you"; "Plan ran out"/"Out of credits" with "Keep going"; "You're offline" (work on this Mac resumes / cloud agents keep working); "Agently / You're signed out" with "Sign in" | Various | dist/island-frame.js islandFrame | Observed | mac |
| AG115 | Notch | Mac job line shows planning / not done yet, trying again / working / checking it's done / waiting on you / done / refused / Stopped / Not done / Out of time / Couldn't plan it / Couldn't finish, step "n of m", with a "Stop" button while running | Mac task | dist/island-frame.js JOB_WORDS | Observed | mac |
| AG116 | Notch | Pill controls during voice: Retry on error; "Open" while speaking; "End"; mute/unmute/unmute-again | Voice | dist/island-frame.js controls; island.js CONTROLS | Observed | mac |
| AG117 | Notch | Peek shows up to 6 agents (needs-you first), running jobs, to-do "needs you" list, asks, and a Talk button with its key | Hover/peek | dist/island-frame.js PEEK_AGENTS, panel peek | Observed | mac |
| AG118 | Notch | No needs-you card drops while Agently itself is frontmost, while notifications are paused, or when "drop cards" is off | Front app | dist/island-frame.js agentlyInFront/paused/dropCards | Observed | mac |
| AG119 | Notch | Glass pill: 36 pt tall, width 160-560 set by content, 9 px below notch, HUD vibrancy, fully rounded, 140 ms opacity fade, disposed after 60 s idle; emerges from notch centre with native animation on show | Line/controls/voice | dist/pill.js PILL_HEIGHT, MIN_WIDTH, MAX_WIDTH, FADE_MS, DROP_GAP | Observed | mac |
| AG120 | Notch | Glass card: 340 pt wide (380 for answer/consent/ask), height 44-520, radius 18 default (0-60), 9 px below notch or pill, 140 ms fade, disposed after 60 s idle | Panel open | dist/glass-card.js | Observed | mac |
| AG121 | Notch | Cards are non-focusable until the user types a "tell it instead" note, then take keyboard focus and give it back | Type note | dist/glass-card.js typing; island-asks.js AskQueue.typing | Observed | mac |
| AG122 | Notch | Notch question queue: asks from one run stack as one tray with rows; "yes all"/"no all" answers each; abort or quit answers every waiting ask with deny | Several asks | dist/island-asks.js AskQueue, stackOf, allAnswers | Observed | local |
| AG123 | Notch | A question is offered on the notch only if it has both once and deny choices and detail <= 1000 chars, with field caps title/reason 200, thing/line 1000, full 2000, small 200; else it stays in chat; "tell the agent" note hidden if the command contains a secret; full-access row hidden for rooms; after a web read the card's full-access line says so | Ask mode | dist/notch-question.js notchSurface, NOTCH_LIMITS | Observed | local |
| AG124 | Notch | Notch agent list takes max 40 agents, names 60 chars, lines 120, up to 2 faces per room, counts capped 99; card titles cut at 60 chars; spoken-answer text 400 | Data caps | dist/island-facts.js agentsOf, answerOf | Observed | local |
| AG125 | Notch | "Send test card" shows a fake "Test card · needs you" line for a limited time | Settings | dist/island.js sendTest; island-frame.js | Observed | mac |
| AG126 | Notch | Web page may push cards/agents/look into the overlay only from the main window; cards are cleared on navigation or renderer crash | stage API | dist/island.js registerStage | Observed | local |
| AG127 | Notch | Notch motion: spring settle (stiffness 260, damping 32.25, 460 ms), outgoing content fades 120 ms, incoming 220 ms with 60 ms delay, faces scale from .72; hover opens after 160 ms and closes after 320 ms; wheel switches agents at most every 350 ms; voice bars 3-14 px | Notch changes | dist/overlay/motion.js, island.js | Observed | mac |
| AG128 | Notch | Without a hardware notch a drawn capsule is used; default geometry 190x32 notch with 56 pt wings in a 640x600 window; reduced motion disables animation | External display | dist/overlay/island.js, motion.js | Observed | mac |

## Dock (edge tab)

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG129 | Dock (edge tab) | Pin agents to a tab at screen edge; click a face to chat over any app; choose side and display or keep inside Agently window (Settings › Agent dock) | Dock | v0.1.48 | Documented | mac |
| AG130 | Dock (edge tab) | Dock chat opens at once; click outside closes it | Dock | v0.1.49 | Documented | mac |
| AG131 | Dock (edge tab) | Dock no longer hides when switching to Agently's window; stays at screen edge over every app (supersedes 0.1.49 step-aside) | Visibility | v0.1.50 | Documented | mac |
| AG132 | Dock (edge tab) | Dock is two windows: a transparent always-floating non-focusable panel column (width = tab 56 px x size% + 300, full display work height, left or right edge) plus a chat panel 380x540 (min height 200) placed 10 px beside the tab, vertically centred on the clicked face and clamped to work area | Enabled with position "above" | dist/dock-place.js; dist/dock.js openColumn, openChat | Observed | mac |
| AG133 | Dock (edge tab) | Dock column is click-through except where the page says it is interactive; becomes focusable only while its menu is open | Pointer | dist/dock.js "dock:interactive", "dock:menu-open" | Observed | mac |
| AG134 | Dock (edge tab) | Display choice "window" follows the main window's display; otherwise a chosen display, falling back to it; re-placed on display changes and main window moves; moving closes chat | Settings | dist/dock.js display, place | Observed | mac |
| AG135 | Dock (edge tab) | Dock and chat are on all Spaces, over full screen, hidden from Mission Control; chat closes on blur; re-clicking the same face within 400 ms after blur does not reopen | Click | dist/dock.js BLUR_TOGGLE_MS | Observed | mac |
| AG136 | Dock (edge tab) | Full-screen video in dock chat goes to screen-saver level covering the display and restores on leave | Video | dist/dock.js enter-html-full-screen | Observed | mac |
| AG137 | Dock (edge tab) | Dock preferences and per-member pins stored 0600 and written atomically; other members' pins not readable or writable; chat closes when signed-in member changes | Persistence | dist/dock.js write, setPins, contextChanged | Observed | local |
| AG138 | Dock (edge tab) | Dock chat has Talk and "open in app" actions | Buttons | dist/dock.js "dock:talk", "dock:open-in-app" | Observed | mac |

## Voice (Linus)

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG139 | Voice (Linus) | Assistant is "Linus" (formerly Jarvis); wake phrase "Hey Linus"; default off on new install | Settings | v0.1.51, v0.1.49 | Documented | mac |
| AG140 | Voice (Linus) | Linus answers greetings, small talk, quick questions aloud himself; anything needing apps/files/memory/web/action goes to chat as a request: says he's on it, narrates longer jobs, then says result or that approval is needed; spoken answers and handed requests are kept in chat | Voice | v0.1.63 | Documented | cloud |
| AG141 | Voice (Linus) | Before the first step of a request Linus writes one short acknowledgement line in the user's words | Chat line | v0.1.65 | Documented | cloud |
| AG142 | Voice (Linus) | Spoken answer reflects how the request actually ended (not another task's pending card); short replies read verbatim | Speech | v0.1.62 | Documented | cloud |
| AG143 | Voice (Linus) | Linus's own voice through speakers or text guessed from near-silence is not sent and doesn't interrupt; it waits above the box as "Not sent" with "Send" | Chat | v0.1.62 | Documented | mac |
| AG144 | Voice (Linus) | "Say stop to cancel it" spoken once while asks queue | Speech | v0.1.62 | Documented | mac |
| AG145 | Voice (Linus) | Mute mic while talking: round button at end of pill or ⌘⇧M (rebindable); macOS orange dot goes away while Linus keeps working and speaking; "Unmute" resumes | Button/key | v0.1.61 | Documented | mac |
| AG146 | Voice (Linus) | Wake listener restarts itself after stopping on its own; Settings › Linus says why while waiting; only permission problems turn it off and notch says once | Resilience | v0.1.62 | Documented | mac |
| AG147 | Voice (Linus) | Listens in chosen UI language; always answers in the language spoken/written | Speech | v0.1.63 | Documented | mac |
| AG148 | Voice (Linus) | New voice chosen in Settings › Linus takes effect at next pause mid-conversation | Settings | v0.1.64 | Documented | cloud |
| AG149 | Voice (Linus) | Voice light under notch rises with the user's and Linus's voice | Glow | v0.1.43 | Documented | mac |
| AG150 | Voice (Linus) | Push to talk ⌘⇧Space: press, point, ask, press again to send | Shortcut | v0.1.41 | Documented | mac |
| AG151 | Voice (Linus) | Shortcuts for Talk to Jarvis and Open Jarvis can be changed or turned off; ⌘/ or Settings › Profile › Keyboard shortcuts | Settings | v0.1.48, v0.1.61 | Documented | mac |
| AG152 | Voice (Linus) | Free plan: talking to Linus opens Settings explaining it needs Pro | Upsell | v0.1.50 | Documented | cloud |
| AG153 | Voice (Linus) | Ask Linus about the cloud computer: awake state, hours this month, plan status; can recheck plans (card, uses awake time); "Open" jumps to Plans and keys cloud Sign in | Chat | v0.1.65 | Documented | cloud |
| AG154 | Voice (Linus) | Global shortcuts: Talk to Linus ⌘⇧Space, Open Linus in the notch ⌥Space, Mute microphone ⌘⇧M (mute bound only during a voice session that can mute) | Keys | dist/shortcuts.js SHORTCUTS; voice.js publish | Observed | mac |
| AG155 | Voice (Linus) | Shortcut editor: needs ⌘/⌃/⌥ (or F1-F20); rejects ⌥+typing key alone, ⌘+single key, system combos (⌘Space, ⌘⌥Space, ⌘⇧3/4/5, ⌃arrows), and duplicates; shows refused registrations; all hotkeys suspended while recording (auto-ends after 30 s) | Settings | dist/shortcuts.js shortcutProblem, RECORDING_MS | Observed | mac |
| AG156 | Voice (Linus) | Talk key toggles: not in session = start; while talking = finish talking; otherwise cancel | Press again | dist/voice.js toggle | Observed | mac |
| AG157 | Voice (Linus) | On activation a screen glance is captured at once and pinned to the turn, valid until talking ends then 30 s; re-taken if the transcript changes to a new utterance | Voice turn | dist/voice.js pin, takePinnedGlance, PINNED_MS | Observed | mac |
| AG158 | Voice (Linus) | Phases off/starting/waiting/listening/thinking/speaking/error; the web app drives listening->speaking; up to 12 audio levels 0..1 drive meters; response/transcript capped 32k chars | State | dist/voice.js update | Observed | local |
| AG159 | Voice (Linus) | Voice is suspended on sleep or screen lock and wake listening resumes on wake/unlock; disabled (with "needs notch" prompt) while the notch is hidden | Lock/sleep | dist/voice.js suspend/resume, holdWake | Observed | mac |
| AG160 | Voice (Linus) | Wake listener is a native helper speaking JSON lines; 60 s startup timeout; crashes restart with backoff 1 s doubling to 60 s (reset after 2 min healthy); permission-denied or unsupported turns wake off with one notice | Hey Linus | dist/voice.js startHelper, helperLost, refuse | Observed | mac |
| AG161 | Voice (Linus) | If macOS mic permission not yet asked, wake does not start; denied shows "Allow Microphone access for Agently in System Settings → Privacy & Security, then try again." | Permission | dist/voice.js startHelper | Observed | mac |
| AG162 | Voice (Linus) | Free-plan check (/billing/subscription access.voice=false) on Talk without voice context opens Settings › Linus instead | Talk | dist/voice.js voiceOffPlan; main.js onUnavailable | Observed | cloud |
| AG163 | Voice (Linus) | On-device "ear" mode of the speech helper transcribes mic frames streamed from the page (frames <=16,000 bytes, locale tag), emitting speech-started/stopped/words(final)/error; 3 s ready timeout; one session at a time | Voice session | dist/voice-ear.js DesktopEarRelay | Observed | mac |
| AG164 | Voice (Linus) | Voice turn timings are appended to voice-timings.log (rotated at 512 KB), stage names and milliseconds only | Each turn | dist/voice.js timings | Observed | local |
| AG165 | Voice (Linus) | Spoken plan turns (claude or chatgpt only) run on the Mac, with utterance <=4000 chars; suspended runs are picked up again after restart | Voice on own plan | dist/voice-plan.js VoicePlanRuns | Observed | cloud |
| AG166 | Voice (Linus) | Wake gate: wake/queued work waits for a full wake (not dark wake): held on suspend, released on display wake/unlock/window focus, or 10 min after resume | Wake from sleep | dist/wake-gate.js | Observed | mac |

## Companion

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG167 | Companion | Launcher "ask" accepts up to 20,000 chars plus one attachment (pdf, doc, docx, txt, md, jpg, png, gif, webp; documents 10 MiB, images 5 MiB), one request at a time, 120 s inactivity timeout, Stop message says server work may continue; not wired in main.js | n/a | dist/companion.js DesktopCompanion | Inferred | cloud |

## Stage (legacy card column)

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG168 | Stage (legacy card column) | A right-edge 392 pt column of cards under the notch on the display with the cursor (floating panel, click-through, 900 ms fold grace, animated relayout unless reduced motion); this module appears unused by main.js, which routes stage:* to the notch | n/a | dist/stage.js (no require in main.js) | Inferred | mac |
| AG169 | Stage (legacy card column) | Cards: max 64,000 chars, 12 blocks, statuses working/ready/needs-you/error; block actions connect/send/approve/decline/ask, item actions reply/done/primary, plus open/dismiss; texts capped (utterance 600, step 120, say 400, receipt 80) | Card protocol | dist/stage-contract.js | Observed | local |

## Appearance

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG170 | Appearance | Overlay design tokens: colour looks graphite (default), harbor, umber, dusk and light, Inter font, motion tokens 0.12 tooltip/0.15 interaction/0.16 menu/0.24 panel/0.25 press/0.3 s reveal with cubic-bezier(.4,0,.2,1); shimmer 2.6 s, breathe/sheen 3.6 s | All overlays | dist/overlay/tokens.css, card.css, visual.css | Observed | local |

## Languages

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG171 | Languages | UI in EN, ES, FR, DE, PT-BR, IT, NL, JA, KO, zh-Hans, zh-Hant, AR, HE, HI, TR, RU, UK, PL, ID, VI; follows Mac preferred language until chosen (Settings › Profile › Language or ⌘K); changes all windows instantly with Undo and syncs to browsers; AR/HE right-to-left; notch and menu bar still English | Language | v0.1.63 | Documented | local |

## Permissions and approvals

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG172 | Permissions and approvals | An agent's access mode is one of three: "Read only", "Ask me first", "Just do it" (earlier names: Asks first / Full access) | Mode menu in message box, titled with the agent's name ("How <name> works"), one line per mode, check on current | v0.1.64, v0.1.50, v0.1.58 | Documented | cloud |
| AG173 | Permissions and approvals | Hired agents and Linus default to Ask me first unless the user changes it | New agent/Linus starts in ask mode | v0.1.50, v0.1.49, v0.1.60 (imported agents start in Asks first) | Documented | local |
| AG174 | Permissions and approvals | On Ask me first, a command that only reads (date, ls, cat, head, wc, grep, whoami, joined chains) runs with no card, when every named file is in the agent folder or in home where reading is already allowed | Command runs at once | v0.1.63, v0.1.65 | Documented | local |
| AG175 | Permissions and approvals | The read-only shortcut also applies after `cd` into a readable folder, with quoted words/paths, `head -20`, `sed -n '1,2p'`, listing-only `find`; same on Mac and cloud computer | No card | v0.1.65 | Documented | local |
| AG176 | Permissions and approvals | Every git command still asks on Ask me first | Card appears for git status | v0.1.63 | Documented | local |
| AG177 | Permissions and approvals | Agently itself classifies commands for Claude, ChatGPT, OpenCode, Google AI (not the provider's own allowlist); Grok asks before every command; Google AI skips the card only when every file is a full path | Card/no card per provider | v0.1.63, v0.1.65 | Documented | local |
| AG178 | Permissions and approvals | A project script such as `npm test` offers "Always allow `npm test` in <folder>"; "Allow in this chat" moves under "More" | Button on card names folder | v0.1.65 | Documented | local |
| AG179 | Permissions and approvals | Always-allowed scripts apply to that exact script in that folder only (not other folders/scripts/chained commands), on Mac and cloud computer | Runs without card until removed | v0.1.65 | Documented | local |
| AG180 | Permissions and approvals | Always-allowed entries are listed under "Always allowed" in the agent's Settings (Linus too) with "Remove" | Removing restores asking | v0.1.65 | Documented | local |
| AG181 | Permissions and approvals | An always-allowed script asks again once the chat has read a web page | Card reappears | v0.1.65 | Documented | local |
| AG182 | Permissions and approvals | One Allow also covers the identical command for the rest of that reply | No second card | v0.1.65 | Documented | local |
| AG183 | Permissions and approvals | Simultaneous requests for the same project script in one folder wait on one card | Single card answers all | v0.1.65 | Documented | local |
| AG184 | Permissions and approvals | All approvals use one card shape: what and why; left = No (or "Not now" for a post); at most one middle answer ("Allow in this chat" / "Edit"); right = verb-named yes ("Send","Post","Run","Change") | Same layout for email, Slack, command, file | v0.1.61 (supersedes Deny/Always allow/Allow once of v0.1.51-52) | Documented | local |
| AG185 | Permissions and approvals | Command/file-change cards in chat have a ⋯ menu: tell it what to do instead, "What's allowed in this chat", and one-press full access if the agent is yours | Menu items | v0.1.61, v0.1.62 | Documented | cloud |
| AG186 | Permissions and approvals | A command/file card offers one-press full access ("Full access for <agent>: stop asking" row with a line of what it allows); runs the step and stops asking; only the agent's maker sees it; not offered on room cards | Press grants and runs | v0.1.62 (mode since renamed Just do it v0.1.64) | Documented | cloud |
| AG187 | Permissions and approvals | Approval wording is identical in notch and chat: command shown once, with the folder it runs in | Question names folder | v0.1.51, v0.1.52 | Documented | local |
| AG188 | Permissions and approvals | Cards from a cloud-computer agent say "on your cloud computer" rather than this Mac | Card text | v0.1.62 | Documented | cloud |
| AG189 | Permissions and approvals | "Allow in this chat" (Ask mode) is turned off after the chat reads a web page, company memory, a connected app, or downloads something | Asks each time again | v0.1.61, v0.1.58 | Documented | local |
| AG190 | Permissions and approvals | Don't-ask-again grants cover a kind of step for the chat, or for every agent in a room, on this Mac, until "Turn off"; chat shows what is covered | Listed with Turn off | v0.1.58 | Documented | local |
| AG191 | Permissions and approvals | Some sends and deletes in connected apps offer chat/room-scoped don't-ask-again | Card option | v0.1.58 | Documented | cloud |
| AG192 | Permissions and approvals | Older "Always" grants keep counting after upgrade | No re-ask | v0.1.58 | Documented | local |
| AG193 | Permissions and approvals | Ask mode: an agent on this Mac does not ask before changing files in its own folder (own chat) or the room folder (private room) until the chat reads web/company memory/connected app or downloads | Edits run silently | v0.1.61 | Documented | local |
| AG194 | Permissions and approvals | ChatGPT agents don't ask before a few plain reads run one after another | No card | v0.1.61 | Documented | local |
| AG195 | Permissions and approvals | Just do it: sends, posts, changes, deletes in connected apps without asking; only a payment still asks; a schedule's payment waits in Needs you; in a chat teammates read it asks first | Cards only for payment/shared chat | v0.1.58 | Documented | cloud |
| AG196 | Permissions and approvals | Browser agents in Ask mode ask before submitting a form or uploading a file; full access never asks | Card | v0.1.50 | Documented | local |
| AG197 | Permissions and approvals | Unreviewed tools (Claude, OpenCode) ask in an Ask chat and are refused everywhere else | Card or refusal | v0.1.54 | Documented | local |
| AG198 | Permissions and approvals | Return in a Mac app window whose default button is "Send" asks first, same as clicking Send | Card before keypress | v0.1.65 | Documented | mac |
| AG199 | Permissions and approvals | A step Agently refused opens to show the reason: agent's mode, an always-kept limit, your No, or no one there to ask; if the agent then stops the chat says so with "Open Permission" for mode refusals | Expandable step | v0.1.64 | Documented | local |
| AG200 | Permissions and approvals | Requests that cannot succeed (e.g. note past size limit) produce no card and tell the agent why; a card that can no longer be done at approval time explains in plain words | No dead cards | v0.1.64 | Documented | cloud |
| AG201 | Permissions and approvals | If an app accepted an action and a later step failed, the card does not offer re-approval; it is held "not confirmed" so nothing is sent twice | Card state | v0.1.61 | Documented | cloud |
| AG202 | Permissions and approvals | After pressing Send on an email or Approve on a Linus request, a 5 s delay with "Undo" in the caption; if the card changes or closes meanwhile nothing is sent; Needs-you list buttons act at once | Undo window | v0.1.43 | Documented | cloud |
| AG203 | Permissions and approvals | Notch approval cards: drafts and one-line approvals can be dismissed without answering; they stay in Needs you | "Dismiss" on notch | v0.1.54 | Documented | mac |
| AG204 | Permissions and approvals | All changes Linus/agent wants to save to one note in a turn come as one card listing each; if the note changed since the card, approval closes it saying so and saves nothing | One card | v0.1.62 | Documented | cloud |
| AG205 | Permissions and approvals | Agent questions unanswered for 2 minutes raise a notification | macOS notification | v0.1.59 | Documented | mac |
| AG206 | Permissions and approvals | OpenCode permission requests can only be answered by Agently; an outside answer stops the run and says so | Run stops | v0.1.59 | Documented | local |
| AG207 | Permissions and approvals | Claude/OpenCode agents are refused direct reads of sign-in files of Claude Code, ChatGPT, OpenCode, GitHub CLI and git | Refusal | v0.1.55, v0.1.57, v0.1.58 | Documented | local |
| AG208 | Permissions and approvals | Agent commands cannot read Keychain passwords via the `security` tool | Refusal | v0.1.56 | Documented | mac |
| AG209 | Permissions and approvals | Messages, Mail, Safari, calendars, contacts, call history and Photos index data are kept out of agent commands even with Full Disk Access (vendor says not guaranteed) | Refusal | v0.1.57 | Documented | mac |
| AG210 | Permissions and approvals | OpenCode agents' commands are blocked by macOS sandbox from editing shell startup files or launch agents and from running launchctl, open, crontab, at | OS refusal | v0.1.58 | Documented | mac |
| AG211 | Permissions and approvals | Commit messages / PR descriptions mentioning paths and symbols are not refused; Claude Code agents can read their own long tool results | No false refusal | v0.1.58 | Documented | local |
| AG212 | Permissions and approvals | Three modes for Mac actions: read-only refuses every changing step ("This agent only reads on this Mac…"); approval mode asks once per plan with a card "<agent> wants to change things on this Mac" (adds ", using your pointer"), choices once/deny; full mode runs without the card | Agent submits a Mac plan | dist/mac/mode-gate.js gatePlan | Observed | mac |
| AG213 | Permissions and approvals | Approval card lists every numbered step with "(sends)", "(deletes)" or "(pays)", its keys and file paths; if the list exceeds 1900 characters nobody is asked and the plan is refused with advice to split it | Large plan | dist/mac/mode-gate.js DETAIL_MAX | Observed | mac |
| AG214 | Permissions and approvals | Master Mac switch off refuses all actions with "Agents do not have access to this Mac. Turn it on in Agently > Settings…." | Switch off | dist/mac/policy.js SWITCH_OFF | Observed | mac |
| AG215 | Permissions and approvals | Protected apps are never acted in: Agently itself, System Settings, password managers, Keychain Access, Passwords, login/security dialogs, terminals, launchers and clipboard managers, Spotlight (matched by name and bundle id); they are also never read (except Agently and System Settings which are only un-actable) | Target protected app | dist/mac/command-policy.js SECRET_APPS, BLOCKED_BUNDLES | Observed | mac |
| AG216 | Permissions and approvals | Never types passwords, passcodes, one-time/2FA codes, CVV, card number, IBAN or SSN; also detects them when spelled key by key across several calls (last 64 chars tracked, 32 places) | Typing step | dist/mac/policy.js RunTyped; command-policy.js SECRET_ENTRY | Observed | mac |
| AG217 | Permissions and approvals | Never presses Cmd+Q, Cmd+Opt+Esc, Cmd+Shift+Delete (Cmd+Delete in Finder), power or eject | Key step | dist/mac/command-policy.js refusedKeys | Observed | mac |
| AG218 | Permissions and approvals | Never chooses menu items Quit, Force Quit, Log Out, Shut Down, Restart, Sleep, Lock Screen, Move to Trash, Empty Trash, Delete Immediately/Permanently, Erase | Menu step | dist/mac/command-policy.js REFUSED_MENU_ITEM | Observed | mac |
| AG219 | Permissions and approvals | File access only inside home; hidden files/folders and ~/Library refused (except iCloud Drive and CloudStorage); secret locations (.ssh .aws .gnupg keychains cookies mail messages browser profiles 1Password .env files etc.) refused with "holds credentials or private app data" | File path in action | dist/mac/paths.js homeRefusal; command-policy.js SECRET_PATHS | Observed | local |
| AG220 | Permissions and approvals | Missing path gets "Did you mean …" suggestions (edit distance, up to 3) and never leaks secret names | Wrong path | dist/mac/paths.js nearest, refuseLookalikeFolder | Observed | local |
| AG221 | Permissions and approvals | Screen elements that look secret (secure field, names like password/token/api key/recovery phrase) are withheld from what the agent reads; text inputs under 60 px high flagged as typed values | Read screen | dist/mac/secret-words.js withheld | Observed | mac |
| AG222 | Permissions and approvals | Mac is one-at-a-time: a second agent waits ("<name> is using this Mac…"), FIFO, lease 20 s after last call, released when the run ends | Two agents | dist/mac/hold.js | Observed | mac |
| AG223 | Permissions and approvals | "Always allow" grants listed per app name and revocable | Settings | dist/mac/grants.js | Observed | mac |
| AG224 | Permissions and approvals | Command classifier: destructive commands (sudo, rm, kill, launchctl, shutdown, chmod, security, defaults, osascript, git push --force/reset --hard/clean/branch -D, curl piped to sh, npm publish, brew uninstall, writes to /dev) are flagged | Shell command from agent | dist/command-policy.js DESTRUCTIVE_COMMAND | Observed | local |
| AG225 | Permissions and approvals | Only ls pwd which date whoami sw_vers uname mdfind without shell syntax, globs or paths outside home/secret count as read-only and can run without asking | Read-only command | dist/command-policy.js readOnlyCommand | Observed | local |
| AG226 | Permissions and approvals | AppleScript that escapes to shell/terminal/ObjC bridge/JavaScript is detected and treated as script escape | Script step | dist/command-policy.js scriptEscapes | Observed | mac |
| AG227 | Permissions and approvals | An agent run whose grant snapshot fails verification falls back to read-only Mac mode, marked unverified | Bad grant | dist/agent-grants.js localServersOf | Observed | local |
| AG228 | Permissions and approvals | Turning on agent use of the Mac shows a warning dialog "Let your agents use this Mac?" (default Cancel): only when asked in the member's own private chat, one agent at a time, within each agent's access, switchable off; its text says agents "never click or type in your apps", which contradicts the registered ui.click, ui.set and ui.keys actions, so do not copy the claim | Settings switch | dist/native.js switchConfirmation; dist/mac/registry.js | Observed | mac |

## Agent permission gate

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG229 | Agent permission gate | Per-agent CLI modes off / read-only / ask / full. Off: web search/fetch only, empty working folder; read-only: read, glob, grep, web; ask: full coding toolset with host approval prompts, home reads pre-allowed; full: bypass prompts | Agent Permission setting | runner/dist/runners/modes.js claudeOptions; agentFolder | Observed | local |
| AG230 | Agent permission gate | Same modes mapped per provider: Codex sandbox read-only/never, read-only/untrusted, workspace-write/untrusted with no network, danger-full-access/never; OpenCode per-tool allow/ask/deny maps with task, question and skill denied | Run on Codex/OpenCode | runner/dist/runners/modes.js codexOptions, opencodeOptions | Observed | local |
| AG231 | Agent permission gate | Question card choices once / deny, plus "folder" (project test/run scripts) and "this chat/room" when offered; resumed turns re-apply saved answers | Approval prompt | runner/dist/questions.js choices, constructor | Observed | local |
| AG232 | Agent permission gate | Questions longer than 2000 chars are not asked and the step is refused; title cut at 200; secrets in commands masked in rules | Huge command | runner/dist/questions.js DETAIL_MAX; question-rules.js masked | Observed | local |
| AG233 | Agent permission gate | While one question is unanswered the turn pauses and other steps get "hasn't answered"; identical concurrent asks share one card; decline with note is passed to the agent | Pending approval | runner/dist/questions.js ask, PAUSED | Observed | local |
| AG234 | Agent permission gate | Web content read in a chat marks it tainted: command asks show a warning line, and chat/folder "allow" and full-auto for commands stop applying; tainted chats persisted (last 500) | After web read | runner/dist/questions.js tainted; chat-allows.js MAX_TAINTED; outside-reads.js | Observed | local |
| AG235 | Agent permission gate | Unattended (scheduled) runs: anything needing an every-time ask or sign-in is refused; no card shown | Schedule run | runner/dist/questions.js unattended | Observed | local |
| AG236 | Agent permission gate | "Folder" allow only for npm/pnpm test or run <script> and yarn test in the same real folder; prefix rules for narrow commands (ls cat grep, git status/blame, etc.) | Don't ask again | runner/dist/question-rules.js; folder-rules.js | Observed | local |
| AG237 | Agent permission gate | Chat/room allow is cleared if someone else can drive the chat | Shared room | runner/dist/chat-allows.js othersDrive | Observed | cloud |
| AG238 | Agent permission gate | Hard limits in every mode: never read CLI sign-in files, SSH/cloud/GPG keys, keychains, Apple app data, browser profiles, password-manager vault files, password export files, .env (except example/sample/template), or Agently's own data | Any CLI tool | runner/dist/secret-paths.js; limits.js | Observed | local |
| AG239 | Agent permission gate | Hard limits also refuse sudo/admin, deleting home or disk, erasing/formatting disks, keychain commands, over-nested commands and unreviewed tools; unverifiable call is refused | Command | runner/dist/limits.js messages; keychain-commands.js; cli-tools.js | Observed | local |
| AG240 | Agent permission gate | Agents may not invoke the bundled screen drivers (agent-desktop, cua-driver, peekaboo) directly | Shell call | runner/dist/os-reads.js | Observed | mac |
| AG241 | Agent permission gate | When a CLI ends after a refusal the chat states why (off/read-only/limits/unchecked/said No/unattended) and suggests Retry or changing Permission | Refused turn | runner/dist/step-refusals.js refusedWords | Observed | local |
| AG242 | Agent permission gate | Optional Claude Bash OS sandbox (env flag): denies reading sign-in/app data, limits writes | AGENTLY_CLAUDE_BASH_SANDBOX=1 | runner/dist/runners/modes.js claudeSandbox | Observed | mac |
| AG243 | Agent permission gate | Tool timeout 5 min; browser and held Mac approvals wait up to 24 h | Long approval | runner/dist/runners/modes.js serverTimeoutMs | Observed | local |

## Mac app control

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG244 | Mac app control | Linus reads and reads-aloud the screen, points at a control with its own cursor and caption, finds/opens/moves/saves documents | Voice or chat ask | v0.1.41 (that release removed click/type); later releases restored acting in apps (v0.1.62, v0.1.65) | Documented | mac |
| AG245 | Mac app control | Agents press keys and type only where the app reports which field/control has keyboard focus, never into password, code or card fields | Otherwise nothing typed until agent clicks the exact field | v0.1.62 | Documented | mac |
| AG246 | Mac app control | After a step that can move focus (click, menu, open app) the rest of the planned steps stop and chat shows "Stopped: focus moved" | Agent re-looks before continuing | v0.1.62 | Documented | mac |
| AG247 | Mac app control | Linus and agents do not type into an Apple Mail compose window (Mail does not report the focused field) | Refused | v0.1.62 | Documented | mac |
| AG248 | Mac app control | Private apps (password managers etc.), password exports, hidden files and ~/Library (except iCloud Drive and cloud drives) are never read; password/code fields omitted from window text | Refused/omitted | v0.1.41 | Documented | mac |
| AG249 | Mac app control | Computer-use runs are counted (steps, duration, outcome); only counts and codes sent, never app names or content | Telemetry | v0.1.64 | Documented | cloud |
| AG250 | Mac app control | In Chrome, Linus works through the Claude or ChatGPT browser extension and asks before using a new site | Ask per new site | v0.1.41 | Documented | mac |
| AG251 | Mac app control | "Linus can use this Mac" off means Linus is offered no Mac tools | Toggle | v0.1.48 | Documented | mac |
| AG252 | Mac app control | The agent cursor appears only while an agent is working on this Mac or pointing something out, not for pure questions or file reads | Cursor visibility | v0.1.62, v0.1.45 | Documented | mac |
| AG253 | Mac app control | When macOS refuses something an agent tried, a line under the reply names the permission with a button opening that System Settings page (dock chat: line without button; not yet for ChatGPT file refusals) | Line + button | v0.1.57 | Documented | mac |
| AG254 | Mac app control | "Let agents work with your files" (Settings › Devices › Permissions, also in setup) opens Full Disk Access; after enabling, agents can open files anywhere without per-folder refusals | Button opens pane | v0.1.57 | Documented | mac |
| AG255 | Mac app control | While working on the Mac a click-through, screen-saver-level overlay per display shows each agent's cursor, caption, plan and marks; it is hidden during screenshots (20 ms settle, auto-reveal after 70 s), excluded from Mission Control, visible over full screen apps and follows display changes | Agent acts | dist/mac/visual/mac-visual.js | Observed | mac |
| AG256 | Mac app control | Cursor captions "Thinking…" and "Waiting for the Mac"; finished run stays 1.5 s, failed 4 s, point-at 5 s, then fades 260 ms; click/menu show a ripple, set value a highlight; several agents get separate anchors 300 pt apart 44 pt below the menu bar; idle cursor sits near the pointer (+34,+26) | Agent works | dist/mac/visual/model.js, mac-visual.js | Observed | mac |
| AG257 | Mac app control | Agent cursor is a gradient arrow tinted per agent (default stops #5ce1ff #4f7bff #a45cff #ff5fa8) gliding along curved paths (bundled Cua cursor-motion, MIT); reduced motion makes it appear without gliding and drops fades | Agent moves | dist/overlay/visual.js, cursor-motion.js; model.js motion | Observed | mac |

## Mac control engine

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG258 | Mac control engine | Agents get one tool mac_do (ordered plan of 1-12 catalog actions, optional one-line "say", per step optional "pointer" consent and "effect" send/delete/pay/change/none; plan <=1.3 MB); unknown action or invalid input refuses the whole plan before anything runs | Agent calls tool | shared/dist/mac-app/actions/tools.js; plan.js PLAN_STEPS_MAX | Observed | mac |
| AG259 | Mac control engine | Every catalog action has a risk class read or change (send/delete/pay come from the step effect and the control label); steps stop at first failure or refusal, earlier steps stay done; result reports ok, completed/total, per-step receipt and verified flag | Plan result | shared/dist/mac-app/actions/types.js MAC_RISKS; effects.js; dist/mac/engine.js plan | Observed | mac |
| AG260 | Mac control engine | Each step narrated and reported live (plan.start, step.start with target frame, step.done with receipt and verified, step.fail, plan.done) to the cursor/notch overlay | During plan | dist/mac/engine.js v() events | Observed | mac |
| AG261 | Mac control engine | Verification: the Mac reads the change back where the action has a verifier (verified true) | Change step | dist/mac/engine.js impl.verify | Observed | mac |
| AG262 | Mac control engine | Pressing a control whose label means pay/order, send or delete re-asks "<agent> wants to press X in App" even inside an approved plan; payments ask even in full mode; refused if no way to ask | Click send/pay button | dist/mac/engine.js pressing | Observed | mac |
| AG263 | Mac control engine | Stop/deadline messages: "Stopped: this task was stopped", "Stopped: focus moved" when the member takes the keyboard, deadline message if the caller stopped waiting | Stop | dist/mac/engine.js STOPPED, DEADLINE; actions/keyboard.js KeyboardMoved | Observed | mac |
| AG264 | Mac control engine | Per-run state (element refs, reads, typed text) dropped after idle timeout; refs are only valid from a read in the same task, same app, and unchanged window | Stale ref | dist/mac/engine.js; actions/ui.js READ_AGAIN | Observed | mac |
| AG265 | Mac control engine | Re-reading an unchanged window within 10 s is answered "Unchanged…", third time refused | Agent loops | dist/mac/reads.js UNCHANGED_MAX | Observed | mac |
| AG266 | Mac control engine | After an app-changing plan the Mac appends a fresh read of that window (<=4000 chars) | After plan | dist/mac/engine.js; actions/screen.js AFTER_TEXT_MAX | Observed | mac |
| AG267 | Mac control engine | Missing macOS permission refuses the step with the System Settings path and triggers the guided grant pass | Step needs permission | dist/mac/engine.js PERMISSION_GRANTS | Observed | mac |
| AG268 | Mac control engine | Keyboard/paste safety: never types or pastes into password/code/card fields; refuses when it cannot tell what holds the keyboard, when a menu is open, or when a tab/newline would move on or submit mid-plan; options are chosen not typed | ui.set / ui.keys | dist/mac/drivers/delivery.js; actions/ui.js | Observed | mac |
| AG269 | Mac control engine | Nothing under Agently's own notch is clicked or pointed at | Target under notch | dist/mac/actions/screen.js, ui.js | Observed | mac |
| AG270 | Mac control engine | Two UI engines: agent-desktop (default) with cua-driver fallback, plus native helper and zsh; screenshots re-encoded JPEG quality 70 with capped edge | Engine choice | dist/mac/host.js; drivers/engines.js | Observed | mac |
| AG271 | Mac control engine | Jobs mode tools: mac_job (plain words, up to 2000 chars; reads, plans, acts, checks, up to 8 plans, asks after 3 no-change rounds "Can I use your screen?" / "is stuck"), mac_read, mac_undo (last change once); one job per task | Realtime/voice task | dist/mac/jobs/tools.js, jobs.js JOB_PLANS_MAX, JOB_STUCK_ROUNDS | Observed | mac |
| AG272 | Mac control engine | Local MCP server for CLI agents on 127.0.0.1 random port, bearer per run, rejects any Origin header or foreign Host; tools refused after the task ends | CLI agent connects | dist/mac/local-server.js | Observed | local |
| AG273 | Mac control engine | Cloud relay: Mac long-polls (25 s) /desktop/requests and runs plans/release sent by cloud agent, max 4 in parallel, activity log of last 50, result PATCHed back; unknown kinds answered "does not support that request" | Cloud Jarvis uses Mac | dist/mac/relay.js | Observed | cloud |
| AG274 | Mac control engine | "Glance": front app, window title, browser tab URL/title, visible page text and element under pointer for voice/chat context; own app and private apps have titles blanked | "What is this?" | dist/mac/glance.js | Observed | mac |

## Mac actions

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG275 | Mac actions | The 0.1.65 desktop engine registers exactly 15 actions: screen.read, screen.point, files.find, files.latest, files.read, files.open, files.move, files.save, ui.click, ui.set, ui.keys, ui.menu, ui.scroll, ui.wait, app.open; all other apps are driven through generic read/click/type on their windows | Any Mac task | dist/mac/registry.js MAC_ACTION_IMPLS; shared/dist/mac-app/actions/catalog/index.js | Observed | mac |
| AG276 | Mac actions | screen.read: accessibility map of an app window with refs like @s8f3k2p9:e12, large windows as outline with region reads via root; image:true adds a screenshot (announces "Linus looked at your screen.") | Read | catalog/screen.js; dist/mac/actions/screen.js | Observed | mac |
| AG277 | Mac actions | screen.point: moves Linus's cursor to a control found by words with a caption; never clicks | "Where is X?" | catalog/screen.js; dist/mac/actions/screen.js | Observed | mac |
| AG278 | Mac actions | ui.click by ref or words; payment controls (Pay, Buy, Checkout) always ask; controls that delete for good (Delete Permanently, Empty Trash, Erase) are never pressed | Click | catalog/ui.js; tools.js | Observed | mac |
| AG279 | Mac actions | ui.set text (replace or append), pop-up/list option, checkbox/switch; never passwords, codes or card numbers | Fill field | catalog/ui.js | Observed | mac |
| AG280 | Mac actions | ui.keys: up to 40 keys in order; tab/return/space/esc/shortcut must be last; never quits or deletes | Keys | catalog/ui.js KEYS_MAX | Observed | mac |
| AG281 | Mac actions | ui.menu by words top-first; ui.scroll by direction and steps; ui.wait for words or change (default 10 s, max 60) | Menu/scroll/wait | catalog/ui.js WAIT_MAX_S | Observed | mac |
| AG282 | Mac actions | app.open by name in background; front:true takes focus and only when allowed | Open app | catalog/ui.js | Observed | mac |
| AG283 | Mac actions | Acting is backgrounded (user keeps pointer, keyboard, front app); greyed-out control fails fast; steps needing the real pointer fail unless pointer:true with consent | During act | shared/dist/mac-app/actions/tools.js; dist/mac/actions/ui.js | Observed | mac |
| AG284 | Mac actions | A plan ends early (ok, "moved") after a step that changes the window (click, menu, open, option, tab/return/shortcut); agent continues from the returned window | Multi-step | tools.js; dist/mac/actions/keyboard.js | Observed | mac |
| AG285 | Mac actions | files.find: Spotlight by words in names and text or pattern; files.latest: recent/Downloads newest, partial downloads left out | Find | catalog/files.js; dist/mac/actions/files.js | Observed | mac |
| AG286 | Mac actions | files.read: PDF (page range), Word, RTF, HTML, text, Markdown, CSV, up to 20000 chars, no OCR; password-export-looking content withheld | Read file | catalog/files.js; actions/files.js PASSWORD_HEADER | Observed | mac |
| AG287 | Mac actions | files.open opens documents/media/folders; apps, scripts, installers, links and web pages are only revealed | Open | catalog/files.js | Observed | mac |
| AG288 | Mac actions | files.move never replaces and new extension must be a document type; files.save makes new .txt/.md/.rtf/.docx/.html only, never replaces; there is no delete or trash action | Move/save | catalog/files.js | Observed | mac |
| AG289 | Mac actions | Legacy action names (ui.type, ui.choose, ui.toggle, ui.press, screen.see) kept for plans from older cloud agents | Old plan | shared/dist/mac-app/actions/catalog/legacy.js | Observed | mac |
| AG290 | Mac actions | App work prefers a connected tool/web connector over driving the Mac; a request naming a private app is refused by name | "Email X" | shared/dist/mac-app/actions/tools.js | Observed | mac |
| AG291 | Mac actions | A larger 116-action catalog (Calendar, Mail, Messages, Notes, Reminders, Slack, Safari, Chrome, Music, Zoom, Office, PDF, system, shell, AppleScript) and matching modules ship in the bundle but are not registered by the desktop engine | Dead/legacy code | shared/dist/mac/catalog; dist/mac/actions/*.js not required by registry.js | Inferred | mac |

## Agents and providers

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG292 | Agents and providers | An agent on a Claude plan that starts a fresh Claude Code waits and restarts once if Agently's tools aren't ready; if still not, chat says so with next steps | Never answers without skills | v0.1.65 | Documented | local |
| AG293 | Agents and providers | Grok-plan agents use their skills | Skills applied | v0.1.65 | Documented | local |
| AG294 | Agents and providers | The model picked in a chat holds for every reply there (including spoken ones for Mac agents); a new chat starts on the last picked model; Linus's quick default only until a model is picked | Sticky model | v0.1.65 | Documented | local |
| AG295 | Agents and providers | Claude usage read unanswered shows "Usage not available yet" (not zero limits) and keeps retrying | Heading and Settings | v0.1.65 | Documented | cloud |
| AG296 | Agents and providers | Claude agents keep one running Claude Code process per chat across messages | Faster follow-ups | v0.1.64 | Documented | local |
| AG297 | Agents and providers | A message to a Mac agent that may see the screen is sent immediately; screen read runs alongside (previously up to 1.5 s blocking); cloud agents get no screen look | No delay | v0.1.64 | Documented | mac |
| AG298 | Agents and providers | A mid-reply failure names the program and what happened (e.g. closed partway) with "Try again"; Retry carries on from where it stopped; quit/update mid-reply shows as stopped not failed | Error row | v0.1.64 | Documented | local |
| AG299 | Agents and providers | ChatGPT plan agents can use GPT-6.3 Astra via Agently's tested Codex 0.177.3; own Codex older than 0.177.1 hides Astra | Model list | v0.1.64 | Documented | local |
| AG300 | Agents and providers | An OpenAI API key offers GPT-6.3 Astra, GPT-6.2 Sol, GPT-6.1 Terra, GPT-6 Luna | Model list | v0.1.64 | Documented | cloud |
| AG301 | Agents and providers | "Warn me first" near-limit warning fires once per limit window, across restarts | One notification | v0.1.64, v0.1.50 | Documented | local |
| AG302 | Agents and providers | The near-limit warning arrives even when no window is open (schedule running) | Notification | v0.1.50 | Documented | mac |
| AG303 | Agents and providers | OpenCode model menu omits models it cannot drive; a chat set to one says why | Menu filter | v0.1.64 | Documented | local |
| AG304 | Agents and providers | Google AI account-verification demand is shown with Google's steps, not as agent reply | Error | v0.1.64 | Documented | cloud |
| AG305 | Agents and providers | Model menu: top three models per plan (led by recommended on this Mac) plus current; "Show all"; one search across all plans; description on hover; opens scrolled to current | Menu | v0.1.63, v0.1.61 | Documented | cloud |
| AG306 | Agents and providers | Linus model menu has "Where it works" toggle This Mac / Cloud with a line under it; Effort is a slider under the picked model | Menu | v0.1.61 | Documented | cloud |
| AG307 | Agents and providers | A used-up plan shows exactly one card naming plan, limit and reset day/time in user's language and timezone | Card | v0.1.63, v0.1.48 | Documented | local |
| AG308 | Agents and providers | Weekly-limit reached: agent asks how to go on and says when it resets | Card | v0.1.45 | Documented | local |
| AG309 | Agents and providers | Grok on Mac via Grok Build: Set up installs; sign in with Grok/X plan by shown device code, or xAI API key (used only while no plan signed in); only for agents assigned to it; runs in its own sandbox away from sign-ins and Agently data; limits not shown | Settings › Plans and keys | v0.1.62 | Documented | mac |
| AG310 | Agents and providers | Google AI plan via Antigravity CLI; only for agents assigned to it, never other plans' work | Set up row | v0.1.62 | Documented | mac |
| AG311 | Agents and providers | Each plan sets itself up in its own row: install tested copy if missing, then sign in (Claude, ChatGPT, Google AI) without leaving page; pending sign-in shows "finish in your browser" with "Cancel" | Plans and keys | v0.1.62 | Documented | local |
| AG312 | Agents and providers | With a cloud computer, Claude/ChatGPT/OpenCode rows show "Connect", signing in on Mac and cloud in one dialog; success after brief not-ready shows ready; failure says why with "Try again" | Dialog | v0.1.62 | Documented | cloud |
| AG313 | Agents and providers | A plan row shows which copy it uses: Agently's tested copy (with "Remove") or own installation (found or "Choose installation"); uses own only if at a tested version, else own tested copy alongside; newer tested versions download in background and switch between replies | Row | v0.1.50, v0.1.62 | Documented | local |
| AG314 | Agents and providers | Several Claude accounts: chat model menu lists each under "Cloud" by email; a Mac-only account says so with "Add to Cloud" | Menu | v0.1.64 | Documented | cloud |
| AG315 | Agents and providers | Removing a Claude/ChatGPT account moves its agents to the single remaining account; agents never move between Macs on their own; removing a Claude account deletes its sign-in from Keychain | Accounts | v0.1.48, v0.1.58 | Documented | mac |
| AG316 | Agents and providers | Signed-out account: model menu names it with "Sign in"; a turn stopped for it names the account and where to sign in ("Claude is signed out on your Mac" / different account) | Menu + error | v0.1.58, v0.1.59 | Documented | local |
| AG317 | Agents and providers | Expired Claude sign-in asks to sign in again instead of failing the turn; accounts are checked rarely, nothing starts in brief sleep wakes, Claude Code never killed while renewing; a sign-out is reported once | Stability | v0.1.58 | Documented | local |
| AG318 | Agents and providers | Claude sign-in expiry is shown in Settings › Plans when 2 weeks or less away ("Sign-in ends <day time>") | Settings | v0.1.61 | Documented | cloud |
| AG319 | Agents and providers | Usage shows share of each plan left, per account with bar and reset time; rings on model chip; fills shortly after launch | Settings + chip | v0.1.46, v0.1.53 | Documented | cloud |
| AG320 | Agents and providers | OpenCode provider: API key, GitHub Copilot sign-in, or local model; Copilot monthly usage shown; installs itself; Free plan uses OpenCode free models with nothing to connect (may be used for training) | Settings | v0.1.50 | Documented | cloud |
| AG321 | Agents and providers | OpenRouter key saved + agent paid with Agently credits: menu keeps "OpenRouter" heading explaining it is only for BYO-key agents, with "Use your API key" | Menu | v0.1.62 | Documented | cloud |
| AG322 | Agents and providers | Claude Code 2.1.326+ is required to pass access tokens privately; older own copy is replaced by Agently's | Tokens not in process list | v0.1.59 | Documented | local |
| AG323 | Agents and providers | Claude Code 2.1.328 / Codex 0.170.0 were bundled pins at 0.1.52 (Codex later 0.177.3); downloads after update in background, ChatGPT may show installing for minutes | Model list | v0.1.52, v0.1.64 | Documented | local |
| AG324 | Agents and providers | Images pasted/attached reach Linus on own Claude/ChatGPT plan | Answer uses image | v0.1.42 | Documented | local |
| AG325 | Agents and providers | Screenshots/documents sent from Mac app reach cloud-computer agents | Attachment arrives | v0.1.62 | Documented | cloud |
| AG326 | Agents and providers | When a Mac agent can't finish a reply, Linus says why instead of a generic failure | Message | v0.1.56 | Documented | local |
| AG327 | Agents and providers | Stop works on ChatGPT (keeps partial text) and OpenCode (even while starting; warns model may still finish on plan) | Stop button | v0.1.45, v0.1.61 | Documented | local |
| AG328 | Agents and providers | Stop is shown while an agent waits on helper agents, survives reload, and ends the work and helpers | Button | v0.1.62 | Documented | cloud |
| AG329 | Agents and providers | In a cloud-agent chat up to 3 of your messages run concurrently, each with own Stop; a 4th waits with a "Waiting: 3 of your tasks are running" line; rooms, Support, document chat and Mac/cloud-computer agents answer one at a time | Concurrency | v0.1.62 | Documented | cloud |
| AG330 | Agents and providers | Own-plan: a new request in a chat waits for the previous reply and says it is waiting | Waiting line | v0.1.43 | Documented | local |
| AG331 | Agents and providers | Each sent message is started once, only by the window that sent it, with its files | No duplicate replies | v0.1.45 | Documented | local |
| AG332 | Agents and providers | A sent message appears immediately and stays in place; a failed reply sits under its message | Chat rendering | v0.1.64 | Documented | cloud |
| AG333 | Agents and providers | Work for an agent that moved (Mac to cloud) while waiting ends saying where the agent works now | Message | v0.1.62 | Documented | cloud |
| AG334 | Agents and providers | Turns from phone/browser start immediately (no 2 s wait for a window) | Latency | v0.1.60 | Documented | cloud |
| AG335 | Agents and providers | A chat on this Mac continuing right after a turn retains that turn's context | Memory continuity | v0.1.59 | Documented | local |
| AG336 | Agents and providers | An agent stops retrying a connected app that fails the same way after a few tries and says so | Message | v0.1.61 | Documented | cloud |
| AG337 | Agents and providers | Long results from custom MCP servers are read in parts, not truncated | Paging | v0.1.64 | Documented | local |
| AG338 | Agents and providers | Five providers: Claude Code ("Your Claude plan"), Codex ("Your ChatGPT plan"), OpenCode models, Antigravity ("Your Google AI plan"), Grok Build; each runs through its own CLI/SDK on this Mac on the member's subscription or key | Pick model plan | runner/dist/runners/plan-ids.js; dist/local-agent.js LABELS | Observed | cloud |
| AG339 | Agents and providers | Per-plan state ready/signed_out/error with issue text; disconnect (refused while a reply runs) and connect are remembered; plan cannot be used when disconnected | Settings > Plans and keys | dist/local-agent.js planStatus, disconnect | Observed | local |
| AG340 | Agents and providers | Accounts: several per provider, default account and per-agent account, add/sign-in/cancel/remove; Agently signs in only its own isolated Claude/ChatGPT accounts and requires the Mac's personal account signed out where relevant | Add account | runner/dist/runners/claude.js, codex.js; dist/runner-accounts.js; preload localAgent | Observed | cloud |
| AG341 | Agents and providers | Sign-in flows: Claude and ChatGPT browser login time out after 5 min, Antigravity 5 min, Grok device code ("Enter CODE on xAI's page") 15 min, OpenCode provider OAuth/API key 15 min; provider key entry for OpenCode/Grok | Sign in | runner/dist/runners/*-auth.js; grok.js SIGN_IN_MS | Observed | cloud |
| AG342 | Agents and providers | Errors classified: signed_out, usage_limit (with reset time and session/week/month/model scope), rate_limited, model_unavailable, provider_unreachable (incl. untrusted certificate), account_unverified (Google age check link), cli_exited, cli_timed_out, tool_server_failed, failed (detail cut at 280) | Failed turn | runner/dist/runners/errors.js explain | Observed | local |
| AG343 | Agents and providers | Usage meters per account: Claude 5-hour, week, per-model week; Codex primary/secondary windows; OpenCode Copilot premium requests; Grok period/credits/spending cap; held 4 min | Plans and keys | runner/dist/runners/usage.js; grok-account.js; opencode-auth.js | Observed | cloud |
| AG344 | Agents and providers | Each provider program ("harness") is a pinned, integrity-checked download kept by Agently; installed, own copy or user-chosen executable accepted only after a compatibility check; rollback to previous kept; "Agently no longer runs <name> <version>" when retired | Install program | runner/dist/runners/harness.js, pins.js, harness-download.js | Observed | local |
| AG345 | Agents and providers | Signed, updatable list of allowed program versions fetched from a GitHub release every 6 h (first 15 s), max 256 KB; rejected lists fall back to built-in | Background | dist/harness-updates.js | Observed | cloud |
| AG346 | Agents and providers | Kept sessions reuse: idle 10 min closes a session; Claude kept max 2 for 60 min; Codex threads max 8 for 60 min; prewarm of last-used plan | Follow-up message | runner/dist/runners/claude.js, codex.js IDLE_MS; dist/local-agent.js prewarm | Observed | local |
| AG347 | Agents and providers | Session id stored per user+account+workspace+conversation (max 500); resuming with a different account or Mac fails "was started with a different account or on another Mac" | Resume | dist/run-sessions.js; runner-state.js MAX_SESSIONS; local-agent.js session_mismatch | Observed | local |
| AG348 | Agents and providers | Stop aborts the run; message "Stopped." or "Stopped. The model may still be finishing on your plan…"; Codex 5 s, OpenCode 5 s, Grok/Antigravity 3 s grace | Stop button | runner/dist/runners/errors.js STOPPED_STILL_RUNNING; *.js STOP_GRACE_MS | Observed | local |
| AG349 | Agents and providers | Each run is claimed with the server and heartbeats every 20 s; run lost/taken over aborts it; partial reply kept when a plan limit cuts it off | Long turn | runner/dist/run-worker.js BEAT_MS; errors.js typedTurnEnd | Observed | cloud |
| AG350 | Agents and providers | Signing out gives a 60 s grace before all runs, sessions and held Mac control are torn down; switching workspace/account aborts immediately | Sign out | dist/local-agent.js SIGNED_OUT_GRACE_MS, setMember | Observed | local |
| AG351 | Agents and providers | Mac sleep is held off while runs/commands are active | Long task | dist/process-awake.js; keep-awake.js | Observed | mac |
| AG352 | Agents and providers | Run events streamed to the UI (token, done, error with code, question cards); turn log line per turn with timings and outcome, no content | During turn | dist/local-agent.js; turn-log.js | Observed | local |
| AG353 | Agents and providers | Voice turns use a plan chosen among ready ones within 1.5 s status check | Voice question | dist/local-agent.js voicePlan, VOICE_STATUS_MS | Observed | local |
| AG354 | Agents and providers | Company proxy that inspects TLS: ChatGPT can't be used; others ask IT to install the certificate | TLS error | runner/dist/runners/errors.js | Observed | local |
| AG355 | Agents and providers | OpenCode settings changed by another program or a permission answered outside stop the run and reset; admin-managed settings or disk without folder permissions block OpenCode | Tamper | runner/dist/runners/errors.js, opencode.js | Observed | local |
| AG356 | Agents and providers | Desk/scheduled and cloud-queued turns are picked up by long poll (25 s) and run on a ready plan; unattended ones cannot ask | Schedule fires | dist/desk-pickup.js | Observed | cloud |
| AG357 | Agents and providers | Agent files made during a run are copied to the member's Files (save_files tool over a loopback bearer-token MCP server that rejects browser Origin and foreign Host): 20 named per call, 50 copied per run, 100 MB per file; leftovers copied next run | Agent makes files | dist/files-server.js; local-agent-files.js; runner/dist/work-files.js | Observed | cloud |

## Background commands

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG358 | Background commands | A Claude agent on this Mac can start a long command and reply while it runs; chat shows "Still running" with "Leave running" and "Stop"; Mac stays awake | Card | v0.1.59 | Documented | mac |
| AG359 | Background commands | On end, one note in chat: finished, failed, stopped, or stopped after 60 minutes; "Leave running" keeps it past that; at most 3 at once; quitting stops them and says so; the agent does not auto-continue | Note | v0.1.59 | Documented | local |
| AG360 | Background commands | Background commands do not run shell startup files; tool settings (nvm, pyenv, Java, Go, Homebrew, language) are still read from them; other variables such as tokens never reach commands | Clean env | v0.1.60, v0.1.59 | Documented | local |
| AG361 | Background commands | To find tools Agently reads PATH additions from startup files without executing them; mise, fnm, conda, nvm, MacPorts tools found | Tool discovery | v0.1.59 | Documented | mac |
| AG362 | Background commands | Agent can start a long shell command that outlives the reply: runs detached in its folder, clean env without AI-provider/Agently variables, log file kept to newest 5 MB (rotates past 10 MB), member sees and can stop it, told when it ends (completed/failed/stopped/cap/quit) | Agent starts server/build | dist/background-commands.js | Observed | local |
| AG363 | Background commands | Heartbeat 20 s; 60 min time cap lifted when the member chooses "Leave running" (also in the release notes); SIGTERM then SIGKILL after 5 s; on quit all killed and reported; on next launch leftover processes are recognised by start time and killed | Quit/relaunch | dist/background-commands.js | Observed | local |

## MCP servers

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG364 | MCP servers | Custom MCP servers at localhost, over Tailscale, or LAN can be added in Settings › Connections with optional Bearer token; saved "This Mac only"; token stays in Keychain, never sent to Agently | Connect Custom MCP | v0.1.59, v0.1.57 | Documented | mac |
| AG365 | MCP servers | Plain http only on the Mac itself or Tailscale; LAN requires https; macOS local-network prompt explains why | Validation | v0.1.59 | Documented | mac |
| AG366 | MCP servers | This-Mac MCP servers are used only by your own chats with Claude Code and OpenCode agents on this Mac, on Ask or Full access; not Read only, schedules, chats others can steer, or cloud agents; not ChatGPT | Scoping | v0.1.57, v0.1.59 (ChatGPT exclusion stated at 0.1.57; 0.1.59 says "agents on this Mac") | Documented | local |
| AG367 | MCP servers | "This Mac only" MCP list shows right after app reload | List | v0.1.61 | Documented | local |
| AG368 | MCP servers | Mac-local MCP servers: only addresses reachable from this Mac (localhost, LAN, Tailscale); public addresses refused; plain http only for loopback or Tailscale; Bearer token sealed in keychain; 4 s check lists tool count with specific errors; not offered in unattended or other-people-driven runs | Add server | dist/local-mcp.js; shared/dist/mac-app/local-mcp.js | Observed | local |

## Agent browser

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG369 | Agent browser | Agent browser works while Agently is covered, minimized or in menu bar (needs window visible when VoiceOver runs); unreachable click/key is refused not reported done | Browser | v0.1.58 | Documented | mac |
| AG370 | Agent browser | Returning to an agent's browser shows page as left without reload; new page opens empty with address bar focused | Browser | v0.1.58 | Documented | local |
| AG371 | Agent browser | Forms stay usable after typing; checkbox/option selected state visible; date/time fields accept values | Browser tools | v0.1.58 | Documented | local |
| AG372 | Agent browser | Agent takes its browser only when first needed; second task waits its turn; a stuck step gives up after 30 s | Browser | v0.1.45 | Documented | local |
| AG373 | Agent browser | Each agent (or room) has its own persistent browser profile (partition per workspace+user+agent/room) rendered in an embedded view, hidden 1024x768 until shown; all site permission requests (camera, mic, location, devices) are denied | Agent browses | dist/browser/partitions.js; controller.js | Observed | local |
| AG374 | Agent browser | Only public HTTPS sites: rejects http, credentials in URL, single-label, localhost/.local/.internal/.test and private IPs; every request's DNS answers must all be public (rebinding guard); through a local proxy | navigate_page | runner/dist/browser/policy.js, network.js | Observed | local |
| AG375 | Agent browser | Tools: navigate_page, history back/forward, take_snapshot (accessibility tree with uids, editable values omitted), click, fill, press_key (navigation keys/Space/Enter only), upload_file, take_screenshot (viewport/element/full page), download_file, get_page_text (markdown, paged), save_pdf, wait_for (<=25 s), scroll_page, list_console_messages, ask_sign_in | Agent tool call | runner/dist/browser/tools.js; dist/browser/sign-in.js | Observed | local |
| AG376 | Agent browser | Read-only agents can read pages but never click, type, press, upload, download or save PDF; ask mode holds form submission for approval ("Submit a form on <site>") | Mode | dist/browser/step-gate.js; runner/dist/browser/tools.js | Observed | local |
| AG377 | Agent browser | Passwords, one-time codes, card fields and tokens are never filled; screenshot/PDF refused when such a field is filled; embedded frames captured blank | Sensitive page | runner/dist/browser/tools.js, capture.js | Observed | local |
| AG378 | Agent browser | ask_sign_in: card "Sign in to <host> in this agent's browser" with Take over; member signs in by hand then "I've signed in"; refusal note passed back; not possible in scheduled runs; extra warning for Google sign-in in embedded browser | Site needs login | dist/browser/sign-in.js | Observed | local |
| AG379 | Agent browser | Upload only from the agent's own folder: no hidden/credential/linked/>100 MB files; ask mode asks with file, size and site | upload_file | runner/dist/browser/transfers.js | Observed | local |
| AG380 | Agent browser | Downloads saved to downloads/ in agent folder, never opened; max 100 MB, 20 per task; screenshots+PDFs 100 per task; partial names; staged uploads kept 24 h | download/save | runner/dist/browser/transfers.js | Observed | local |
| AG381 | Agent browser | Full-page capture capped 16000 px high | fullPage | runner/dist/browser/capture.js | Observed | local |
| AG382 | Agent browser | New tabs from a page are not shown (agent told URL); popup windows allowed one at a time, further opens focus it or are denied | window.open | dist/browser/policy.js; controller.js | Observed | local |
| AG383 | Agent browser | Idle pages closed after 10 min; busy wait 2 min; fewer free views reclaimed oldest first | Many agents | dist/browser/controller.js IDLE_MS | Observed | local |
| AG384 | Agent browser | Member can watch, take over, clear an agent's or room's browser data (confirm dialog "Clear this agent's browser data?"), sign out agent browsers from settings | Browser pane | dist/browser/controller.js; preload macSettings | Observed | mac |
| AG385 | Agent browser | JavaScript dialogs intercepted; if blocked the member is told "Open my Browser so I can answer it"; works while off screen | alert/confirm/prompt | dist/browser/on-screen.js | Observed | local |
| AG386 | Agent browser | Browser is served to CLI agents as a loopback MCP server with a random per-run path (body <=512 KB, 200 threads) | Agent run | dist/browser/server.js | Observed | local |
| AG387 | Agent browser | Owner checks: run refused if member left workspace, agent archived/moved, or not on this Mac (cached 60 s) | Run start | dist/browser/owner-check.js | Observed | cloud |

## Vault (hardware keys)

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG388 | Vault (hardware keys) | "Vault" desk keys: per-Mac keys (routine key signs API requests; presence key needs Touch ID/password) kept via native vault-peer add-on in the keychain; Mac enrols by challenge, shows state none/waiting(pairing code)/ready/unavailable; refreshed on a timer; only in packaged builds | Settings › Vault | dist/vault-desk.js; vault-desk-keys.js | Observed | mac |
| AG389 | Vault (hardware keys) | Vault card: separate always-on-top 360 px window (height 140-420) with Set up / Approve / Remove; shows other Mac's label, workspace, added time and pairing code ("Approve only if the other Mac shows this code"); button disabled for a quiet period after it appears; requires local-presence authentication; blocked while an agent holds the Mac (computer use) | Approve Mac | dist/vault-card.js | Observed | mac |
| AG390 | Vault (hardware keys) | Signed desk requests carry deskId, timestamp, random nonce, Ed/EC signature over method+path+body hash, origin bound; server clock offset corrected within a bound; mismatched origin/user refused | API calls | dist/vault-desk.js sign, clockRefused | Observed | cloud |
| AG391 | Vault (hardware keys) | Step-up key: a second Keychain key used to confirm sensitive actions with presence; register/confirm IPC; public key submitted with signed challenge; removed when server says unknown | "Confirm it's you" | dist/step-up-key.js | Observed | mac |
| AG392 | Vault (hardware keys) | Desk runs: queued agent turns from the server are picked up by this Mac only if signed by the desk (signers passed to pick-up) | Cloud-initiated turn | dist/main.js deskSigners | Observed | cloud |

## Vault secrets for agents

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG393 | Vault secrets for agents | Named secrets (A-Z0-9_ names) are never shown to the model: agent runs `agently-secret run NAME[,NAME] -- '<command>'` or `agently-secret list`; only offered in ask/full mode for supported runners when the run has a vault key | Command needs key | runner/dist/vault-turn.js; vault-helper.js | Observed | local |
| AG394 | Vault secrets for agents | Broker on a per-user socket checks a per-run ticket, that the caller process belongs to that run, runs the command in its own scratch folder under an OS sandbox, fetches values from server /vault/use with desk signature | Secret command | runner/dist/vault-broker.js, vault-fetch.js, vault-sandbox.js, vault-peer.js | Observed | local |
| AG395 | Vault secrets for agents | Command output is scrubbed of secret values (including base64 forms); if output can't be checked the command is stopped; stdin buffered <=8 MB | Output | runner/dist/vault-scrub.js; vault-broker.js | Observed | local |
| AG396 | Vault secrets for agents | Vault refused when the agent's mode can't run commands or Claude's own sandbox is in use off macOS | Off/read-only | runner/dist/vault-command.js | Observed | local |

## Needs you and notifications

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG397 | Needs you and notifications | Everything waiting on you is gathered at top of agent list with what and since when | List | v0.1.44 | Documented | cloud |
| AG398 | Needs you and notifications | A schedule's questions (command, approval, question) are one Needs you item, also on Canvas and notch list, opening as its card; notified when waiting; schedule page shows it near top | Item | v0.1.64 | Documented | cloud |
| AG399 | Needs you and notifications | Memory's questions (e.g. possible promise) wait in Needs you, same kind share one row ("3 possible promises"); at most 3 per day | Item | v0.1.62 | Documented | cloud |
| AG400 | Needs you and notifications | "<Tool> sent you an agent" item with "Open" | Item | v0.1.61 | Documented | cloud |
| AG401 | Needs you and notifications | Needs you says "Schedule stopped" only when truly stopped | Item | v0.1.59 | Documented | cloud |
| AG402 | Needs you and notifications | With the phone app, "One place at a time": phone quiet while you're at the Mac; gets everything when away, locked or asleep | Settings › Notifications | v0.1.65 | Documented | cloud |

## Notifications, quiet hours, presence

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG403 | Notifications, quiet hours, presence | Banners are silent, titled "Agently"; generic text unless "notification details" on (then up to 180 chars); click opens the right item | Event | dist/native.js notify | Observed | mac |
| AG404 | Notifications, quiet hours, presence | Routing: paused = held; locked = banner unless quiet hours; Agently frontmost = in window; questions (and cards when allowed) go to the notch if shown; else banner unless quiet hours | Event | dist/native.js noticePlace, NOTCH_DRAWS | Observed | mac |
| AG405 | Notifications, quiet hours, presence | Events come from a server-sent event stream (/notifications/stream, reconnect 5 s) plus polling of unread notifications and pending decisions (first 100); more than 3 old pending decisions collapse into "N decisions are waiting for you."; dedupe (2000 ids), replay window 24 h for decisions | Background | dist/native.js startStream, poll, handle | Observed | cloud |
| AG406 | Notifications, quiet hours, presence | Kinds: decision ("A decision needs your attention"), schedule needs input, schedule finished, schedule needs attention, local folder needs attention, plan warning, account signed out, question ("An agent is asking before it goes on.") | Events | dist/native.js | Observed | cloud |
| AG407 | Notifications, quiet hours, presence | Questions: immediate notice if a banner can show; otherwise a follow-up after 2 min if still unanswered | Ask | dist/native.js questionWaiting, QUESTION_NOTICE_AFTER_MS | Observed | mac |
| AG408 | Notifications, quiet hours, presence | Turning "use this Mac" on shows a warning dialog (default Cancel) explaining scope (see/point/find/read/open/move/save files; no clicks or typing at that switch level; only your private chat, one agent at a time) | Toggle | dist/native.js switchConfirmation | Observed | mac |
| AG409 | Notifications, quiet hours, presence | Desktop preferences file is written 0600 atomically; script execution and browser control flags forced false | Save | dist/native.js write | Observed | local |
| AG410 | Notifications, quiet hours, presence | Presence reported to the server is "see,act" when use-this-Mac on else none; idle/locked reported | Heartbeat | dist/native.js presence, idle | Observed | cloud |

## Schedules

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG411 | Schedules | Schedules show same status as agent: Working, Waiting for your Mac, Stuck with Retry, "Skipped: your Mac was away" | Status | v0.1.59 | Documented | cloud |
| AG412 | Schedules | "Run now" waits for the Mac even if scheduled times are skipped while away; if no Mac takes it Needs you says so with "Retry" | Button | v0.1.59 | Documented | cloud |
| AG413 | Schedules | Ask in chat to run a schedule now: starts with no card unless already running (told) | Chat | v0.1.62 | Documented | cloud |
| AG414 | Schedules | Ask for a schedule in a room; card names room; "Share and create" shares with others in it | Card | v0.1.62 | Documented | cloud |
| AG415 | Schedules | Several runs of one schedule stopping on the same plan limit are reported once | Message | v0.1.64 | Documented | cloud |
| AG416 | Schedules | A private schedule run on own plan leaves no conversation; each reply kept on the run | Run history | v0.1.64 | Documented | cloud |

## Rooms

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG417 | Rooms | Several agents and teammates share one conversation; lead splits work, hands out, reports | Room | v0.1.44 | Documented | cloud |
| AG418 | Rooms | Room on This Mac works in own folder and own browser; agents take turns with browser | Room | v0.1.50 | Documented | mac |
| AG419 | Rooms | Room Access row (Read only / Ask / Full) for all agents, per-member and Linus override under Members; owner only; existing rooms start at lowest of agents' settings; shared room or other people's messages always asks | Room Settings | v0.1.58 | Documented | cloud |
| AG420 | Rooms | Decline a room card, "Tell the room why" saves a lesson in room Memory weighed below rules and approval requirements; Status shows "How its work lands" (approved as asked this week and 28 days, lessons) | Card | v0.1.63 | Documented | cloud |
| AG421 | Rooms | "Room rules" in room Memory, followed every turn, editable by all members, version history | Room Memory | v0.1.61 | Documented | cloud |
| AG422 | Rooms | Customer support team has weekly Monday review proposing rules on one approvable card; team updates show and create added schedules on "Update" | Schedule | v0.1.63 | Documented | cloud |
| AG423 | Rooms | Ask Linus to change a room: one card listing all changes; only owner changes lead/location/access/goal; anyone in room can add agent; card never grants full access, shares, or removes members | Card | v0.1.62 | Documented | cloud |

## Marketplace and import

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG424 | Marketplace and import | Marketplace hires ready-made agents and teams; choose capabilities before start | Marketplace | v0.1.44 | Documented | cloud |
| AG425 | Marketplace and import | "Import an agent": paste GPT/Gem/Grok instructions or pick files/folder (skill zip, Claude Code agent, Claude export, AGENTS.md, SOUL.md, CrewAI, Hermes, OpenClaw, Copilot); preview shows what came across and why not; starts in Ask; choose apps | Import | v0.1.60 | Documented | cloud |
| AG426 | Marketplace and import | An external MCP tool can send itself as an agent; link valid 7 days, only for you, opens preview | MCP | v0.1.60 | Documented | cloud |
| AG427 | Marketplace and import | Long knowledge files become numbered pages; over-long ones say cut; hire sheet lists what didn't come across before "Open"; over-long documents say so at top | Import | v0.1.61 | Documented | cloud |
| AG428 | Marketplace and import | "Find my agents": with consent reads recent Claude Code/Codex chats on this Mac (own chats only, counts) and suggests up to 3 agents (or a team in a room); keeps previously found names, skips hired jobs; step progress bar with time estimate; waits while offline; "Run in background" shows progress in menu bar Working list | Setup/menu | v0.1.50, v0.1.47, v0.1.58 | Documented | mac |
| AG429 | Marketplace and import | Without Claude/ChatGPT connected, chat titles, opening lines and folder names are sent once to Agently's Claude and not stored | Privacy | v0.1.50 | Documented | cloud |
| AG430 | Marketplace and import | Import agents from another tool: member picks a Hermes folder, OpenClaw workspace or Claude Code agents folder; bounded scan (depth 8, 20,000 entries, skips node_modules/__pycache__), key names only counted up to 20 | Import agent | dist/agent-files.js; agentFiles.pick | Observed | local |

## Brain and connectors

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG431 | Brain and connectors | Linus and agents read/search Gmail, reply in thread; mail needing you enters Needs you; consent asks read + drafts | Gmail | v0.1.64 | Documented | cloud |
| AG432 | Brain and connectors | Previously connected Gmail shows "Sends only" with "Reconnect" in Brain › Sources; multiple accounts via "Add another account" | Sources | v0.1.64 | Documented | cloud |
| AG433 | Brain and connectors | Mixpanel remembers its project and states service-account limits; unconnectable apps: Linus suggests custom connector | Connector | v0.1.64 | Documented | cloud |
| AG434 | Brain and connectors | "Choose documents" (Notion, Confluence, Dropbox, Coda, Drive with full access): browse/search/tick then "Add to Brain"; unreadable docs say why; empty Notion page says "Pick the pages inside it" | Chooser | v0.1.61, v0.1.62 | Documented | cloud |
| AG435 | Brain and connectors | Connected local folder holds up to 100,000 items; limit is plan Brain storage; picker shows storage left and names unlisted subfolders; single docs 50 MB, images 3.75 MB; full storage pauses sync until "Resume" | Folder sync | v0.1.41 | Documented | cloud |
| AG436 | Brain and connectors | A stored-but-unreadable file is not re-sent every scan; moved/renamed synced folder says so in plain words | Sync | v0.1.54, v0.1.51 | Documented | local |
| AG437 | Brain and connectors | Import of past AI chats: finds local Claude Code (~/.claude/projects) and Codex (~/.codex/sessions) .jsonl transcripts, skips chats a program started, reads at most 2,000 chats / 256 MB per file, offers to summarise them on the member's chosen plan with progress and stop | Onboarding or Brain import | dist/chat-history.js; chats:read, chats:stop, ai-history:* | Observed | local |
| AG438 | Brain and connectors | Memory questions from the server are answered by a local plan in the background at most 60 per 5 h window, pausing 60 min on a limit and 15 min on plan trouble, giving way to the member's own work | Background | dist/memory-asks.js TURNS_PER_WINDOW, LIMIT_PAUSE_MS, PLAN_PAUSE_MS | Observed | cloud |

## Folder sync to Brain

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG439 | Folder sync to Brain | Choose a folder (native dialog); preview inventory returns files, unsupported count, over-limit reasons and unlisted folders when truncated; preview token valid 30 min; connect with a selection of directories/files (at least one) | Connect folder | dist/folders.js PREVIEW_TTL_MS; sync.js inventory; folder-selection.js | Observed | cloud |
| AG440 | Folder sync to Brain | Scan skips hidden names, symlinks, node_modules/vendor/dist/build/coverage; ".pages" package folders are reported to export; unsupported formats listed with reason | Scan | dist/sync.js EXCLUDED, inventory | Observed | local |
| AG441 | Folder sync to Brain | Root identity (device+inode, realpath) checked; if replaced/unavailable no cloud copies are removed; each file opened O_NOFOLLOW and re-stat'ed, retried if changed during read | Scan | dist/sync.js requireOriginalRoot | Observed | local |
| AG442 | Folder sync to Brain | Upload only changed files (size:mtime:inode stamp if older than 5 s, then SHA-256; server "unchanged" check avoids bytes); pause after 4 indexing files per pass; upload timeout 30 s + 1 s per 50 KB | Sync | dist/sync.js request; folder-unchanged.js | Observed | cloud |
| AG443 | Folder sync to Brain | Deletions are mirrored only after a second scan agrees; excluded ("deleted from Brain") files stay excluded until restored; original never changed | Delete | dist/sync.js deleteDocument, restoreDocument | Observed | cloud |
| AG444 | Folder sync to Brain | Storage limit pauses all folders with "Storage limit reached. Free up Brain storage or upgrade, then choose Resume." | Quota | dist/sync.js STORAGE_PAUSE | Observed | cloud |
| AG445 | Folder sync to Brain | Folder can trigger a chosen active agentic schedule when its content fingerprint changes (min 60 s between attempts, idempotent request id, disables itself on 401/403/404/402/422) | Folder routine | dist/sync.js setRoutine, triggerRoutine | Observed | cloud |
| AG446 | Folder sync to Brain | Server can queue file writes into a connected folder: relative, non-hidden paths only; .md/.markdown/.txt (<=1 MiB inline) or .pdf/.docx/.xlsx/.pptx (<=20 MiB from trusted https storage origin); no overwrite unless asked; symlinked dirs refused; atomic temp-file rename; result reported back (max 20 per poll) | "Save to folder" | dist/sync.js validWritePath, writeRequested, applyWrites | Observed | cloud |
| AG447 | Folder sync to Brain | "Open"/"Reveal in Finder" original only for files that are still inside the connected root | Document menu | dist/sync.js original; folders.js "desktop:original" | Observed | mac |
| AG448 | Folder sync to Brain | Disconnect removes local record and asks server to delete the source copies | Disconnect | dist/sync.js disconnect | Observed | cloud |
| AG449 | Folder sync to Brain | Folder state file written 0600 in 0700 dir, atomically, per API base | Persist | dist/sync.js save; main.js folders-<hash>.json | Observed | local |

## Files export

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG450 | Files export | Save export: basename only, <=50 MiB, types .md .txt .pdf .docx .xlsx .csv .pptx, extension must be kept; text export <=2 MiB to .md/.txt; written 0600 without following links | Download | dist/files.js | Observed | local |

## Mac settings, storage, quit

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG451 | Mac settings, storage, quit | Mac settings keys and defaults: ask before quit on; Dock count on; quiet hours none; notch width 100% (80-130) height 100% (100-125); notch live on; at rest "agently" (or "jarvis"); notch on other displays on; haptics on; notch cards on; notch shown on; auto download "auto" (or manual); install when idle on; app icon graphite (graphite, paper, harbor, umber, dusk, sage); plan warnings on | Settings | dist/mac-settings.js MAC_SETTINGS_DEFAULTS | Observed | local |
| AG452 | Mac settings, storage, quit | Quiet hours are start/end minutes of day, may cross midnight; banners held | Settings | dist/mac-settings.js inQuietHours | Observed | local |
| AG453 | Mac settings, storage, quit | Notification pause values: off, 1 hour, tomorrow (09:00 next day), forever | Settings | dist/mac-settings.js pauseUntil, tomorrowMorning | Observed | local |
| AG454 | Mac settings, storage, quit | Permission rows: accessibility, microphone, screen, full disk, notifications; "allow" starts the guided grant flow, notifications opens the System Settings pane | Settings › Permissions | dist/mac-settings-ipc.js | Observed | mac |
| AG455 | Mac settings, storage, quit | Keep awake modes off / plugged_in / battery / both (default off), using a prevent-app-suspension blocker re-evaluated on AC/battery change | Setting | dist/keep-awake.js; native.js prefs.keepAwake | Observed | mac |
| AG456 | Mac settings, storage, quit | Storage screen measures browsers, app, runner copies, logs (du, 60 s) and free disk; can clear only unused runner copies and logs/caches | Settings › Storage | dist/storage.js storageParts, clearStorage | Observed | local |
| AG457 | Mac settings, storage, quit | Per-agent and per-room browser profiles are listed and can be signed out | Settings | dist/mac-settings-ipc.js "agent-browsers", "room-browsers" | Observed | local |
| AG458 | Mac settings, storage, quit | Quit with local work running asks "Quit Agently?" listing up to 3 jobs (+N more), "Cloud agents keep working", with "Don't ask again"; restart variant "Quit & Reopen" | ⌘Q | dist/quit.js confirmQuit, QuitGuard | Observed | mac |
| AG459 | Mac settings, storage, quit | SIGTERM/SIGHUP/SIGINT quit cleanly and force-exit after 15 s; local runs get 3 s to stop | Kill | dist/quit.js quitOnSignals, stopLocalRuns | Observed | local |
| AG460 | Mac settings, storage, quit | If macOS quits the app for a permission change during onboarding it relaunches itself | Quit & Reopen | dist/quit.js reopenAfterOutsideQuit; main.js q.reopenDue | Observed | mac |
| AG461 | Mac settings, storage, quit | Quit that hangs past the deadline records which windows stayed open and reports it at next start; web UI can read it once | Next launch | dist/quit.js QuitRecord, registerLastQuit | Observed | local |
| AG462 | Mac settings, storage, quit | "Local work" list (voice session, Mac plans with n of m, replies per plan, folder syncs) refreshed every 1 s; drives the offline line, updater idle wait and quit prompt | Background | dist/local-work.js; main.js | Observed | local |

## Errors, logs, offline

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG463 | Errors, logs, offline | Main-process crashes, unhandled rejections, child/renderer process loss, preload errors and unresponsive windows are reported (max 30 per session, batches of 10 every 3 s, 5 retries 30 s apart, pause 10 min on 429), with tokens, JWTs, emails, URL queries and home folder names scrubbed; posted to /client-errors with app and OS version | Crash | dist/error-reports.js, process-errors.js | Observed | cloud |
| AG464 | Errors, logs, offline | Logs rotate by truncation at 1 MB (sign-in.log, turn log) and record timings/outcomes rather than content | Turns | dist/log-file.js, turn-log.js | Observed | local |
| AG465 | Errors, logs, offline | Plan warnings at <=10% left ("low") and 100% ("out") per plan and window (5 h session, week, model, month); once per window even across restarts (last 50 remembered); text includes reset time | Usage read | dist/plan-warnings.js WARN_LEFT_PERCENT | Observed | local |
| AG466 | Errors, logs, offline | Plan usage is re-checked every 2 minutes | Background | dist/main.js PLAN_CHECK_MS | Observed | cloud |
| AG467 | Errors, logs, offline | Network online state is polled every 5 s for the notch | Offline | dist/main.js setInterval setOnline | Observed | local |

## IPC surface (window.agentlyDesktop bridge)

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG468 | IPC surface (window.agentlyDesktop bridge) | browser: open, layout, command, hide, prepare, onState, rooms (embedded agent browser panes) | Web UI calls | dist/preload.js | Observed | local |
| AG469 | IPC surface (window.agentlyDesktop bridge) | dock: preferences, set preferences, displays, pins, set pins, events, interactive, menu open, open/close chat, chat agent, open in app, talk | Web UI/dock | dist/preload.js | Observed | mac |
| AG470 | IPC surface (window.agentlyDesktop bridge) | updates and app facts: state, check, download, install, cancel restart, state events; app version, last quit reason, whats-new pending/all/seen | Settings | dist/preload.js | Observed | local |
| AG471 | IPC surface (window.agentlyDesktop bridge) | window chrome: hidden title bar flag, full screen state, glass on/off with change events, attention badge, reports-at-Mac | Web UI | dist/preload.js | Observed | mac |
| AG472 | IPC surface (window.agentlyDesktop bridge) | shortcuts: list, set, recording mode; open external limited to https://connect.nango.dev | Settings | dist/preload.js | Observed | mac |
| AG473 | IPC surface (window.agentlyDesktop bridge) | localAgent: runners, accounts (add, sign in, cancel, remove, default, per agent), provider keys and sign-in, choose program, connect, disconnect, install, uninstall, run, cancel, show folders, don't-ask-again list | Web UI | dist/preload.js | Observed | local |
| AG474 | IPC surface (window.agentlyDesktop bridge) | macSettings: get/set, notch locked, change events, pause/set pause, open notification settings, permissions and allow, storage and clear, agent and room browsers with sign out, test card, relaunch, model | Settings | dist/preload.js | Observed | mac |
| AG475 | IPC surface (window.agentlyDesktop bridge) | localMcp: list, add, remove, takes-token; vault: desk, open card, changes; step-up: keys, confirm, register | Settings | dist/preload.js | Observed | mac |
| AG476 | IPC surface (window.agentlyDesktop bridge) | voice: configure, state, enable, activate, cancel, open, update, finish, timings, engine, events, and "ear" start/send/stop/events | Voice | dist/preload.js | Observed | mac |
| AG477 | IPC surface (window.agentlyDesktop bridge) | stage (show, remove, agents, look), onboarding, AI history (reader, notes, jobs), chats read/stop, agent files pick | Web UI | dist/preload.js | Observed | local |
| AG478 | IPC surface (window.agentlyDesktop bridge) | files and session: save file, export text, set session, folders, context, preferences, assistant activity/permissions, open privacy settings, glance, open original, show agent/room folder, navigate, take open path, show main, hide launcher, open auth, link scheme, note sign-in, Google/Apple sign-in | Web UI | dist/preload.js | Observed | local |
| AG479 | IPC surface (window.agentlyDesktop bridge) | Separate narrow bridges exist for card, notch island, pill, stage, setup, orb, update window, vault card and Mac visual overlay windows | Overlay windows | dist/preload.js and *-preload.js | Observed | mac |

## Legacy code shipped but not wired

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| AG480 | Legacy code shipped but not wired | A polling "DesktopAssistant" (server-requested fs/shell/AppleScript/UI tools under observe/act/control switches), a Jarvis setup window, screenshot-and-offline-draft capture, companion and pointer overlay ship in the bundle but no loaded module requires them; do not treat as 0.1.65 behaviour (inferred from static require search only) | None | dist/assistant.js, setup.js, capture.js, companion.js, pointer.js, stage.js | Inferred | local |

## Limits

| Item | Value |
|---|---|
| Main window | 1320x900, minimum 900x650 |
| Mac plan | 1 to 12 steps, plan up to about 1.3 MB; ui.keys up to 40 keys; ui.wait default 10 s, max 60 s |
| Browser | 1024x768 hidden view; full page capture 16,000 px; wait_for 25 s; transfers 100 MB; 20 downloads and 100 screenshots/PDFs per task; idle page closed after 10 min |
| Background commands | at most 3 running at once (release note); 60 min cap unless "Leave running"; log rotates past 10 MB, keeps newest 5 MB; SIGKILL 5 s after SIGTERM; heartbeat 20 s |
| Provider sessions | warm session idle 10 min; Claude keeps 2, Codex 8, max age 60 min; 500 stored session ids |
| Provider sign-in | Claude, ChatGPT, Antigravity 5 min; Grok device code and OpenCode 15 min |
| Run plumbing | heartbeat 20 s, stream flush 300 ms, sign-out grace 60 s, desk/relay long poll 25 s |
| Harness list | every 6 h (first after 15 s), 30 s timeout, 256 KB; download timeout 15 min |
| Agent files | 20 named per save call, 50 copied per run, 100 MB per file |
| Exports | text 2 MB; documents 50 MB |
| Chat history import | 2,000 chats, 256 MB per file, 2 readers at once, 12 min read timeout |
| Memory asks | 60 turns per 5 h; pause 60 min on limit, 15 min on plan trouble |
| Notch motion | spring 260/32.25 over 460 ms; fade out 120 ms, in 220 ms; hover open 160 ms, close 320 ms |
| Agent cursor | done 1.5 s, failed 4 s, point 5 s, fade 260 ms, capture auto-reveal 70 s |

## Not established

- Anything about the remote web screens (layout, copy, flows) beyond what release notes state.
- Runtime behaviour: nothing was launched, so window positions, animations and permission prompts are read from code, not seen on a Mac.
- The server side: what schedules, rooms, memory asks, approvals and the cloud relay do on the server.
- Whether the legacy modules (assistant, setup, capture, companion, pointer, stage) can be reached by any dynamic path; a static require/import search found none.
- What the native helpers do internally. Only names, file types and embedded permission strings were read; jarvis-speech and agently-native behaviour is known only from the JavaScript that calls them.
- A check of the "basis quote" mechanism named in legacy shared Mac tool text: no code on the desktop path enforces it.
- A "scripts allowed" switch in the desktop app: not found (script actions are not registered in the desktop engine).
- Entitlements of the main app binary and its code signature were not examined.
