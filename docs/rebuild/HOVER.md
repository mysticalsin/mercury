# Hover inside Mercury

Hover controls this Mac from a typed request. Mercury runs its engine as a library (`crates/hover`, Tauri shell off) inside the local server. No Hover window, shortcut, listener or bridge is started.

**Screens.** Settings, Hover: on and off, the request box, live steps, the approval card, Stop, the model, the three macOS permissions, history and delete. Server: `crates/local-brain-server/src/crew/hover.rs` with `hover/gate.rs` (the rules) and `hover/brain.rs` (the models). Routes: `/api/hover/*` behind the same launch token and origin checks as the rest of Mercury; changes arrive as the `hover` event.

**Stored.** `<data folder>/hover/<hash of the person>/`: `mercury.json` (on or off, model name), `workspace.sqlite` and `actions.jsonl` (Hover's history, conversation and memories). No keys, no pictures. "Delete what Hover keeps" and closing the account remove it. It is not in the account export yet, and it is a second database next to Mercury's (PLAN.md asks for one).

**Outside addresses.** Only the model chosen for Hover, reached through Mercury's model registry with keys from `guard::secrets`. It receives the request and the text Hover read in a window, never a picture. With On-device only on, a model that is not on this Mac is refused before anything is sent. Hover's own HTTP client points at a closed local port, it opens no web address itself, and it sends no telemetry. A click you approve in a browser makes the browser load what it would for your own click.

**Approvals and limits.**
- Off until turned on. macOS is asked for a permission only when "Allow…" is clicked.
- Every click, keystroke, drag, shortcut, app launch, window change and Mac setting shows the exact action and target first, covers that one action, expires after 45 seconds, and the window and control are checked again before it runs. There is no "always allow". Scrolling does not ask.
- A no, Stop, turning Hover off, quitting, or Escape twice ends the request. Mouse or keyboard use pauses it.
- Never read or touched: password managers, private and incognito browser windows, Notes, windows with a password or protected field, Mercury's own window. Typing into password, code, card and similar fields is refused.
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

**Left out** and said so on the screen: voice, "Hey Mercury", phone companion, Browser Guard, web addresses, research, images, pictures of the screen to a model, outside MCP desktop control, hand-off to Codex.
