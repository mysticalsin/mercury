# Hover inside Mercury

Hover controls this Mac from a typed request, and from an agent's private chat (see "From a chat"). Mercury runs its engine as a library (`crates/hover`, Tauri shell off) inside the local server. No Hover window, shortcut, listener or bridge is started.

**Screens.** Settings, Hover: on and off, the request box, live steps, the approval card, Stop, the model, the three macOS permissions, history and delete. Server: `crates/local-brain-server/src/crew/hover.rs` with `hover/gate.rs` (the rules) and `hover/brain.rs` (the models). Routes: `/api/hover/*` behind the same launch token and origin checks as the rest of Mercury; changes arrive as the `hover` event.

**From a chat.** `crates/crew-core/src/mac_tools.rs` holds the tools (`mac_look`, `mac_show`, `mac_plan`, `mac_open`, `mac_press`, `mac_type`, `mac_choose`, `mac_menu`, `mac_scroll`), the plan, the cards and what is never done. `hover/chat.rs` is the host side: it reads the window, hands each approved step to the same `Gate`, writes the same "screen action" row, and reads the window again. Only a person's own private agent with the `Mac` ability, in their private chat, is offered the tools, and only while Hover is on and Accessibility is allowed. A read-only agent gets `mac_look` and `mac_show`.
- A plan comes first. There is no standing yes: each step has its own card ("One time" or "No"), also in the notch.
- A press, a list choice and a menu item go through Accessibility and leave the pointer where it is. A control without a press of its own is pressed with the pointer only after a second card says so. Typing clicks the field, and its card says so. The window worked in is brought to the front, so this is not background work.
- "Confirmed" means the window read again differs, the typed words stand in a field, or the app asked for is in front. A change the step did not cause, such as a clock, also counts as different.
- Mercury's pointer is a click-through panel, left out of captures, shown while a card waits (for 10 seconds) and while the step runs. It does not animate under Reduce Motion. It has a caption, not the step list, which is in the chat.

**Stored.** `<data folder>/hover/<hash of the person>/`: `mercury.json` (on or off, model name), `workspace.sqlite` and `actions.jsonl` (Hover's history, conversation and memories). No keys, no pictures. "Delete what Hover keeps" and closing the account remove it. It is not in the account export yet, and it is a second database next to Mercury's (PLAN.md asks for one).

**Pictures of the screen.** To read words that are drawn rather than listed, Hover takes a picture of the window in memory. It never writes it to disk, keeps it or sends it.

**Outside addresses.** Only the model chosen for Hover, reached through Mercury's model registry with keys from `guard::secrets`. It receives the request and the text Hover read in a window, never a picture. With On-device only on, a model that is not on this Mac is refused before anything is sent. Hover's own HTTP client points at a closed local port, it opens no web address itself, and it sends no telemetry. A click you approve in a browser makes the browser load what it would for your own click.

**Approvals and limits.**
- Off until turned on. macOS is asked for a permission only when "Allow…" is clicked.
- Every click, keystroke, drag, shortcut, app launch, window change and Mac setting shows the exact action, the app, the window title, what stands beside the control and the display. It covers that one action and expires after 45 seconds. Title, page address, every control and word read, field values, focused control and clipboard must be the same after the yes, so a window that keeps changing (a clock, a feed) makes the yes out of date. Only the window on top, belonging to the app in front, is read, and the read is dropped when either changed under it. In a browser, the address is taken from the focused window, and nothing is read unless that window, by its window number, is the one on top. A window action also goes to the window that was shown, by its number. A paste takes plain text only and shows its length. Enter, Space and paste need a known focused control, which the card names. There is no "always allow". Scrolling and switching to another app ask once per request and app. A card cannot be answered for 0.7 seconds after it appears.
- The first change to dark or light mode makes macOS ask to let Mercury control System Events. The card says so.
- Nothing is read without Accessibility, or when a window could not be read to the end, because a protected field could not be ruled out.
- A no, Stop, turning Hover off, quitting, or Escape twice ends the request, also when pressed before the run has begun. Mouse or keyboard use pauses it; Resume carries on. Turning Hover off removes the input monitor. Stop and off put back the accessibility settings Hover switched on in other apps.
- Never read or touched: password managers it knows and Keychain Access, the Passwords pane of System Settings, Notes, terminals, script editors and code editors with a built-in terminal, Mercury's own window, private browser windows, web password vaults it knows (by page address; a vault you host yourself has an address Hover cannot know, so it is not recognised), windows with a password or protected field. Apps are recognized by bundle id.
- Banking, payment and brokerage pages and apps are not read or controlled: known banks and payment services (by site and by bundle id), endings only banks can register, and pages whose title or address clearly says online banking. **No list is complete.** A bank Hover does not know, under a name that does not say what it is, is read like any other page. Do not leave one in front while Hover works.
- A clipboard marked as concealed, transient or generated (what password managers set) is not read or shown, and Hover's paste is refused. While it is so marked, or holds no text at all (a picture only), Hover also refuses to click or double-click a control whose name has the word Paste, Coller, Colar, Pegar, Einfügen, Incolla or Dán, and to press Enter or Space on one that has the keyboard. Not covered: a paste control with no name or another name, one in another language, a click placed by position on words read from the picture whose word is not one of these, a drag, and whatever an app does with the clipboard on its own after another click. A password copied from an app that does not mark it looks like any text.
- Web apps added to the Dock by Safari, or installed from Chrome, Edge, Brave or Chromium, follow the browser rules, and are not read when their address cannot be known.
- Pausing holds every change, window moves, opening and hiding apps and Mac settings included. A window action applies to the window that was shown, or to none. Stop during a drag lets the button go where the drag began.
- A page is judged by where it really comes from: `blob:`, `view-source:`, `filesystem:` and Firefox reader addresses by the address inside them. A page whose origin cannot be known (`data:`, `about:blank`, an unknown kind of address) is not read.
- Window titles of a browser are passed on only for the window in front whose page was let through. Other browser windows appear under the app's name alone.
- Browsers: only Safari, Chrome, Chromium, Edge, Brave and Firefox, and only when the browser runs in English, French, Portuguese or Spanish and shows a page address. Any other browser is refused.
- Emptying the trash, erasing, deleting for good, quitting or force quitting and closing windows are refused whatever was said yes to, also as Enter or Space on the focused control. From a chat the Apple menu, a menu item that closes a window or tab, and anything named Paste are refused too (no card can show the clipboard). A button named only "Close" is asked about, as it often closes a notice. Apps are opened by name only, never by a path, and judged by their bundle id; from a chat an app that cannot be told is not opened. The list of words is English, French, Portuguese, Spanish, German and Italian and is not complete: a control named otherwise is only asked about.
- Login windows, password prompts of macOS and the security panes of System Settings are never read.
- Typing into password, code, card and similar fields (named in those four languages) is refused, and so is writing into a web field with no name. No web address is opened, also not one on this computer.
- Hover works only inside the Mac app. A server started on its own refuses to switch it on.
- Screen text that reads as an instruction stops the request before a model sees it.

| Row | Fulfilled by | State |
|---|---|---|
| N02 | No `control` command exists here. Its operations are `/api/hover/*`, refused without this window's sign-in | Tested with a stand-in |
| N03 | Typed requests in Settings, Hover. No shortcut over other apps, no speech | Partly, not tried on a Mac |
| N04 | Hover's system commands, app opening and window actions, each behind the gate | Volume and app opening tested with a stand-in; not tried on a Mac |
| N05 | Hover's planner with the chosen model, steps shown live | One-step tasks tested; five steps not tried |
| N06 | Hover's interlock and input monitor | Tested with a stand-in; not tried on a Mac |
| N07 | Gate field rules and protected-window refusal | Tested with a stand-in |
| N08 | Gate private-place rules | Tested with a stand-in |
| N09 | Approval expiry and recheck | Tested with a stand-in |
| N10 | "Hey Mercury" is not switched on | Left out |
| N11 | Window actions by typed request; no voice | Gate only, move and undo not tried |
| N12 | Memory works. Research, Studio, Code and Hover's own connections are left out | Partly |
| N13 | Hover's workflows have no Mercury screen | Left out |
| N14 | Built-in instruction check stops control. The Browser Guard extension is left out | Partly, tested with a stand-in |
| N15 | No outside client reaches Hover: its MCP bridge is not started and `/mcp` has no Hover tool | Route sign-in tested |
| N16 | Phone companion left out; nothing listens for a phone | Left out |
| N17 | Hover opens no window | Nothing to close |

Hover's own typed requests still ask on the settings page only, not in the notch.

**Left out** and said so on the screen: voice, "Hey Mercury", phone companion, Browser Guard, web addresses, research, images, pictures of the screen to a model, outside MCP desktop control, hand-off to Codex.
