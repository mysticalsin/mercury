# Lane notch

Branch `tony/x-notch`, worktree `target/swarm/ui`.

LANE: the notch and the Mac shell. Goal: Mercury feels like it was made for the Mac.
Files: apps/desktop/src-tauri/src/{windows,tray,shell,lib,startup,shortcuts,notices,commands}.rs, crates/macos-bridge, apps/desktop/src/shell/{notch,native-windows,native-settings,companion,dock}.js with their style, apps/desktop/src/native.ts.
DECISIONS
- Main window: the system's own translucent material behind the top bar, the rail, the lists and the foot bar, with the open chat solid. It is off with Reduce Transparency, in the light look and when a setting turns it off. Text keeps a contrast of 4.5:1. No measurable cost when idle.
- Foot bar: how many agents work, how many things need the person, and the share left of a plan only when the app knows it.
- Notch: several agents' faces and the count of steps, the app an agent is working in, "waiting" said as waiting, and when nothing is left to show, how many things still need the person with a button to open them. Approval cards can be answered there with the same choices, the same five-second wait and the same details as in the chat; if a card does not fit, it opens the chat. Cards do not pop up while the person is presenting or in a full-screen app, except those that need a yes.
- Without a notch a small capsule sits in the menu bar area; an option puts one on every display. The position can also be inside the app window. Display choice falls back to the window's display.
- While the screen is shared or recorded, the notch says only that work is going on. Detect it where macOS gives a public way; otherwise keep the switch and say what it does.
- Menus: a View menu with Show Notch, a Help menu with what is new (docs/user.md or the bundled release notes) and the version. The six icons change the Dock icon at once and the menu bar icon.
- Permissions: after Screen Recording is granted, "Reopen to finish" with a warning when work is running; a stuck permission explains how to remove and add Mercury again; a permission skipped in setup is asked again the first time something needs it.
- Quit question with "Do not ask again"; Undo for the Mac switches; the first time the window closes, a notice inside the app says that Mercury keeps running; keep-awake says plainly when it applies.
- Offer to move to Applications when opened from Downloads or a disk image: only with a yes, never replacing a newer version, and never touching anything else.
- Quick capture in the quick window: save what was typed as a note, or attach a file.
- Links of the form mercury://chat/<id>, page and card open that place in the app and do nothing else.
- Storage page: logs and caches can be cleared; settings only an owner can change are marked.
- Haptic taps on presses in the notch if a public call exists.

## Behaviours

### mac-26 (partly, size M)
Behaviour: The dock can float over other software or sit within the app, in which case it scales with the chosen text size.
Mercury today: The Mac app shows only the above-other-apps position, as fixed text.

### mac-27 (partly, size M)
Behaviour: Display can follow the app window or stay on a chosen screen, falling back to the window's screen when disconnected.
Mercury today: Follows the main window only; no display choice.

### mac-35 (partly, size M)
Behaviour: On the Mac, picking one of six app icons changes the Dock icon immediately while the app runs.
Mercury today: Choice only recolours marks inside the window; no native call changes the Dock icon.

### mac-36 (missing, size S)
Behaviour: The chosen app icon also changes the menu bar icon.
Mercury today: Menu bar icon is one fixed template image.

### mac-66 (missing, size S)
Behaviour: The talk key can be changed, switched off or reset to default.
Mercury today: The quick-ask key is fixed and always registered.

### mac-68 (partly, size S)
Behaviour: The shortcut overview flags any system-wide key that the system or another program has already claimed.
Mercury today: Only a passing message; the list does not keep a not-working mark.

### mac-71 (missing, size M)
Behaviour: Screen Recording (and sometimes file access) shows "reopen to finish" with a Quit and Reopen button that warns about running work.
Mercury today: No pending-restart state or reopen button.

### mac-72 (missing, size L)
Behaviour: Granting from the app brings up a walkthrough at the notch that indicates the control to use and hides while the system settings are up.
Mercury today: Allow only calls macOS or opens System Settings; no guide card.

### mac-73 (missing, size M)
Behaviour: A stuck permission can be reset so macOS asks again, or the app dragged or added into the list.
Mercury today: No reset or drag-into-list help.

### mac-76 (partly, size M)
Behaviour: A permission passed over earlier is requested again when a feature first depends on it.
Mercury today: Microphone and Hover permissions are requested at use or on their page; no general re-prompt card.

### mac-83 (partly, size S)
Behaviour: Changes to Mac settings such as login and keep-awake are announced with Undo.
Mercury today: These native switches change with no notice or Undo.

### mac-85 (partly, size S)
Behaviour: The first time the window closes, a notice says the app is still running.
Mercury today: Shown only if notification permission was already granted.

### mac-87 (missing, size S)
Behaviour: The quit alert has a "don't ask again" checkbox that switches the setting off.
Mercury today: No checkbox in the quit alert.

### mac-90 (partly, size S)
Behaviour: Browser data and coding tool copies are counted as their own kinds of storage.
Mercury today: Kinds cover workspace records; browser data and logs are not measured.

### mac-91 (partly, size S)
Behaviour: Diagnostic and temporary files can be emptied from the storage page; the button is inactive when there are none.
Mercury today: Always says nothing to clear, though diagnostic logs are kept; no clear action.

### mac-93 (partly, size S)
Behaviour: Settings only an owner or admin may change are marked as such.
Mercury today: Non-admins see plain values without an owner or admin label.

### mac-102 (partly, size M)
Behaviour: Cards for actions on the Mac appear in the notch, where the person can answer.
Mercury today: Hover approval cards show only on its settings page.

### mac-117 (partly, size M)
Behaviour: Screens without a cutout get a compact pill at the top; a setting can add it to every other screen.
Mercury today: Only one notch window, on the notched or first display.

### mac-118 (missing, size S)
Behaviour: Haptic feedback taps the trackpad on presses in the notch.
Mercury today: Shown as unavailable in a browser and absent in the Mac app.

### mac-123 (partly, size S)
Behaviour: During a run the notch identifies the outside app in use by its logo and counts completed steps.
Mercury today: Shows the agent face, tool name and step count, not the app logo.

### mac-125 (partly, size L)
Behaviour: Screen sharing is noticed automatically and the notch then reveals only that something is running, with no option to disable this.
Mercury today: Sharing is not detected. There is a manual hide-details switch and an opt-in switch that asks macOS to leave all the app's windows out of captures, which may not work on newer macOS.

### mac-127 (missing, size S)
Behaviour: A View menu item Show Notch also turns it on and off.
Mercury today: App menu has no View menu.

### mac-156 (partly, size S)
Behaviour: Settings show the running version, and About in the menu shows it too.
Mercury today: About shows it; Devices only says local build, no version number.

### mac-157 (missing, size S)
Behaviour: Release notes open from settings and from the Help menu.
Mercury today: No release notes link or Help menu.

### mac-160 (missing, size S)
Behaviour: On first open the app offers to move itself to Applications.
Mercury today: No move-to-Applications offer.

### mac-x5 (missing, size S)
Behaviour: The app menu has a command that opens the notch list.
Mercury today: Neither the app menu nor the menu bar menu has it.

### changelog-26 (missing, size M)
Behaviour: The main window uses macOS translucent glass on the top bar, rail, agent list and foot bar, with the active chat solid.
Mercury today: Main window is opaque; only overlay windows are transparent.

### changelog-27 (missing, size S)
Behaviour: Glass turns solid at once when Reduce transparency is on, and the light look stays solid.
Mercury today: No glass, so no transparency fallback.

### changelog-31 (missing, size M, needs outside service)
Behaviour: Weekly quota remaining for every connected plan is visible in the bar along the bottom.
Mercury today: No plan usage anywhere.

### changelog-193 (missing, size S)
Behaviour: With the list exhausted, the notch states the remaining number of pending items and links to the full view.
Mercury today: Shows no activity or a dismissed list instead.

### changelog-205 (missing, size S)
Behaviour: The View menu has a Show Notch item.
Mercury today: No menu item for the notch.

### changelog-237 (partly, size M)
Behaviour: Active agents appear as avatars by the notch, and exhaustion of quota or credit is announced there.
Mercury today: Shows one face; no several faces or plan-out state.

### changelog-244 (missing, size M)
Behaviour: Opened from the installer or Downloads, the app offers to move into Applications, then closes the installer window.
Mercury today: No move-to-Applications offer.

### changelog-266 (partly, size M)
Behaviour: Narrow indicators flanking the camera cutout signal the agent's current state and show the icon of the app being used.
Mercury today: Shows face, count and tool name; no listening state or app logo.

### changelog-269 (partly, size M)
Behaviour: Reviewable items, for instance outgoing mail, drop down from the notch with actions on them.
Mercury today: Card offers Review only; acting happens in the window.

### changelog-285 (partly, size S)
Behaviour: The person is reminded that a screenshot captures whatever is on screen.
Mercury today: The Screen Recording text says a picture of the window is taken, but nothing warns that everything visible on screen is captured.

### changelog-288 (missing, size S)
Behaviour: Cards do not pop open during voice or on completion; the notch says it needs the person, except Allow cards.
Mercury today: Cards drop automatically when enabled and there is no voice session mode.

### changelog-316 (partly, size M)
Behaviour: A shortcut from any app opens quick capture to ask, search knowledge, or save a note, file or screenshot.
Mercury today: A shortcut window can ask the lead agent; there is no way from it to save a note, attach a picture of the screen, or look things up in knowledge.

### changelog-325 (missing, size M)
Behaviour: Deep links arriving from email, Slack or AI tools land on the specific item inside the app.
Mercury today: No deep-link handling.

### changelog-200 (missing, size M)
Behaviour: A system permission refusal is explained beneath the answer, naming it and linking to the relevant setting.
Mercury today: Only connector syncs name the permission; agent runs do not.

### work-130 (partly, size M)
Behaviour: During screen sharing the notch automatically reduces itself to a bare sign of activity.
Mercury today: Manual switches only: hide notch details, or keep every Mercury window out of screen capture. Sharing is not detected.
