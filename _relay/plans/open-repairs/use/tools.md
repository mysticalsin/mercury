# tools

## use

```json
{
 "findings": [
  {
   "title": "In the 'On-device only is on. Allow it this once?' window, neither 'Allow once' nor 'Cancel' does anything",
   "severity": "blocks",
   "steps": "Leave 'Only use models on this computer' on (the default). Brain > Add a source > Website, type https://192.168.1.1/page or https://example.test, press Add webpage. In the small window press Allow once, then Cancel. The same window comes up when adding an outside agent (Settings > Connected agents) after 'Yes, ask it'.",
   "expected": "Allow once allows that one request. Cancel closes the window.",
   "seen": "The window stays open after either button. A script click on Cancel leaves it open too. Only Escape closes it, which means no. So under default settings the one-time yes can never be given. Seen on two websites and on the outside agent card. The window also has no padding, so text touches its edges.",
   "picture": "$SCRATCH/use/tools/shots/65-allow-before.png",
   "where": "apps/desktop/src/shell/ui.js:201 (document 'submit' listener calls preventDefault on every form), which stops the <form method=\"dialog\"> built in apps/desktop/src/mercury/ask.ts:13. Callers: shell/api.js, mercury/api/client.ts, mercury/audio.ts.",
   "repair": "In ui.js call preventDefault only when event.target.method is not 'dialog', and give the dialog padding. Test: load ui.js together with askOnce, click 'Allow once', expect true; click 'Cancel', expect false. The existing ask-once.test.ts does not load ui.js, so it cannot see this."
  },
  {
   "title": "You cannot give an AI tool only some notes, or access that ends by itself (row R03)",
   "severity": "blocks",
   "steps": "Mind > Connections > AI apps (#mind/connections/mcp) > Add a tool. Look for a way to pick eight notes and a 15 minute limit.",
   "expected": "R03: the tool sees only the chosen notes, and access ends on time or when revoked.",
   "seen": "The only choices are all of 'My notes' (yes or no), Company Brain workspace, rooms, and Read only / Can add / Can change. There is no note picker and no end time. The nearest thing is closing single notes one at a time under 'Who may read this', and removing the key by hand. Revoking does work at once.",
   "picture": "$SCRATCH/use/tools/shots/57-rooms.png",
   "where": "crates/mcp-server/src/clients.rs:76 (struct Client has no note list and no expiry); apps/desktop/src/mercury/views/OutsideTools.tsx (Add a tool form)",
   "repair": "Add an optional note allow-list and an expires_at to Client, check both where keys are authorised, and show both in the form. Test: a key with 8 notes and 15 minutes lists exactly 8, and is refused after the clock passes."
  },
  {
   "title": "'local-brain doctor' on a mistyped folder creates a whole new vault there and reports on it",
   "severity": "wrong",
   "steps": "With a folder path that does not exist: local-brain doctor --vault <path>/typo-vault, then list that path.",
   "expected": "A check command changes nothing and says there is no vault at that path.",
   "seen": "Exit 0, 'Health: no notes yet (empty) | 1 notes'. The folder now exists with Notes, Tasks, Orbs, Skills, Meetings, Attachments and .noura. Done twice with two different names. A person who mistypes the path is told about an empty vault and not that the path is wrong. The line 'no notes yet | 1 notes' also contradicts itself.",
   "where": "crates/local-brain-server/src/main.rs:108-114 (open() uses WorkspaceVault::open_or_init) used by Commands::Doctor at main.rs:182-183",
   "repair": "Make doctor open an existing vault only and fail with 'No vault at <path>. Run local-brain init.' Test: doctor on a missing folder exits non-zero and the folder still does not exist."
  },
  {
   "title": "When a connected AI tool is refused, Mercury sends the person to a page where keys cannot be made or changed",
   "severity": "wrong",
   "steps": "Make a key with Read only, or one without 'My notes'. Call write_note, or search_notes, with it over HTTP. Read the refusal, then open Settings > Connections.",
   "expected": "The message names the page where the key's access is changed.",
   "seen": "'... A person can change that in Mercury under Settings > Connections.' (and 'go to Settings > Connections and connect it again' for no access). Settings > Connections has no list of AI tool keys and no way to change one. It only has a developer window, 'Read the Brain locally', with a command line. The keys are under Mind > Connections > AI apps, also reachable from Settings > Connected agents > Manage AI tools.",
   "picture": "$SCRATCH/use/tools/shots/08-localsetup.png",
   "where": "crates/mcp-server/src/tools.rs:174, crates/mcp-server/src/lib.rs:35 and :184, crates/crew-core/src/brain_tools.rs:135, crates/local-brain-server/src/shared_tools.rs:94",
   "repair": "Replace with 'Settings > Connected agents > Manage AI tools' in one shared constant. Test: the refusal text names a route that exists in the settings menu."
  },
  {
   "title": "A tool call that fails shows a garbled sentence: 'Ran broken_report may not have happened'",
   "severity": "wrong",
   "steps": "Add an MCP server that has a tool which returns isError. Ask the agent to call it and press Allow once. Read the line under the answer.",
   "expected": "Something like '127.0.0.1 answered with an error. broken_report may not have run.'",
   "seen": "'127.0.0.1 answered with an error: Ran broken_report may not have happened. Check there before doing it again'. Seen on two separate calls.",
   "picture": "$SCRATCH/use/tools/shots/62-broken-again.png",
   "where": "apps/desktop/src/shell/appcall.js:17 (did() adds 'Ran ') used in the failed branch at appcall.js:20",
   "repair": "In the failed branch use short(x.tool)+' may not have run'. Test: outcomeLines for a failed 'Ran' call does not contain 'Ran ... may not have happened'."
  },
  {
   "title": "Gmail, Google Calendar and Google Drive tell you to use the redirect address http://127.0.0.1:0/, and Outlook shows two different addresses",
   "severity": "wrong",
   "steps": "Settings > Connections > Connect on Gmail, Google Drive or Outlook. Read the window.",
   "expected": "One usable address, or none when the vendor needs none (a Google desktop client).",
   "seen": "Gmail, Calendar and Drive: 'Give it the redirect address below... Redirect address: http://127.0.0.1:0/' (port 0 is not an address anyone can use). Outlook: 'Redirect address: http://localhost:47219/callback' and in the next paragraph 'enter the redirect address http://localhost/callback'. Gmail, Drive and Outlook were opened twice.",
   "picture": "$SCRATCH/use/tools/shots/63-redirect-Gmail.png",
   "where": "crates/crew-core/src/apps.rs:966 shows the catalogue value as it is; crates/app-directory/data/apps.json (\"redirect\": \"http://127.0.0.1:0/\" for the Google entries, line 85 note against the Outlook redirect)",
   "repair": "Send no redirect when its port is 0 and drop 'Give it the redirect address below' for those; make Outlook's note and redirect the same string. Test: for every catalogue method, a shown redirect has a non-zero port and matches any address in its note."
  },
  {
   "title": "Adding the same web page again saves another copy each time",
   "severity": "wrong",
   "steps": "Run 'local-brain crew ... --site-origin http://127.0.0.1:48724'. Brain > Add a source > Website, add http://127.0.0.1:48724/index.html three times. Open Brain > Sources.",
   "expected": "Mercury says the page is already a source, or refreshes it.",
   "seen": "Three identical 'Invented Test Co' sources for the same address, and matching repeated items waiting in To review. No warning.",
   "picture": "$SCRATCH/use/tools/shots/60-review.png",
   "where": "crates/crew-core/src/web.rs:386 (webpage() always calls brain::add, with no check for an existing source with this address)",
   "repair": "Look up a source with the same address and scope first; refresh it or answer 409 'This page is already a source.' Test: two webpage() calls with one address leave one source."
  },
  {
   "title": "An agent cannot be given read-only use of a server or program you add yourself",
   "severity": "wrong",
   "steps": "Settings > Connections > Add server (or Run an MCP program), connect one with a reading tool and a deleting tool. Open the list under 'How far each agent may go'.",
   "expected": "A 'Read' level, as catalogue apps have.",
   "seen": "The choices are Not allowed, Create and change, Send, Everything asking before each change, Everything. To let an agent only look something up you must also give it the right to change things. Seen on two different servers.",
   "picture": "$SCRATCH/use/tools/shots/66-levels.png",
   "where": "apps/desktop/src/shell/levels.js:22 (filter removes 'read' unless c.kind==='app')",
   "repair": "Offer Read for own servers, limited to tools marked readOnlyHint, or to all tools with a card each time. Test: levelSelect for a kind 'server' connection with a read-only tool includes 'read'."
  },
  {
   "title": "A key still says 'Can change' while the switch above forbids every change",
   "severity": "wrong",
   "steps": "Mind > Connections > AI apps. Leave 'Assistants can add notes and tasks but cannot change existing ones' on. Make a key with Can change, close the window, and have it update an existing note.",
   "expected": "The list shows what the key can really do now.",
   "seen": "The list says 'Can change' but the change is refused. Only the Add window mentions the switch. With the switch off, the same key changes the note and the older version is kept.",
   "picture": "$SCRATCH/use/tools/shots/14-canchange.png",
   "where": "apps/desktop/src/mercury/views/OutsideTools.tsx:8 (ACCESS label ignores the global switch)",
   "repair": "While the switch is on, label such a key 'Can add (changes are switched off above)'. Test: render the list with the switch on and a full key."
  },
  {
   "title": "A local program has no Stop button, and after a restart it is started again without asking to launch it",
   "severity": "wrong",
   "steps": "Turn On-device only off. Settings > Connections > Add program (python3 and a small stdio MCP server), connect, allow an agent, call a tool. Open the program's window. Quit and start Mercury, then call the tool again.",
   "expected": "R04: you approve each launch and can stop it.",
   "seen": "The window has Check and Disconnect only. The only way to stop the process is Disconnect, which also deletes its settings. After one restart the program was launched again on first use with only the usual tool card, not an approval to start it (the restart case was tried once). No process was left over after quit or Disconnect.",
   "picture": "$SCRATCH/use/tools/shots/47-disc.png",
   "where": "apps/desktop/src/shell/directory.js:266-272 (program window footer offers no stop)",
   "repair": "Add Stop, which ends the process and keeps the settings, and name the program on the first card after each start. Test: after Stop the process is gone and the connection still exists."
  },
  {
   "title": "'Connect a custom MCP' stays greyed until you add the address on another page and restart Mercury",
   "severity": "annoying",
   "steps": "Settings > Connections > Custom MCP servers > Connect. Fill name and URL. Then follow its note: Settings > Devices > Folders and local tools > Choose, enter http://127.0.0.1:48722, Save; then enter it with /mcp, Save, quit and reopen Mercury, and connect again.",
   "expected": "Connect works from the form, or the form links to the box and no restart is needed.",
   "seen": "Connect is disabled with 'Add the address under Settings, Devices first, then quit and reopen Mercury.' The box there has no example and refuses the address without a path twice ('Use a local HTTP address with 127.0.0.1, a port above 1023 and a simple path. Omit keys.'). After the restart it connects and a read tool works with a card. On the same page, 'Add server' connects the same address with none of this.",
   "picture": "$SCRATCH/use/tools/shots/69-customform.png",
   "where": "apps/desktop/src/shell/local-tools.js:9-10 and the 'tool-connect' dialog below them",
   "repair": "Let the form save the address itself after a confirmation, or remove this entry and send people to 'Add server'. Test: connecting a new local address from the form succeeds without a restart."
  },
  {
   "title": "Command-line errors are printed as internal Rust values",
   "severity": "annoying",
   "steps": "local-brain init --vault <an ordinary file>; local-brain serve --vault <folder> --port <a port in use>.",
   "expected": "A sentence such as 'That path is a file, not a folder.' or 'Port 48720 is already in use.'",
   "seen": "'Error: Io(Os { code: 17, kind: AlreadyExists, message: \"File exists\" })' and 'Error: Os { code: 48, kind: AddrInUse, message: \"Address already in use\" }'. Doctor on a file and crew on a busy port do the same. 'connect' errors show escaped quotes.",
   "where": "crates/local-brain-server/src/main.rs:103 (main returns an error that is printed in Debug form)",
   "repair": "Print the Display form and add a plain sentence for file-not-folder and port-in-use. Test: run both commands and assert stderr contains neither 'Os {' nor 'Io('."
  },
  {
   "title": "A normal small vault is reported as 'Health 0% (critical)'",
   "severity": "cosmetic",
   "steps": "local-brain doctor on a vault with 8 notes and 1 open task and no links; or call brain_overview from an AI tool.",
   "expected": "No alarm for a vault that only has no links and no finished task yet.",
   "seen": "'Health : 0% (critical)'. Seen on two runs of doctor and in brain_overview.",
   "where": "crates/workspace-core/src/graph.rs:507-514",
   "repair": "Report 'empty' or 'attention' until there is enough to measure. Test: a new vault with one open task is not 'critical'."
  },
  {
   "title": "At 900 wide, a long tool name pushes Change and Remove out of its card",
   "severity": "cosmetic",
   "steps": "Window 900x700, Mind > Connections > AI apps, with a key that covers notes and Company Brain.",
   "expected": "The buttons stay inside the card or move to the next line.",
   "seen": "The Remove button ends at x=804 and 806 on two cards whose right edge is 794. Measured in two separate loads. Fine at 390 wide.",
   "picture": "$SCRATCH/use/tools/shots/w-keys2.png",
   "where": "apps/desktop/src/mercury/views/OutsideTools.tsx (the row for each key)",
   "repair": "Let the row wrap (flex-wrap and min-width:0 on the text column). Test: a layout check at 900 wide with a long meta line."
  }
 ],
 "tried": [
  {
   "row": "R01 / C1",
   "what": "Made keys on the page; used my own clients over HTTP and stdio ('mcp --vault'), Mercury running and stopped; listed and called tools with good and wrong input",
   "result": "works",
   "seen": "22 tools for read, 29 for add or full, 13 for notes only. Wrong input gets clear errors; traversal refused; a locked note never appears; a same-title write makes a second note. resources and ping work. prompts/list is 'unknown method'."
  },
  {
   "row": "C2",
   "what": "HTTP with no, wrong, read, add, full and removed keys; foreign Origin and Host; broken JSON",
   "result": "works",
   "seen": "401, 403 and 400 as expected. Remove takes effect at once over HTTP and stdio, with no confirmation. A change of access applies immediately."
  },
  {
   "row": "N4",
   "what": "Made a room and a key for that room only; listed, read and wrote",
   "result": "works",
   "seen": "Read only: room_list and room_read. Can add: also room_write. Other rooms and notes refused. The message shows in the room as 'Room bot - outside Mercury'. Removed key gets 401."
  },
  {
   "row": "R02 / C3",
   "what": "Added my own HTTP MCP server with reading, deleting, slow and failing tools; allow, refuse, stop, server down, reconnect, disconnect, double-click Connect",
   "result": "partly",
   "seen": "Cards work; No sends nothing; a 150 s call times out near 60 s as 'outcome unknown'; Stop in chat says the outcome is unknown; Retry reconnects and keeps permissions. Failed-call sentence is garbled and there is no Read level. An address cannot be edited, only disconnected and added again."
  },
  {
   "row": "C4",
   "what": "Edited a saved connection's address by hand to a second server, restarted, pressed Check; added a server with a bearer token and searched the disk",
   "result": "works",
   "seen": "'Needs sign in ... settings were changed outside Mercury'; the second server received no request. Token not in plain text in state, vault or log (test copy uses a key file, not the Keychain). The list showed the new address as 'Connected' until Check."
  },
  {
   "row": "R04 / C5",
   "what": "Ran a stdio MCP program from the page, called it, restarted, disconnected",
   "result": "partly",
   "seen": "Refused while On-device only is on. With it off: connects, environment is scrubbed, card then result, no process left behind. No Stop button; launched again after restart without a separate approval."
  },
  {
   "row": "R04 (Custom MCP servers)",
   "what": "Allowed a local address, restarted, connected, enabled the read tool, used it from the chat's Apps panel",
   "result": "partly",
   "seen": "Works with review and Allow once, but only after the two-page restart steps. Tools not marked closed-world are greyed with a reason."
  },
  {
   "row": "C6",
   "what": "Opened 25 apps of different kinds and tried empty and made-up keys; Marketplace at 900 wide and at its narrowest",
   "result": "partly",
   "seen": "Each says what it needs (key, own client, browser sign-in or address) and fails politely. 27 of 110 marketplace cards say 'Not available yet'. Redirect addresses wrong for Google apps and Outlook."
  },
  {
   "row": "N8 (Secrets)",
   "what": "Added a secret (empty, short, non-local http first), agent used it, pointed it at another address, deleted it, searched the disk",
   "result": "works",
   "seen": "The server received the value, the chat showed [secret], nothing in state, vault or log held it. A wrong address is refused with a clear reason. After delete: 'There is no secret named'. Export and backup not checked."
  },
  {
   "row": "N3 (Outside agents)",
   "what": "My own Agent Card server: add, send a message with review, redirecting card, disconnect",
   "result": "partly",
   "seen": "With On-device only off it all works: card asks first, reply shown, HTTP 302 refused and not followed, disconnect removes it. With it on (default) the 'Allow this once' window is dead."
  },
  {
   "row": "B6",
   "what": "Website source from my page on localhost (also through 'crew --site-origin'), private and metadata addresses, redirect, 404, query string",
   "result": "partly",
   "seen": "Allowed origin is read into To review. Metadata http refused, redirect 'HTTP 302', 404 and query refused with clear text. Main copy says 'This website isn't enabled on the local server' with no way to enable it in the page. https://192.168.1.1 offers a one-time allow (dead buttons). Same page is saved again each time."
  },
  {
   "row": "B8",
   "what": "On-device only on: remote server, HubSpot key, webpage, outside agent, local program; proxy trap on my own port and a watch of Mercury's sockets",
   "result": "works",
   "seen": "Trap received 0 requests and the watch logged 0 non-local connections. Refusals are explained. The watch covered the Mercury process, not child programs."
  },
  {
   "row": "R06",
   "what": "Opened Mind > Enterprise to point it at another host",
   "result": "not possible here",
   "seen": "'No department server is set up here ... Done in Mercury on a Mac'. There is no field to type a host."
  },
  {
   "row": "R03",
   "what": "Looked for a grant of eight notes for 15 minutes",
   "result": "fails",
   "seen": "No such control. Per-note 'Agents may not read this' does close a note from every key."
  },
  {
   "row": "R07",
   "what": "--help on every command; init, serve, crew, doctor, connect (throwaway home), brain-mcp, server, admin, backup, restore, running and stopped",
   "result": "partly",
   "seen": "All help and most refusals are clear. Doctor creates a vault at a missing path; some errors are raw Rust values. connect leaves an invalid config file alone and backs up before writing."
  }
 ],
 "ideas": [
  "Offer one way to add a tool server. Settings > Connections now has 'Add server', 'Add program' and 'Custom MCP servers', with different rules for the same local address.",
  "Let a server's address be edited and keep the agent permissions after you confirm the new host; today it is disconnect and add again, which resets them to Not allowed.",
  "On each AI tool key, show the last refused request with a button to change access there, so a person can fix a refusal without guessing."
 ],
 "notTried": [
  "C7, C8 and R05: they need real accounts, keys or Claude Desktop.",
  "Real Claude Code, Codex, Cursor or Claude Desktop as clients; I used my own HTTP and stdio clients, and the agent ran on the scripted test model.",
  "Pressing Connect on apps that sign in through a browser (it would open the real browser).",
  "C4 with a forged url_sealed value: none of my records had that field.",
  "Secrets in an account export or a server backup; the Keychain path (Keychain was off).",
  "Outside agents that need a sign-in key; a server that is slow to start.",
  "Whether a room key sees only messages written after it joined; a key for several rooms.",
  "Child processes of local programs under On-device only.",
  "A true 390 wide look at every page (done for the keys page, a server window and the add-secret window); two windows at once and reload part way through most forms.",
  "Two copies serving the same vault and database: a second 'serve' started without complaint and I did not check what happens to the data."
 ]
}
```
