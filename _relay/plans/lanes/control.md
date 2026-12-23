# Lane control

Not started when this was written. Base it on the newest `tony/integration`.

LANE: using the Mac from a chat. Goal: an agent the person trusts with it can do a task in another app while the person watches every step.
Files: crates/local-brain-server/src/crew/{hover.rs,hover/}, crates/hover/src-rust, crates/crew-core/src/computer, a new module for the chat tools, apps/desktop/src/shell/{hover,notch}.js, apps/desktop/src-tauri/src/windows.rs (few lines for the small pointer window), docs/{user,security}.md, docs/rebuild/HOVER.md.
DECISIONS
- It stays off until the person turns it on, for the Mac and for each agent, and only for the person's own private agents in private chats. Everything goes through the one existing gate, its rules and its record.
- Before the first step the agent shows a plan: numbered steps, with those that send, delete, buy or change something marked. Each step still asks, in the chat and in the notch, with "One time" and "No". A risky control that was not in the plan is asked about by its own name.
- Never, with or without a yes: emptying the trash, erasing, closing or quitting apps, passwords, password managers, the Keychain, security panes, Terminal and other shells, login windows.
- Prefer pressing a control through Accessibility, which leaves the person's pointer where it is. Where a control offers no such press, ask before moving the pointer.
- While it works, a small pointer of Mercury's own with a short caption shows where it is, in a window that lets clicks through. It is visible only then, and without motion under Reduce Motion. "Show me where" points at a control without pressing it.
- A step is ticked only after the window was read again and shows the change; otherwise it says that it could not be confirmed.
- The notch shows what is asked and what was just finished.
- A standing yes (work-27) is kept only after the action was confirmed.
- Tests use the existing fake screen; nothing on the real Mac is pressed.

## Behaviours

### mac-95 (missing, size L)
Behaviour: The lead sees the screen and what the person points at, and shows where to click (held back for new users).
Mercury today: Hover reads a window and acts; it never points or guides.

### mac-96 (partly, size L)
Behaviour: The lead and agents use Mac apps from a chat or by voice: click, type, choose, menus, scroll, open apps.
Mercury today: Only typed requests on the Hover settings page; chats and agents cannot use other apps.

### mac-97 (missing, size L)
Behaviour: Actions happen in the background without moving the pointer or leaving the current app, unless the person allows it.
Mercury today: Hover posts real mouse and key events to the window in front.

### mac-99 (partly, size M)
Behaviour: A proposed plan labels the steps that transmit, remove or spend, and a risky control it did not list is confirmed separately by its name.
Mercury today: No multi-step plan card; each step is approved on its own.

### mac-100 (missing, size S, needs owner decision)
Behaviour: Controls that destroy data permanently (emptying the trash, erasing) are never operated, whether by click or keystroke.
Mercury today: Nothing refuses such a control; with a yes it is pressed like any other change.

### mac-101 (partly, size S)
Behaviour: Certain things are off limits on the Mac: credential stores, system security dialogs, command shells, typing secrets and closing applications.
Mercury today: Private apps, terminals and password fields are blocked, but no rule refuses a press on a Quit control; it is only asked about.

### mac-102 (partly, size M)
Behaviour: Cards for actions on the Mac appear in the notch, where the person can answer.
Mercury today: Hover approval cards show only on its settings page.

### mac-x1 (missing, size L)
Behaviour: An optional overlay shows the lead at work in other apps: its own pointer, a short caption and the step list.
Mercury today: Control runs with no window of its own; steps are listed only on its settings page.

### changelog-101 (missing, size L)
Behaviour: The separate agent pointer is visible solely during real activity on the Mac or when indicating something.
Mercury today: No on-screen agent cursor.

### changelog-282 (partly, size L)
Behaviour: On the Mac the agent can see what is displayed, indicate controls with a labelled pointer, and locate, open, relocate and store files.
Mercury today: Hover reads and clicks with approval; no pointing cursor, and file work is limited to project folders.

### changelog-293 (missing, size L)
Behaviour: A cursor of the agent's own shows a short plan and moves to each target with a status line, leaving the person's pointer free.
Mercury today: Steps show in Settings only; no on-screen agent cursor.

### changelog-294 (partly, size S)
Behaviour: Each step is ticked only after the Mac confirms it worked.
Mercury today: Steps are listed live; per-step confirmation not verified.

### changelog-295 (partly, size L)
Behaviour: Works directly with many Mac apps and Shortcuts, using buttons and menus where nothing else exists.
Mercury today: Hover handles opening, windows, settings and clicks; no app-specific or Shortcuts control.

### changelog-297 (missing, size L, needs owner decision)
Behaviour: While the pointer hovers on its target, the notch asks for permission to control the Mac, with one-time, permanent and refuse options.
Mercury today: Approval is in Settings, Hover; no notch card or always allow.

### changelog-299 (missing, size M)
Behaviour: What the agent needs answered and what it just finished from Mac tasks show in the notch.
Mercury today: Hover requests do not appear in the notch.

### work-27 (partly, size S)
Behaviour: A standing yes is kept only once the action is confirmed; failure or a lost reply allows nothing.
Mercury today: The standing yes (commands only) is saved as soon as the command starts, so one that then fails keeps it.
