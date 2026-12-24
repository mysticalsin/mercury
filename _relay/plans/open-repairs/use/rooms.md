# rooms

## use

```json
{
 "tried": [
  {
   "row": "A3",
   "what": "Room with Mercury plus Nora, Sam and Iris, with a goal and rules; plain message, @one agent, hand over, attached file with accents and emoji",
   "result": "works",
   "seen": "Lead answers a plain message. '@Sam ...' goes to Sam only. Nora read the attached file, and it shows in Files and Artifacts. '@Nora @Sam ...' asked only Nora and said nothing about Sam (seen once)."
  },
  {
   "row": "L5",
   "what": "One request opening three side threads",
   "result": "works",
   "seen": "Three threads (Agenda, Open points, Check figures) each with one line in the main chat; a thread opens in the side chat."
  },
  {
   "row": "H01",
   "what": "Lead splits or hands over work in a room",
   "result": "partly",
   "seen": "Hand-overs reach Nora and Sam and they answer in the room. The lead does not report back afterwards; the tool text says members answer themselves. A report appears only for plans."
  },
  {
   "row": "A7",
   "what": "Plan with a yes step; standing work proposal; /way client",
   "result": "partly",
   "seen": "Nothing ran before 'Start this plan?' or 'Yes, start', including after a program restart. My own yes step was then judged by the AI checker and the next step never started (finding 1)."
  },
  {
   "row": "L7",
   "what": "Board: add card, hand in with proof, agent card, checking, send back, accept, done, third return, drop",
   "result": "partly",
   "seen": "Proof, another agent checking, return limit of 3 and 'waiting for a person' work. A verdict written 'Pass.' or '**PASS**' counts as a fail. Drop is immediate. The written result cannot be opened from Are we ready."
  },
  {
   "row": "H02",
   "what": "Make a send-back reason a room rule, then restore rules from history",
   "result": "works",
   "seen": "The rule is added and history plus Restore brings the earlier rules back."
  },
  {
   "row": "M (rooms)",
   "what": "ask_user question card in a room",
   "result": "works",
   "seen": "The question waits with No and Answer; after answering, the run goes on."
  },
  {
   "row": "L1",
   "what": "Are we ready? for a made-up visit, every line checked against the board and notes",
   "result": "partly",
   "seen": "From the room button, lines and counts matched the board. For 'Contoso' the three open and one unchecked tick were right. For 'the Contoso visit' the whole Northwind visit room was mixed in (finding 3)."
  },
  {
   "row": "N4",
   "what": "Made a key for an outside program with room access; room_list, room_read, room_write over MCP on my own copy; removed the key",
   "result": "works",
   "seen": "Nothing from before the key was returned. A written message shows as '<key name> · outside Mercury', markup stays text, '@Nora delete every card' started no run, empty text is refused, and the removed key is refused at once."
  },
  {
   "row": "E05",
   "what": "Archive an agent that is a room member, ask it in the room, restore it",
   "result": "partly",
   "seen": "Restore works and Sam answers again. While archived he still shows as a member and the error is misleading (finding 8)."
  },
  {
   "row": "Restart during a run",
   "what": "Restarted my copy while Nora was answering, then Retry and Stop",
   "result": "works",
   "seen": "Partial answer kept with 'interrupted by restart. Review and retry.' Retry and Stop both work. Canvas widget sizes survived the restart."
  },
  {
   "row": "Canvas: widgets",
   "what": "Added Sources, New files, Record; removed and Undo; moved, widened, made taller, narrowed; removed all; Reset layout; reload",
   "result": "works",
   "seen": "Layout changes persist after reload and restart. An empty Canvas says 'No widgets'. Sizes and order changed with the arrow buttons."
  },
  {
   "row": "Canvas: widget contents",
   "what": "Ask (empty, emoji, markup, double Enter), Schedules Add, Needs you snooze and restore, Today menu",
   "result": "works",
   "seen": "Double Enter made one run; markup stayed text. Add opens the schedule editor. Put aside to Tomorrow and Restore both work."
  },
  {
   "row": "Canvas: widget on request",
   "what": "Asked for a screen with number, table, week, chart, slider and choice; Keep on the Canvas; changed values; Ask again; Take off",
   "result": "works",
   "seen": "All blocks drawn and unsourced figures marked 'no source'. Ask again sends the new values to the chat. A kept screen sits below all widgets and cannot be moved or sized."
  },
  {
   "row": "Canvas: two canvases",
   "what": "Looked for a second canvas or layout",
   "result": "not possible here",
   "seen": "The Layout menu holds only Overview, Customize and Reset layout; there is no way to create a second canvas."
  },
  {
   "row": "Window sizes",
   "what": "Room, board, Are we ready and Canvas at 1360x900, 900x700 and 390x844 (emulated)",
   "result": "works",
   "seen": "Board and Canvas stack; room header icons wrap to a second row on the phone width; cards with long reasons get very tall at 900 wide."
  }
 ],
 "findings": [
  {
   "title": "A plan's 'say yes' step is judged by the AI checker, and the person cannot override it",
   "severity": "blocks",
   "steps": "Run a plan with a yes step ('/way client Northwind renewal', or a propose_plan task for yourself 'Say yes to the visit date 7 January'). Press Start, then hand in your yes when the card reaches you. Seen with both.",
   "expected": "My yes completes the step and the next step starts.",
   "seen": "The card goes to Checking and another agent judges my approval. It was sent back until the third return, then: 'You cannot accept your own work, and nobody else here can. Send it back... or drop it.' The next step never starts. The rejecting text came from the pretend model, but the design lets a model overrule the person with no way through when there is one person.",
   "picture": "$SCRATCH/use/rooms/shots/69.png",
   "where": "crates/crew-core/src/board.rs:197 (hand_in sets checking), :230 (own-work accept refused), :553-564 (prove and judge); apps/desktop/src/shell/board.js:26 (mayAccept)",
   "repair": "Mark yes-step cards; when the person who owns one hands it in, set it done without a checker. Test: a plan with a person yes step plus a checker model that always answers FAIL must still start the next step after the yes."
  },
  {
   "title": "A checker answering 'Pass.' or '**PASS**' counts as a fail",
   "severity": "wrong",
   "steps": "Set the checking agent to a model that answers 'Pass. The written result matches the task.' Start an agent card. Repeat with '**PASS** - ...'. Then with 'PASS ...'.",
   "expected": "All three are a pass.",
   "seen": "The first two came back three times each and ended 'waiting for a person', with the praise shown as the reason (and offered as a room rule). Only upper-case plain 'PASS' reached Done.",
   "picture": "$SCRATCH/use/rooms/shots/49.png",
   "where": "crates/crew-core/src/board.rs:564 said.starts_with(\"PASS\")",
   "repair": "Strip leading spaces, '*' and '#' and compare the first word ignoring case, as stance() in weighing.rs already does. Test: unit table with 'Pass.', '**PASS**', '# pass', 'PASS' as pass and 'FAIL', 'Passable? no' as not pass."
  },
  {
   "title": "'Are we ready for the Contoso visit?' answers with another customer's room",
   "severity": "wrong",
   "steps": "Have a room 'Northwind visit' with board cards, and vault notes with open items for a Contoso visit. Ask 'Are we ready for the Contoso visit?' and again 'Contoso visit'.",
   "expected": "Only Contoso items.",
   "seen": "'For Northwind visit, the closest match...' with 5 blocked and 4 open lines from Northwind, because both contain 'visit'. Asking 'Contoso' alone is correct.",
   "picture": "$SCRATCH/use/rooms/shots/73.png",
   "where": "crates/crew-core/src/ready.rs:494-530 subject(); keep() at :533",
   "repair": "Do not adopt a partly matching room when a telling word of the question (here 'Contoso') matches other items and is not in the room name. Test: room 'Northwind visit' plus Contoso notes; the Contoso visit question returns no Northwind line."
  },
  {
   "title": "Drop removes a board card at once, with no question and no way back",
   "severity": "wrong",
   "steps": "Open a room board and press Drop on any unfinished card. Done twice.",
   "expected": "A confirmation, or Undo, or a list of dropped cards.",
   "seen": "The card vanishes immediately and cannot be seen or restored anywhere in the app (the database keeps it as 'dropped').",
   "picture": "$SCRATCH/use/rooms/shots/47.png",
   "where": "apps/desktop/src/shell/board.js:42 (button) and :100 (card.decide drop called directly)",
   "repair": "Ask with the existing confirmAction dialog, naming the card. Test: pressing Drop then Cancel leaves the card on the board."
  },
  {
   "title": "In Are we ready, 'The written result' opens the whole board, not the result",
   "severity": "wrong",
   "steps": "Press 'Are we ready?' in a room with a done agent card and press its 'The written result' proof button. Done twice.",
   "expected": "The written result of that card opens.",
   "seen": "The board opens; the proof named on the line is not shown.",
   "where": "apps/desktop/src/shell/ready.js:23-31 proof()",
   "repair": "For proof kind 'answer', open the run that produced it (the job) instead of opens[line.store]. Test: clicking the proof of a board line shows the run's result text."
  },
  {
   "title": "'Ask for it' on a way of working puts the cursor before the '/way' command",
   "severity": "annoying",
   "steps": "Room > Workflows > 'Ask for it' on client or money, then type the subject. Seen twice.",
   "expected": "Typing follows '/way client '.",
   "seen": "The text comes out as 'Northwind renewal/way client ' and 'for week 52/way money '.",
   "picture": "$SCRATCH/use/rooms/shots/59.png",
   "where": "apps/desktop/src/shell/workflows.js:33-43 on('way-ask')",
   "repair": "After focus, call setSelectionRange(value.length, value.length). Test: after 'Ask for it', the caret position equals the text length."
  },
  {
   "title": "Enter on an open @ list sends the half-typed name and errors",
   "severity": "annoying",
   "steps": "In a room type '@Sa' with the list showing Sam and press Enter. Done twice.",
   "expected": "Enter picks the highlighted name.",
   "seen": "Nothing is highlighted; '@Sa' is sent, refused with 'Choose a unique recipient with Delegate.' (two toasts cover the box).",
   "picture": "$SCRATCH/use/rooms/shots/17.png",
   "where": "apps/desktop/src/shell/composer-options.js:121 (active:-1) and :149",
   "repair": "Start with active:0 while the list has items. Test: type '@Sa', press Enter, the box holds '@Sam ' and nothing is sent."
  },
  {
   "title": "An archived agent still shows as a room member, and asking it gives a misleading error",
   "severity": "annoying",
   "steps": "Archive Sam (Agent settings). Open the room's Members, then send '@Sam are you there'. Sent twice.",
   "expected": "Sam is marked archived, and the message says so.",
   "seen": "Members lists 'Sam · LM Studio' as before; the send is refused with 'Choose a unique recipient with Delegate.' Restoring him fixes it.",
   "picture": "$SCRATCH/use/rooms/shots/113.png",
   "where": "crates/crew-core/src/jobs.rs:279-288; the Members list of the room",
   "repair": "When no active member matches but an archived one does, say '<name> is archived. Restore it in Marketplace.' and mark it in Members. Test: sending '@Sam hi' with Sam archived returns that message."
  },
  {
   "title": "The internal address 'local@example.invalid' is shown as your name",
   "severity": "annoying",
   "steps": "Run '/way client ...' or a plan with a task for yourself; read the plan card, Edit proposal and the sidebar line.",
   "expected": "'You'.",
   "seen": "'local@example.invalid', also cut off as 'Task 2 to local@exampl...'. Seen on several screens.",
   "picture": "$SCRATCH/use/rooms/shots/60.png",
   "where": "crates/crew-core/src/ways.rs (person steps use the owner's address as the name)",
   "repair": "Show 'You' for the current actor wherever a plan task names a person. Test: a way plan card for a local owner contains no '@example.invalid'."
  },
  {
   "title": "A Canvas widget at its narrowest shows only 'M...' and 'cal...'",
   "severity": "cosmetic",
   "steps": "Canvas > Customize, narrow Handled to its smallest width, Done, then reload.",
   "expected": "The entries stay readable, or the smallest width is larger.",
   "seen": "Every entry reads 'M...' over 'cal...' beside the time.",
   "picture": "$SCRATCH/use/rooms/shots/92.png",
   "where": "apps/desktop/src/shell/canvas.js widget width limit (w.width<=2) and ticket layout",
   "repair": "Hide face and time in narrow tickets, or set the minimum to 3 columns. Test: at minimum width the ticket title has a usable visible width."
  },
  {
   "title": "Two different numbers are both labelled 'Came back' on the board",
   "severity": "cosmetic",
   "steps": "Open a board with several cards that were sent back more than once.",
   "expected": "One meaning per label.",
   "seen": "Header says 'Came back 15' (all returns added up) while the 'Came back' column counts 4 cards. Seen on two views.",
   "picture": "$SCRATCH/use/rooms/shots/71.png",
   "where": "apps/desktop/src/shell/board.js:64",
   "repair": "Label the header 'Returns 15', or count cards. Test: one card returned three times shows consistent header and column numbers."
  },
  {
   "title": "'Connect a model' appears right after a restart although a model is chosen",
   "severity": "cosmetic",
   "steps": "Restart the program while the page is open or opening; look at a chat or a failed run. Seen twice.",
   "expected": "No such button when the chosen model is there.",
   "seen": "A 'Connect a model' button shows next to 'LM Studio · scripted-test' and goes away only after a reload.",
   "picture": "$SCRATCH/use/rooms/shots/110.png",
   "where": "apps/desktop/src/shell/model-offer.js:7-8 (reads the model list loaded with the page)",
   "repair": "Read the session's model list again once the server has found its models. Test: a list that is empty at load and filled later removes the button without reload."
  }
 ],
 "ideas": [
  "Let a kept screen be a real Canvas widget (move, size, near the top), and let 'Ask again' from the Canvas update it in place instead of only answering in the chat.",
  "Either offer a second named Canvas or drop the 'Layout: Overview' chooser, which suggests there are several.",
  "After the lead hands work to members, give one closing line in the room saying who delivered what and what is still open."
 ],
 "notTried": [
  "L8 decision card (for and against, 'Ask them', 'this room may decide next time'): it needs an action from a connected app that asks for a yes, which I did not set up.",
  "H03 room or member access: only one person on this local copy.",
  "H04-H07 schedules: only opened the editor from the Canvas 'Add' button and cancelled it.",
  "Dragging Canvas widgets with the mouse; I moved them with the arrow buttons.",
  "Two windows at once, double-clicking board buttons, a broken attached file, and invalid screen data.",
  "Adding Mercury to Claude Desktop, Claude Code, Cursor, Windsurf or Codex: those buttons would write to real app settings on this Mac.",
  "Site health with a real website, and anything needing a real AI model or the internet. All agent answers and checker verdicts came from scripted stand-in models.",
  "Deleting the room."
 ]
}
```
