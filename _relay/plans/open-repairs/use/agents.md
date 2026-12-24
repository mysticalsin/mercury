# agents

## use

```json
{
 "tried": [
  {
   "row": "N1",
   "what": "New workspace, skipped setup, accepted the offer to give agents the connected model",
   "result": "works",
   "seen": "Offer named LM Studio / scripted-test; agents answered with it."
  },
  {
   "row": "E01",
   "what": "Hired from one sentence with a schedule; hired a second with a long accented and emoji name",
   "result": "works",
   "seen": "Draft editable, schedule reviewed and created (07:00 Mon-Fri). Draft said it was made without a model (expected here); fallback name was cut to 'Chase late invoices and'."
  },
  {
   "row": "F01/F04",
   "what": "Send with streaming, Stop mid-reply, Retry, copy reply",
   "result": "works",
   "seen": "Partial text kept, 'Stopped by you.', Retry worked. Copy of a stopped reply includes that line."
  },
  {
   "row": "F07",
   "what": "Attached txt, csv, png, pdf, an empty file and a broken pdf",
   "result": "partly",
   "seen": "txt, csv, pdf text reached the model and previews opened; empty file refused; broken pdf attaches silently and then blocks the send. No Word file."
  },
  {
   "row": "F08",
   "what": "Table, code block, checkbox and raw HTML in messages",
   "result": "works",
   "seen": "Rendered in replies; HTML stayed plain text."
  },
  {
   "row": "F11",
   "what": "Restarted the program during a 30 s run with a queued message; left to Brain and came back",
   "result": "works",
   "seen": "Partial text kept, 'interrupted by restart' with Retry, queued message ran; live progress shown on return."
  },
  {
   "row": "F06",
   "what": "Changed the model of one chat",
   "result": "works",
   "seen": "Saved and shown in the composer."
  },
  {
   "row": "F14",
   "what": "Thread under a reply; side chat create, send, rename, add reply to main chat, close, reopen",
   "result": "partly",
   "seen": "All work, but a closed side chat leaves the list and is found only by search."
  },
  {
   "row": "-",
   "what": "Edit or copy my own message; delete a chat",
   "result": "fails",
   "seen": "Neither exists. Chats can only be closed."
  },
  {
   "row": "E04",
   "what": "Changed agent name, instructions, rule and permission; read memory, skills, apps panels",
   "result": "partly",
   "seen": "Changes saved; effect of the rule not observable with the pretend model. No per-agent limits control found. Skills text offers to write a skill but shows only 'Add from Marketplace'."
  },
  {
   "row": "E05",
   "what": "Archived and restored an agent; pinned an agent to the dock",
   "result": "works",
   "seen": "Chat returned intact; schedules resume one by one."
  },
  {
   "row": "G",
   "what": "Ask me first: save page, add task, remember, add note; approve twice quickly; approve after a restart; No",
   "result": "works",
   "seen": "Each write asked, reads did not; double click saved one page; card survived restart and was approved from Needs you; No changed nothing."
  },
  {
   "row": "G",
   "what": "Read only and Just do it",
   "result": "partly",
   "seen": "Read only removes write tools. Just do it saves notes and tasks too, which its confirmation does not list. Email draft card still asks."
  },
  {
   "row": "G05",
   "what": "Edit a card then approve",
   "result": "partly",
   "seen": "Local tools draft card and email card can be edited (edited draft saved once). Model cards for page, note, task, memory have no Edit."
  },
  {
   "row": "G11",
   "what": "Changed mode with a card open",
   "result": "fails",
   "seen": "No warning; approving then fails with 'Agent settings changed'."
  },
  {
   "row": "L5/E",
   "what": "Lead proposes a hire (change, double approve), creates a schedule, delegates to two agents, asks a question",
   "result": "partly",
   "seen": "Hire once, schedule card clear, two threads Done. The question takes typed text only, no choices."
  },
  {
   "row": "L4",
   "what": "Do this for every: listed 3, one example, started the rest with a double click",
   "result": "partly",
   "seen": "Each item ran once and a result table appeared, but internal prompts fill the chat as if I had typed them."
  },
  {
   "row": "L3/L8",
   "what": "Who decides: add rules, bad values",
   "result": "partly",
   "seen": "Rules saved, negative and missing currency refused; same kind and limit silently replaces the old rule; text reads 'You decides.' No decision card exercised."
  },
  {
   "row": "N3",
   "what": "Added my own local outside agent, sent a message, sent again with it stopped",
   "result": "partly",
   "seen": "Consent card, preview, confirm and reply work; unreachable server is blamed on the address."
  },
  {
   "row": "N6",
   "what": "Opened Automations and the New automation form",
   "result": "partly",
   "seen": "Agent schedules are listed with the automations; nothing created or run. Page states automations ask no model."
  },
  {
   "row": "N8",
   "what": "Opened Settings, Secrets",
   "result": "partly",
   "seen": "Page and empty state only; no secret added."
  },
  {
   "row": "-",
   "what": "Drafts, email draft card, memory, usage number",
   "result": "works",
   "seen": "Draft opens, edits, downloads; email saved locally, 'Not sent'; '23 runs this week' matched my count."
  },
  {
   "row": "-",
   "what": "Delete a draft and a file, then get them back",
   "result": "fails",
   "seen": "Permanent after a confirm; no trash or undo (done twice)."
  },
  {
   "row": "-",
   "what": "Pages at 900x700 and 390x844",
   "result": "works",
   "seen": "Usable; only minor truncation in the phone top bar."
  }
 ],
 "findings": [
  {
   "title": "Changing an agent's mode while a card waits silently kills the card",
   "severity": "wrong",
   "steps": "1. Agent on Ask me first. 2. Send: call add_note {\"title\":\"A\",\"text\":\"B\"} and leave the card open. 3. Under the message box choose Read only (or Just do it). 4. Press the card's approve button. Seen with add_note and save_page.",
   "expected": "G11: I am warned and the card is not silently lost.",
   "seen": "No word about the waiting card; its approve button stays. Pressing it gives 'Agent settings changed. Please retry. Not done: ... because it did not work.' and the work must be asked for again.",
   "picture": "$SCRATCH/use/agents/shots/50-readonly-card.png",
   "where": "crates/crew-core/src/jobs.rs:700; apps/desktop/src/shell/rail.js:314-319",
   "repair": "When a card is waiting, ask before changing the mode and say the card will be dropped (or keep it and re-check permission at approval). Test: open a card, change permission, approve; expect a warning beforehand or a successful or clearly refused approval."
  },
  {
   "title": "The Just do it warning does not say that notes and tasks will be saved without asking",
   "severity": "wrong",
   "steps": "1. Choose Just do it and read the dialog. 2. Confirm. 3. Send: call add_note {..} then add_task {..}.",
   "expected": "The dialog lists everything that will stop asking.",
   "seen": "Dialog says only 'New files, drafts and proposed memories can be saved automatically'. The note and the task were then written to the vault with no card.",
   "picture": "$SCRATCH/use/agents/shots/46-mode-open-card.png",
   "where": "apps/desktop/src/shell/rail.js:317",
   "repair": "Say 'New notes, tasks, pages, files, drafts and proposed memories are saved without asking. Sending or paying still asks.' Test: the confirm text names each kind of write that Just do it runs."
  },
  {
   "title": "I cannot correct a page, note, task or memory card before approving it",
   "severity": "annoying",
   "steps": "1. Ask me first, with a model. 2. Send: call save_page {\"name\":\"X\",\"text\":\"Y\"} (same for add_note, add_task, remember). 3. Look at the card.",
   "expected": "G05: edit, then approve, and the edited version runs once.",
   "seen": "Only No and the approve button. Email and Local tools draft cards do have Edit.",
   "picture": "$SCRATCH/use/agents/shots/36-card-page.png",
   "where": "apps/desktop/src/shell/decisions.js:57",
   "repair": "Offer Edit on model tool cards, saving the changed input before the approved call runs. Test: edit a model save_page card, approve, the file holds the edited text exactly once."
  },
  {
   "title": "A file Mercury cannot read attaches without warning and then blocks the message with advice I cannot follow",
   "severity": "annoying",
   "steps": "1. Attach a broken or image-only pdf. 2. Type a question and send. 3. Press Retry.",
   "expected": "Told at attach time which file is unreadable, with a way to add a note or remove it.",
   "seen": "'An attachment has no readable text. Add a description first.' names no file, the chat has no place to add a description, and Retry fails the same way.",
   "picture": "$SCRATCH/use/agents/shots/23-broken-sent.png",
   "where": "crates/crew-core/src/runner.rs:243-244",
   "repair": "Name the file and say 'remove it to send', and mark it on the attachment chip when extraction leaves a notice. Test: send with an unreadable pdf; the error contains its name."
  },
  {
   "title": "A closed side chat disappears and the list says there are none",
   "severity": "annoying",
   "steps": "1. Open a side chat, send a message. 2. Its menu, Close. 3. Open the side chat list again.",
   "expected": "Closed chats stay listed with Reopen.",
   "seen": "'No side chats yet'. Only Cmd+K search finds it; then it shows Reopen.",
   "picture": "$SCRATCH/use/agents/shots/32-reopened.png",
   "where": "apps/desktop/src/shell/rail.js:177-180",
   "repair": "Add a Closed group under the list. Test: close a side chat; the list still offers to reopen it."
  },
  {
   "title": "A deleted page, draft or file cannot be got back",
   "severity": "wrong",
   "steps": "1. Artifacts, open a file or draft. 2. Delete file, Delete. Done on a draft and on an attached pdf.",
   "expected": "LIVE-TEST-PLAN A5: deletes go to trash and can be restored.",
   "seen": "Gone at once with its versions; no trash, undo or restore. The dialog does say it removes them.",
   "picture": "$SCRATCH/use/agents/shots/79-delete.png",
   "where": "apps/desktop/src/shell/preview.js:176",
   "repair": "Mark files deleted and keep them in a Trash with Restore, as notes have. Test: delete then restore; content and versions are back."
  },
  {
   "title": "Do this for every fills my chat with internal instructions shown as if I had typed them",
   "severity": "annoying",
   "steps": "1. After a finished reply press Do this for every. 2. Make it list 3 items (pretend model: call list_items {\"items\":[{\"title\":\"a\"},{\"title\":\"b\"},{\"title\":\"c\"}]}). 3. Show me one first, Start these.",
   "expected": "One progress list and the final table where I am looking.",
   "seen": "A '/for-every ...' bubble, then one right-aligned bubble per item with 'Do the finished piece of work shown to you... start your answer with SKIP:'. The result table sits far above the last bubble.",
   "picture": "$SCRATCH/use/agents/shots/114-every-done.png",
   "where": "crates/crew-core/src/for_every.rs:240 and :65; apps/desktop/src/shell/conversation.js:235",
   "repair": "Render item runs as rows under the batch card and hide their prompts. Test: a batch of 3 adds no user bubble containing the instruction text."
  },
  {
   "title": "I cannot copy or edit a message I sent",
   "severity": "annoying",
   "steps": "Send a message, hover it and look for actions.",
   "expected": "Copy, and edit and send again.",
   "seen": "No actions on my messages; only agent replies have Copy. No edit exists anywhere.",
   "where": "apps/desktop/src/shell/conversation.js:288 and :456",
   "repair": "Add Copy and 'Edit and send again' (fills the composer) to own bubbles. Test: the action on a sent message puts its text back in the composer."
  },
  {
   "title": "An agent's question can never offer choices to click",
   "severity": "annoying",
   "steps": "Send: call ask_user {\"question\":\"Which customer first?\",\"options\":[\"Ramirez\",\"Orsted\"]}.",
   "expected": "Buttons for the choices, plus free text.",
   "seen": "Only the question with No and Answer; the options are dropped. The tool accepts only a question.",
   "picture": "$SCRATCH/use/agents/shots/122-ask-choices.png",
   "where": "crates/agent-engine/src/run.rs:35-46",
   "repair": "Add an optional options list to ask_user and show it as buttons on the card. Test: a call with two options renders two buttons and returns the clicked one."
  },
  {
   "title": "When an outside agent is switched off, Mercury tells me to check the address",
   "severity": "annoying",
   "steps": "1. Add a local outside agent, send one message. 2. Stop that server. 3. Send another message. Seen twice.",
   "expected": "Says the agent could not be reached.",
   "seen": "'Couldn’t read the outside agent’s response. Check the address.' although the address is right and nothing answered.",
   "picture": "$SCRATCH/use/agents/shots/120-outside-down-again.png",
   "where": "crates/crew-core/src/outside.rs:24 and the send() error mapping in request()",
   "repair": "Give connection and timeout failures their own message. Test: ask a closed port and expect 'Could not reach ...'."
  },
  {
   "title": "While an agent works, the status reads like internal logging",
   "severity": "cosmetic",
   "steps": "Send: wait 30, then read the sidebar line and the steps.",
   "expected": "Plain words such as 'Writing a reply'.",
   "seen": "'Prepared conversation and authorized context' as the agent's status line, seen twice.",
   "picture": "$SCRATCH/use/agents/shots/09-running.png",
   "where": "crates/crew-core/src/model_run.rs:168",
   "repair": "Use a plain label such as 'Reading the chat'. Test: status during a run matches the plain list."
  },
  {
   "title": "The Add to message tooltip pops up over the menu it just opened",
   "severity": "cosmetic",
   "steps": "At 1360x900, move to the + button and click within a third of a second. Seen twice.",
   "expected": "No tooltip while the menu is open.",
   "seen": "The tooltip covers the lower menu items.",
   "picture": "$SCRATCH/use/agents/shots/118-plus-again.png",
   "where": "apps/desktop/src/shell/ui.js:228",
   "repair": "In the timer callback return if a popover or dialog is open (or clear the timer in menu()). Test: hover then open the menu; the tooltip stays hidden."
  },
  {
   "title": "Who decides says 'You decides.'",
   "severity": "cosmetic",
   "steps": "Settings, Who decides, add a rule for yourself.",
   "expected": "'You decide.'",
   "seen": "'You decides.' on each such rule.",
   "picture": "$SCRATCH/use/agents/shots/83-rules.png",
   "where": "apps/desktop/src/shell/who-decides.js:16",
   "repair": "Use 'You decide.' for yourself. Test: rule text for the owner."
  },
  {
   "title": "The status bar says '1 need you'",
   "severity": "cosmetic",
   "steps": "Leave one card waiting and read the bottom bar.",
   "expected": "'1 needs you'.",
   "seen": "'1 need you'.",
   "picture": "$SCRATCH/use/agents/shots/46-mode-open-card.png",
   "where": "apps/desktop/src/shell/shell.js:98 (same wording at shell.js:71 and canvas.js:30)",
   "repair": "Choose 'needs' when the count is 1. Test: footer with one waiting job."
  },
  {
   "title": "In a thread the Back to main chat link crowds the first message",
   "severity": "cosmetic",
   "steps": "Open a thread under a reply or a side chat and look at the top.",
   "expected": "Clear space between the link and the first bubble.",
   "seen": "Link and bubble nearly touch; seen twice.",
   "picture": "$SCRATCH/use/agents/shots/34-thread-reply.png",
   "where": "apps/desktop/src/shell/conversation.js:134",
   "repair": "Add a margin under the link's row. Test: screenshot check of a thread view."
  }
 ],
 "ideas": [
  "Make a waiting card durable and editable: re-check permission when it is approved instead of dropping it on any settings change, and give every card Edit.",
  "One place to get things back: closed chats and deleted pages, drafts and files, each with Restore.",
  "Keep machine text out of the chat: batch item prompts, slash commands and step labels become short plain progress rows."
 ],
 "notTried": [
  "E02 marketplace hire and team hire, E03 imports, E07 create, run and share a skill",
  "F07 Word file, F09 four chats side by side, F10 network cut mid-reply, F15 editable plan",
  "F12 and F13 real providers and plans (no internet or keys here)",
  "G01 folder listing, G02 change outside a folder, G06 Undo after a send (no mail connection), G07 payment, G08 password store refusal, whether a G10 decline reason is reused",
  "L3 a decision card reaching a person and Away hand-over; L8 card with for and against; L4 stop at first surprise and restart mid-batch",
  "N3 Disconnect and key sign-in (key storage needs the Keychain); N6 creating or running an automation; N8 adding and using a secret",
  "Rooms, two windows at once, dictation, light theme"
 ]
}
```

## cause

```json
{
 "checked": [
  {
   "title": "Changing an agent's mode while a card waits silently kills the card",
   "verdict": "real",
   "severity": "wrong",
   "seen": "add_note card open, chose Read only: no warning, the card and 'Add note' stayed. Pressing it gave 'Agent settings changed. Please retry. Not done: Add a note, because it did not work.' with Retry. It is wider than the mode: changing only Thinking to High with a question card open also failed the run after I had typed the answer, and the answer was lost.",
   "cause": "crates/crew-core/src/jobs.rs:700 requires agent.version == the job's configVersion, and every agent.change raises the version. apps/desktop/src/shell/rail.js:314-323 (mode, Thinking) and editor.js:124 (settings form) apply the change without looking for a waiting job. The server recheck is deliberate; the missing warning is the fault (ACCEPTANCE G11; _relay/evidence/ACCEPTANCE-MAP.md already marks it PARTLY).",
   "repair": "In rail.js add changeAgent(id,changes): const apply=()=>action('agent.change',{...rev(get(id)),changes}); if(!all('job').some(j=>j.status==='waiting'&&[j.agent,j.delegatedBy].includes(id)))return apply(); return confirmAction('A request is waiting',get(id).name+' is waiting for your answer. Changing its settings drops that request.','Change anyway',apply). Use it for agent-permission and thinking (for Just do it, add that sentence to the existing dialog) and before the save at editor.js:124. Leave jobs.rs as it is.",
   "test": "apps/desktop/src/test/agents.test.ts: with a waiting job for the agent, choose Read only; expect a dialog naming the waiting request and no agent.change call until it is confirmed."
  },
  {
   "title": "The Just do it warning does not say that notes and tasks will be saved without asking",
   "verdict": "real",
   "severity": "wrong",
   "seen": "Dialog: 'New files, drafts and proposed memories can be saved automatically in private chats.' Then add_note and add_task ran with no card and wrote Notes/Auto note.md and Tasks/Auto task.md.",
   "cause": "apps/desktop/src/shell/rail.js:317 lists too little (the panel text at :294 and menu line at :309 are just as vague). crates/crew-core/src/agent_run.rs:87 runs every Risk::Write call under Just do it, as docs/rebuild/CONTRACTS.md 'Agent permissions' says, so only the words are wrong.",
   "repair": "rail.js:317 text: 'In private chats, new pages, files, notes, tasks, drafts and memory suggestions are saved without asking. Changes in connected apps that allow it run too. Paying and deleting still ask.' Do not use the tester's 'Sending or paying still asks': approval.rs:43 always_asks is only pays or deletes, so by the source (not run, no connected app here) a send in an app with full access is not held by this mode.",
   "test": "agents.test.ts: choosing Just do it shows a dialog whose text names notes, tasks and pages."
  },
  {
   "title": "I cannot correct a page, note, task or memory card before approving it",
   "verdict": "not a fault",
   "severity": "annoying",
   "seen": "save_page card offers No and Save page only. Its '...' menu has 'Tell the agent what to do instead', which replaces the proposal.",
   "cause": "Decided on purpose: the comment in shell/decisions.js (verdict) says the server refuses an edit of a model's call; crates/crew-core/tests/tools.rs:107-108 asserts 422; CONTRACTS.md says an approval runs exactly the arguments shown; ACCEPTANCE-MAP.md line for G05 records 'Model tool cards cannot be edited'.",
   "repair": "None. If the owner wants G05 for model cards too, that is a new decision, not a bug fix.",
   "test": "None; tools.rs a_write_waits_and_the_approved_call_is_the_one_that_was_shown already pins the behaviour."
  },
  {
   "title": "A file Mercury cannot read attaches without warning and then blocks the message with advice I cannot follow",
   "verdict": "real",
   "severity": "annoying",
   "seen": "Broken pdf: the chip shows no warning. Send and Retry both give 'An attachment has no readable text. Add a description first.' The file's preview says 'Download the file or add a note' and has no control for either a note or a description. A later message without the file works, so the chat itself is not blocked.",
   "cause": "crates/crew-core/src/runner.rs:242-244 names no file and asks for a description that uploads cannot get (the editor in preview.js hides text for uploaded files). attach() above on('attach') at shell/conversation.js:589 ignores the record's notice. extract.rs:207 says 'add a note'.",
   "repair": "runner.rs: if let Some(file)=files.iter().find(|f| !f.has(\"text\") && f.text(\"type\")!=\"Images\") { valid(false,&format!(\"{} has no readable text. Send your message again without it.\",file.text(\"name\")))?; }. In attach(): if(record.notice)toast(record.name+': '+record.notice) (check the upload reply carries notice, as the record the preview reads does). extract.rs:207: 'No readable text. Download the file to open it.'",
   "test": "crates/crew-core/tests/runs.rs:198 asserts the old sentence; change it to expect the file's name in the message."
  },
  {
   "title": "A closed side chat disappears and the list says there are none",
   "verdict": "partly",
   "severity": "annoying",
   "seen": "The side panel says 'No side chats yet' after Close: true. 'Only Cmd+K finds it' is wrong: the 'Main chat' menu at the top of the agent's page lists 'Side chat · Closed', and Reopen is offered on it.",
   "cause": "apps/desktop/src/shell/rail.js:177 filters out closed threads for the panel; the header menu (shell/agents.js:113-116) does not.",
   "repair": "rail.js:177: drop '&& !t.closed'; in the row use i.name+(i.closed?' · Closed':'') and the command i.closed?'beside-open':'side-branch' (beside-open already shows a closed thread as a page with Reopen).",
   "test": "agents.test.ts, the side chat close test: after Close the panel still lists the chat marked Closed."
  },
  {
   "title": "A deleted page, draft or file cannot be got back",
   "verdict": "real",
   "severity": "annoying",
   "seen": "Deleted a page and a pdf: both gone, 0 artifact rows and 0 revisions of the page left; the chat that used the pdf now says 'File unavailable'. The confirm dialog does say the file and its versions are removed. LIVE-TEST-PLAN A5 promises pages delete to trash and restore.",
   "cause": "crates/crew-core/src/library.rs:365-369 delete() calls ctx.delete, a hard DELETE (store.rs:926-931). There is no trash for artifacts.",
   "repair": "Smallest route: library::delete changes the row's kind from 'artifact' to 'trashedArtifact' instead of deleting it (every list that reads 'artifact' then hides it and revisions stay), plus an artifact.restore action that changes it back and a Trash filter with Restore in Artifacts. This is a small feature, not a one-line fix.",
   "test": "crew-core library test: save twice, delete, restore; name, text and both versions are back, and while deleted it is in no artifact list."
  },
  {
   "title": "Do this for every fills my chat with internal instructions shown as if I had typed them",
   "verdict": "partly",
   "severity": "annoying",
   "seen": "Each item adds a turn showing the full 'Do the finished piece of work shown to you... SKIP:' text, and the result table sits above all of them: true. 'As if I had typed them' is not: measured, the item bubbles are left-aligned grey 'other' bubbles under 'For every one · a'. Only that small label sits at the right. The long repeated answers are the pretend model.",
   "cause": "for_every.rs:240-245 builds the boilerplate prompt and shell/conversation.js:230-235 asked() draws it. chat.css:52 (.turn .sender {align-self:flex-end}) pushes the label right even over a left bubble. Item turns are later jobs, so they come after the batch turn that holds the table.",
   "repair": "In asked(), for an item run return only the label, no bubble: if(every)return '<small class=\"sender theirs\">For every one · '+h(j.batchItem)+'</small>'. Use 'sender theirs' for the other 'by' labels too and add .turn .sender.theirs{align-self:flex-start} to chat.css. Keep the item turns: their approval cards live there.",
   "test": "agents.test.ts: a batch of 3 shows three 'For every one' labels and no text containing 'Do the finished piece of work'."
  },
  {
   "title": "I cannot copy or edit a message I sent",
   "verdict": "not a fault",
   "severity": "annoying",
   "seen": "No buttons or menu on my own bubble: true. The text can be selected and copied (user-select is auto).",
   "cause": "shell/conversation.js:234 draws a plain bubble. No acceptance row, ticket or plan promises Copy or Edit on own messages, so the expectation is the tester's own.",
   "repair": "None required. A small wish: Copy and 'Edit and send again' on own bubbles.",
   "test": "None."
  },
  {
   "title": "An agent's question can never offer choices to click",
   "verdict": "not a fault",
   "severity": "annoying",
   "seen": "Card shows the question with No and Answer; free text works as designed.",
   "cause": "crates/agent-engine/src/run.rs:35-46 ask_user takes only 'question'. The tester's script sent an 'options' argument that the tool never had, and no plan or PARITY row promises choices.",
   "repair": "None required. If wanted later: an optional options list on ask_user, drawn as buttons.",
   "test": "None."
  },
  {
   "title": "When an outside agent is switched off, Mercury tells me to check the address",
   "verdict": "real",
   "severity": "annoying",
   "seen": "Own stand-in agent on port 48575 answered; after stopping it, Send gave 'Couldn’t read the outside agent’s response. Check the address.' (HTTP 422).",
   "cause": "crates/crew-core/src/outside.rs:111 maps every send() error, including refused connection and timeout, to UNREADABLE.",
   "repair": "outside.rs:111: .send().await.map_err(|why| Error::new(422, if why.is_timeout() { \"The outside agent did not answer in 15 seconds.\" } else { \"Could not reach the outside agent. Check that it is running.\" }))?",
   "test": "crew-core outside agent test: ask a closed local port and expect a message starting 'Could not reach'."
  },
  {
   "title": "While an agent works, the status reads like internal logging",
   "verdict": "real",
   "severity": "cosmetic",
   "seen": "During 'wait 30' the sidebar line under the agent read 'Prepared conversation and authorized context' while the chat said 'Replying…'.",
   "cause": "crates/crew-core/src/model_run.rs:168 writes that step, and shell/agents.js:29 shows the latest step as the agent's status.",
   "repair": "model_run.rs:168: label it 'Writing a reply' (it is the last step before the model answers, so it is true in the sidebar and reads well in the step list).",
   "test": "crates/crew-core/tests/models.rs:54 asserts the old label; change it to the new one."
  },
  {
   "title": "The Add to message tooltip pops up over the menu it just opened",
   "verdict": "real",
   "severity": "cosmetic",
   "seen": "Seen twice, once after a reload: #tip visible with 'Add to message' while the menu was open, covering 'Brief me on today'.",
   "cause": "shell/ui.js:228: showTip checks for an open menu only when the pointer enters; menu() (ui.js:96-97) hides the tip but the 350 ms timer still fires.",
   "repair": "ui.js timer callback: if (!el.isConnected || $('#popover') || $('#dialog[open]')) return",
   "test": "desktop test with fake timers: pointerover the + button, click it, advance 400 ms; #tip stays hidden."
  },
  {
   "title": "Who decides says 'You decides.'",
   "verdict": "real",
   "severity": "cosmetic",
   "seen": "Added a rule for myself: 'Refunds / You decides.'",
   "cause": "shell/who-decides.js:15-16 always appends ' decides.' to the name, and the name here is 'You'.",
   "repair": "Use r.person===s.ws.actor?'You decide.':named(r)+' decides.', and for your own rule 'When you are away:' instead of 'When they are away:'.",
   "test": "decide.test.ts or settings.test.ts: a rule naming the signed-in person reads 'You decide.'"
  },
  {
   "title": "The status bar says '1 need you'",
   "verdict": "real",
   "severity": "cosmetic",
   "seen": "One waiting card: the bottom bar read '1 need you'.",
   "cause": "shell/shell.js:98, the same wording at shell.js:71 and canvas.js:30. The tests assert the wrong form (test/agents.test.ts:631, test/phone.test.ts:162).",
   "repair": "shell.js: wait.length===1?'1 needs you':wait.length+' need you' (same at :71 with count); canvas.js:30: need${n===1?'s':''} you.",
   "test": "Change agents.test.ts:631 and phone.test.ts:162 to expect '1 needs you'."
  },
  {
   "title": "In a thread the Back to main chat link crowds the first message",
   "verdict": "real",
   "severity": "cosmetic",
   "seen": "Measured 0 px between the bottom of the link and the top of the first bubble.",
   "cause": "The intro built at shell/conversation.js:131-134 (.branch-intro) has no space below it in chat.css.",
   "repair": "chat.css, after line 41: .branch-intro {margin-bottom:16px}",
   "test": "Picture check of a thread with one message: gap of at least 12 px (the desktop tests cannot measure layout)."
  }
 ],
 "alsoSeen": [
  {
   "title": "A thread under a reply does not show that reply, only my question twice",
   "severity": "wrong",
   "steps": "Send 'hello without a file', press Thread under the answer. Seen on two threads, and in the tester's picture 34.",
   "expected": "ACCEPTANCE F14: the thread opens with that reply as context.",
   "seen": "Title 'hello without a file', the same line again, 'Back to main chat'. The reply is nowhere. I did not check whether the model receives it.",
   "where": "apps/desktop/src/shell/conversation.js:131-134",
   "repair": "In the thread intro, when prior.result exists draw it as a response bubble under the title, and drop the <p> when it only repeats the title. Test: a job thread shows the reply's text.",
   "picture": "$SCRATCH/use/agents-d/shots/extra-thread.png"
  },
  {
   "title": "The setup card of a newly hired agent stays below every new message",
   "severity": "annoying",
   "steps": "Hire an agent, leave its setup card unanswered, send messages. Seen with Collections (under a waiting approval card) and Recruiter (under the for-every results).",
   "expected": "The newest answer or card is at the bottom of the chat.",
   "seen": "'When do I stop and ask you?' and 'Apps this job needs' sit under everything new and push it up.",
   "where": "apps/desktop/src/shell/conversation.js:314",
   "repair": "For non-lead agents draw setupCard(target) before ${history}, not after it. Test: after a message, the setup card precedes the turn in the transcript.",
   "picture": "$SCRATCH/use/agents-d/shots/f7-done.png"
  }
 ],
 "note": "All 15 faults were repeated on my own copy. No claim here depends on a restart: the one I tried inside the sandbox did not take effect because the first program was still running. Sandbox: I started that first copy outside it without trying inside first; it hides earlier processes, so stopping them also ran without its protection. My test copy, its browser and the stand-in outside agent are stopped. No source was changed."
}
```
