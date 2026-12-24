# settings

## use

```json
{
 "tried": [
  {
   "row": "B11 Profile",
   "what": "Name, call-me, role, time zone, photo, keyboard shortcut, activity grid. Edit, undo, reload, restart, Tab, Enter and Escape.",
   "result": "works",
   "seen": "Changes were kept after reload and restart, including a long name with accents and an emoji. An empty name was blocked. Too-big, non-image and empty photos were refused in plain words. A valid photo, Remove and Undo worked. The new shortcut opened the notch. Focus went back to the Edit button after Save and Escape."
  },
  {
   "row": "B11 / B Appearance",
   "what": "Five looks, accent and four text sizes, on six pages, with pictures, an automated contrast and cut-text check, reload and restart",
   "result": "partly",
   "seen": "Everything was kept, with no contrast failures and no sideways scrolling on the pages checked. In Light the default accent swatch is almost invisible. The Tinted option was not tried."
  },
  {
   "row": "B11 Notifications",
   "what": "Pause menu, quiet hours with custom times, banners, what notifies, finish sound, count on the app title, then reload",
   "result": "partly",
   "seen": "All were kept. With a stand-in browser notification a finished job showed a banner and played a sound. The title showed (1) while an approval waited and cleared after I said no. Several save messages show internal names."
  },
  {
   "row": "B11 Devices",
   "what": "Ask before quitting, Brain as files, choose folders, clear logs, measure again",
   "result": "works",
   "seen": "Each did what it says and was kept after restart. A reload during a running job raised the browser's leave question. A relative folder path was refused."
  },
  {
   "row": "B11 Mercury, How agents run, Connected agents",
   "what": "Effort, send with Command+Enter, show steps, browser choice, calendar export and address, run setup again",
   "result": "partly",
   "seen": "The settings applied and were kept. The calendar address answered 200. Setup opened already filled in (I did not go past the first window). After a restart 'Thinks with' showed only Local tools (see findings)."
  },
  {
   "row": "B11 Notch and Agent dock",
   "what": "Switches, width and height sliders by keyboard, rest logo, dock side, size, show and hide, then reload",
   "result": "works",
   "seen": "All were kept. Dependent controls are disabled when the notch is off. The floating 'Above other apps' button opened nothing in this headless browser."
  },
  {
   "row": "B11 Models and keys (Q02 without a key)",
   "what": "Find the local model, add, test and remove a server with no key, invalid addresses, the on-device-only question, restart",
   "result": "fails",
   "seen": "The local server worked end to end. The Allow once and Cancel buttons do nothing. An invalid address is treated as a remote host. After a restart the page said no model was found."
  },
  {
   "row": "B11 Workspace and Who decides",
   "what": "Rename, logo, website, teams, delete team, refund rule, away date, invalid values",
   "result": "partly",
   "seen": "Saved and kept, with empty values refused and deletes asking first. The away date is off by one day when the profile time zone differs from the computer's."
  },
  {
   "row": "B11 Connections, Secrets, About, Report a problem, Record of actions, Usage",
   "what": "Opened each page and its windows",
   "result": "partly",
   "seen": "Pages and windows opened. Usage counts matched activity (3 runs, 57 tokens). No sign-in was made and no secret value was typed. About shows licences only."
  },
  {
   "row": "B11 Privacy export",
   "what": "ZIP, one workspace's JSON download, save everything to a folder with good and bad paths",
   "result": "works",
   "seen": "Both downloads had the expected contents. The folder export held the notes and records. Empty, relative, missing and inside-notes paths were refused."
  },
  {
   "row": "B11 Full backup and restore",
   "what": "Turn on, recovery key, back up, restore into an empty copy with wrong, cut and good files and keys, restore an export ZIP",
   "result": "partly",
   "seen": "The good restore brought back chat, profile and settings after restart. Wrong and damaged files were refused clearly. Two Escapes close the recovery key window. The first-run screen offers no restore."
  },
  {
   "row": "B11 Nightly backups page",
   "what": "Restore, cancel restore, restore applied at restart, going back with the 'Before a restore' copy",
   "result": "works",
   "seen": "Each worked. The only sign that a restore is pending is a short toast and a line inside the Backups window."
  },
  {
   "row": "B11 Account: sign out and delete",
   "what": "Sign out in the main copy; delete the account in the second, disposable copy",
   "result": "works",
   "seen": "Sign out asked first, then showed 'You're signed out', and a restart brought everything back. Delete needed the typed address, then showed 'This local session has ended'. After the server was really restarted the copy showed Welcome."
  },
  {
   "row": "Q Keyboard only",
   "what": "Appearance, Notifications and Profile with Tab, arrows, Enter, Space, Escape; back, forward, reload on settings addresses",
   "result": "partly",
   "seen": "All controls were reachable and usable. Back, forward and reload stayed on the right page. Focus is lost after picking from the Pause menu. The search box focus ring is faint."
  },
  {
   "row": "Q Screen reader names",
   "what": "Read the accessibility tree of all 17 settings pages for unnamed controls",
   "result": "partly",
   "seen": "No unnamed control. Some names repeat without saying what they act on: Edit x4 on Profile, Add key x8 on Models, Off/Less/Usual/More x4 on How agents run, Connect x84 on Connections. No real screen reader was used."
  },
  {
   "row": "Q Narrow windows",
   "what": "900x700, 700x700 and emulated 390x844",
   "result": "partly",
   "seen": "900 and 700 were fine. At 390 the pages are reachable, with some clipped labels at the largest text size and a settings list with no icons and flush text."
  },
  {
   "row": "C / Q Search and language",
   "what": "Settings search and Command+K with plain words; looked for a language setting",
   "result": "partly",
   "seen": "Command+K finds 'dark' and 'theme', but settings search does not. There is no language setting."
  }
 ],
 "findings": [
  {
   "title": "The Allow once and Cancel buttons of the on-device question do nothing",
   "severity": "blocks",
   "steps": "Settings > Models and keys > Add a server. Enter http://models.invalid/v1, press Save, then click Allow once or Cancel (or focus one and press Enter).",
   "expected": "Allow once sends this one request; Cancel closes the question.",
   "seen": "The window stays open. Only Escape works, and that means No. So while on-device only is on, nothing that needs this yes can be allowed. Seen on two tries, by click and by Enter.",
   "picture": "$SCRATCH/use/settings/shots/54-allow2.png",
   "where": "apps/desktop/src/shell/ui.js:201 cancels every submit, including the form method=dialog in apps/desktop/src/mercury/ask.ts:13",
   "repair": "In ui.js:201 skip forms whose method is 'dialog' (or have ask.ts call box.close(value) on button click). Test: run askOnce with the shell's ui.js loaded, click each button, expect the promise to resolve true and false. The current ask-once test does not load ui.js."
  },
  {
   "title": "Pressing Escape twice closes the recovery key window, and the key is never shown again",
   "severity": "blocks",
   "steps": "Settings > Privacy > Full backup > Set up, choose a folder, turn it on. When 'Your recovery key' appears, press Escape two or three times.",
   "expected": "The window stays until 'I have written it down' is pressed.",
   "seen": "The window closes. Backups are on, with a key the person may never have copied, and no backup made yet. Seen twice in Chrome; the Mac app's WebKit was not tested.",
   "picture": "$SCRATCH/use/settings/shots/31-key.png",
   "where": "apps/desktop/src/shell/full-backup.js:48 (showKey, close:false) and apps/desktop/src/shell/ui.js:155 (oncancel; Chrome ignores preventDefault on a repeated Escape)",
   "repair": "While a close:false dialog is open, preventDefault the Escape keydown (or set closedby='none', or reopen on close). Test: open the key window, send Escape twice, expect it still open. Also check first-run.js, which uses close:false too."
  },
  {
   "title": "After a restart, Settings says no model was found and offers only Local tools",
   "severity": "wrong",
   "steps": "With a local model server running, quit and reopen Mercury. Go to Settings > Models and keys and wait 8 to 15 seconds, then open How agents run.",
   "expected": "The running model is listed, as the chat composer shows it.",
   "seen": "'No model found. Start Ollama or LM Studio...' and 'Thinks with: Local tools' as the only choice, while the chat composer shows LM Studio. It corrected itself only after a page reload or after I had chatted. Seen after three restarts.",
   "picture": "$SCRATCH/use/settings/shots/70-thinks.png",
   "where": "apps/desktop/src/shell/providers.js:15 (load() never calls findModels) and settings.js runDefaults, which read the model list from the first session answer (crates/local-brain-server/src/crew/people.rs, session)",
   "repair": "Call findModels() and redraw when the Models and keys or How agents run page loads. Test: session lists only 'Local tools', /api/models returns a model, open each page, expect the model listed."
  },
  {
   "title": "The 'Back on' date is saved a day off when the profile time zone differs from the computer's",
   "severity": "wrong",
   "steps": "Computer in America/Bahia, Profile time zone America/Toronto. Settings > Who decides > set yourself away, Back on 2027-01-05.",
   "expected": "Away until January 5.",
   "seen": "'Away until January 4, 10:00 pm'. Choosing 2027-03-10 gave March 9, 10:00 pm.",
   "picture": "$SCRATCH/use/settings/shots/63-away.png",
   "where": "apps/desktop/src/shell/who-decides.js:63",
   "repair": "Build midnight in the profile time zone with the helpers in time.js instead of new Date(v.until+'T00:00'). Test: run with a process zone different from the profile zone and compare the displayed day."
  },
  {
   "title": "A mistyped server address asks to contact it instead of saying it is not an address",
   "severity": "wrong",
   "steps": "Settings > Models and keys > Add a server, type 'not an address', Save.",
   "expected": "A message asking for an address that starts with http:// or https://.",
   "seen": "'On-device only is on. This would contact not an address. Allow it this once?' Seen on two tries.",
   "picture": "$SCRATCH/use/settings/shots/52-allow.png",
   "where": "crates/local-brain-server/src/crew/model_setup.rs:178 (the outbound check runs before the address is validated)",
   "repair": "Parse the address and require http or https with a host before allowed(). Test: POST 'not an address' and expect a validation error, not a 403 question."
  },
  {
   "title": "Save messages show internal names such as 'Transient saved' and 'Dots saved'",
   "severity": "annoying",
   "steps": "Agent dock: switch 'Show agents with new messages' or 'Mark new replies', or move the vertical position. Notifications: 'Say what it's about'. Notch: 'Live in the notch', 'On displays without a notch', 'Hide details'.",
   "expected": "The message names the setting as the screen does.",
   "seen": "'Transient saved', 'Dots saved', 'Dock y saved', 'Detailed saved', 'Live saved', 'Show idle saved', 'Discreet saved'.",
   "picture": "$SCRATCH/use/settings/shots/45-notchopen.png",
   "where": "apps/desktop/src/shell/settings-ui.js:50",
   "repair": "Add the missing keys to the labels map, or use the row's own label. Test: every preference control on every settings page has a label entry."
  },
  {
   "title": "Settings search says 'No matching settings' for words like 'dark'",
   "severity": "annoying",
   "steps": "Settings, type 'dark' in Search settings, then 'download'. Compare with Command+K and 'dark'.",
   "expected": "Look is found, as Command+K finds it.",
   "seen": "'No matching settings.' for dark and download, while Command+K finds Look for dark.",
   "picture": "$SCRATCH/use/settings/shots/18-cmdk-dark.png",
   "where": "apps/desktop/src/shell/settings-search.js:32 (search() ignores the words map at line 14)",
   "repair": "Match the words map in search() too. Test: searching 'dark' returns Appearance."
  },
  {
   "title": "After choosing from the Pause notifications menu, keyboard focus is lost",
   "severity": "annoying",
   "steps": "Settings > Notifications, Tab to Pause notifications, Enter, arrow to 'For an hour', Enter.",
   "expected": "Focus returns to the pause button.",
   "seen": "Focus falls to the page body and Tab starts over. Escape does return focus. Seen twice.",
   "picture": "$SCRATCH/use/settings/shots/42-pause.png",
   "where": "apps/desktop/src/shell/ui.js:193",
   "repair": "Call closeMenu(true), and restore focus after the redraw. Test: pick a menu item by keyboard and check document.activeElement is the opener."
  },
  {
   "title": "The on-device-only switch has three names and is not in Settings",
   "severity": "annoying",
   "steps": "Look for how to allow a cloud model: Settings > Models and keys, then Settings > Privacy.",
   "expected": "One name, and the switch where the message about it appears.",
   "seen": "'Only use models on this computer', 'Only models on this computer' and 'On-device only'. The switch is under Mind, Connections, Models.",
   "picture": "$SCRATCH/use/settings/shots/71-privacy2.png",
   "where": "apps/desktop/src/shell/settings.js (privacy, 'AI and your data') and apps/desktop/src/shell/providers.js (lock line)",
   "repair": "Use one name everywhere and put the switch or a direct link on Models and keys. Test: a copy check that only the one name appears."
  },
  {
   "title": "In the Light look the default accent swatch is white on white",
   "severity": "cosmetic",
   "steps": "Settings > Appearance, choose Light, look at the accent row.",
   "expected": "A visible swatch showing the colour it gives.",
   "seen": "The first swatch is nearly invisible, and the accent it applies is near-black (#242424).",
   "picture": "$SCRATCH/use/settings/shots/16-crop.png",
   "where": "apps/desktop/src/shell/settings.css:65",
   "repair": "Fill the default swatch from the current look's accent, with a border. Test: swatch-to-background contrast in each look."
  },
  {
   "title": "On a phone-width window some labels are cut and the settings list looks bare",
   "severity": "cosmetic",
   "steps": "Window 390x844, text size Largest. Look at the top bar and Brain, then 'Show the list' in Settings.",
   "expected": "Labels fit and the list is padded.",
   "seen": "'Search or ask Merc' is clipped, the Brain '+ Add a source' text overflows its button, and the settings list has no icons and text against the left edge.",
   "picture": "$SCRATCH/use/settings/shots/m-phone.png",
   "where": "apps/desktop/src/shell/phone.css:30 and apps/desktop/src/shell/settings.css:94",
   "repair": "Shorten or ellipsize the search label, let the button wrap, and give the overlay list left padding or keep its icons. Test: no element with scrollWidth greater than clientWidth at 390 and Largest."
  },
  {
   "title": "About shows no version number",
   "severity": "cosmetic",
   "steps": "Settings > About. Also type 'version' in Search settings.",
   "expected": "The version of this copy.",
   "seen": "Only Licences. The search word 'version' leads here but there is none. The licences window also shows build-script text.",
   "picture": "$SCRATCH/use/settings/shots/pg-about.png",
   "where": "apps/desktop/src/shell/settings.js about() and line 78",
   "repair": "Add a Version row. Test: About contains the build's version."
  },
  {
   "title": "Workspace People shows an initial although a profile photo is set",
   "severity": "cosmetic",
   "steps": "Settings > Profile, choose a photo. Then Settings > Workspace, People.",
   "expected": "The photo.",
   "seen": "A circle with 'Z'.",
   "picture": "$SCRATCH/use/settings/shots/57-ws.png",
   "where": "apps/desktop/src/shell/people.js:18",
   "repair": "Draw the member's photo when there is one. Test: a member with a photo renders an img."
  },
  {
   "title": "The Allow once window looks unlike every other window",
   "severity": "cosmetic",
   "steps": "Trigger the on-device question as in the first finding.",
   "expected": "The usual window with a title, padding and primary button.",
   "seen": "No title and no padding; text and buttons sit against the edges.",
   "picture": "$SCRATCH/use/settings/shots/52-allow.png",
   "where": "apps/desktop/src/mercury/ask.ts:4",
   "repair": "Build it with the shared dialog(), which also fixes the first finding if submit is handled. Test: the window has a title and .dialog-body."
  },
  {
   "title": "The model offer card on Models and keys is squeezed against the text and heading around it",
   "severity": "cosmetic",
   "steps": "With a local model found but not yet given to agents, open Settings > Models and keys.",
   "expected": "The same spacing as other cards. Also one dropdown style across pages.",
   "seen": "The on-device paragraph touches the card above its border and 'Your plans' touches it below. Separately, Notifications mixes a custom menu button (Pause) with a native select (Quiet hours).",
   "picture": "$SCRATCH/use/settings/shots/13-models.png",
   "where": "apps/desktop/src/shell/providers.js (plans) with apps/desktop/src/shell/model-offer.js",
   "repair": "Give the offer card the block margin. Test: a picture check with the offer showing."
  }
 ],
 "notTried": [
  "Typing any API key or secret value (my safety rules forbid it), so key rows, Replace and saving a secret are untested.",
  "Connections sign-ins, MCP server programs and connecting apps; anything that reads this Mac's own data.",
  "Turning Hover on, since it would control the Mac; the floating dock and float window could not be shown in headless Chrome.",
  "The real Mac app (WebKit): menu bar, notch, Touch ID, app icon, global keys, system notifications and sound.",
  "A real screen reader; only the accessibility tree was read.",
  "Deleting the main copy's workspace (only the confirmation was seen).",
  "The Tinted agent colours option, and clearing agent browsers (none existed).",
  "Keyboard-only use of pages other than Appearance, Notifications and Profile.",
  "French, Arabic and right-to-left layout: there is no language setting.",
  "The Smaller text size pictures were taken but not all looked at, and not every settings page was checked at 390 wide."
 ],
 "ideas": [
  "Offer 'Bring back from a backup' on the welcome screen, so a new computer can restore without first creating a workspace.",
  "Keep a visible banner while a restore is waiting for a restart, with a Cancel button, instead of a short toast.",
  "Give repeated buttons names that say what they act on, such as 'Add key for OpenAI' or 'Edit role', for screen reader users."
 ]
}
```
