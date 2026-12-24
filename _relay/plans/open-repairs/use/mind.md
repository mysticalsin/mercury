# mind

## use

```json
{
 "tried": [
  {
   "row": "-",
   "what": "Start the copy, create a workspace, accept the pretend model, add 40 invented notes (EN/FR, links, tags, accents, emoji) to the folder",
   "result": "works",
   "seen": "Notes appeared without import. Graph showed 53 items, 152 links, 14 names. The server and Chrome only started outside the command sandbox."
  },
  {
   "row": "J04",
   "what": "Mind graph map: click and hover a dot, highlight a word, type filters",
   "result": "partly",
   "seen": "Click shows a detail card with Open note, links light up, type chips filter. A highlight with no match changes nothing and says nothing. The hover card can cover the hovered dot."
  },
  {
   "row": "J04",
   "what": "Living brain: 3D map, card drawer, search dock",
   "result": "partly",
   "seen": "'warehouse' lights 2 notes and shows '2 matches'. No message for zero matches. The drawer text is squeezed and linked items are capped at 8."
  },
  {
   "row": "J05",
   "what": "Living brain: 3D, Orbit, Grid and the kind filters",
   "result": "fails",
   "seen": "3D and Grid show 53 items. Orbit shows notes only (10 pages of 4) with no filters. 'Meetings' with none gives a blank area."
  },
  {
   "row": "J06",
   "what": "Mentions without a link: press 'Link to our team'",
   "result": "partly",
   "seen": "'Delivery manager in [[our team]].' written to Daniel Kim.md and a version kept. The graph list offers no dismiss or inspect; the alerts page has dismiss."
  },
  {
   "row": "J07",
   "what": "About 17 questions in English and French, answerable and not",
   "result": "partly",
   "seen": "Go-live dates, budget and contract end were right with the right note first. Berlin, Kestrel marketing director and CEO salary said 'I did not find this'. Helios price returned Northwind and Kestrel prices. 'What did Priya promise?' missed the promise sentence."
  },
  {
   "row": "J07",
   "what": "Change a source file outside Mercury and ask again; ask about a note that contains orders to an AI",
   "result": "works",
   "seen": "97,500 EUR replaced 92,000. The injected text was held back with a plain explanation."
  },
  {
   "row": "J08",
   "what": "'Remind me...' and 'Remember that...' drafts: double-press Save, Discard",
   "result": "partly",
   "seen": "One task file with due 2026-12-25 and priority urgent; discard wrote nothing. The task title keeps 'on Friday to'."
  },
  {
   "row": "J02",
   "what": "Add a text file, a broken PDF and an empty file through File / Photo on Ask",
   "result": "fails",
   "seen": "The text file's content is never found. The empty file is refused but still leaves a note. The broken PDF is accepted without a word."
  },
  {
   "row": "J09",
   "what": "Settings, Search and answers: set Words to Off and ask again",
   "result": "works",
   "seen": "The order changed (Lunch with Priya and Weekly priorities moved to the top), then set back to Usual."
  },
  {
   "row": "J10",
   "what": "Save an answer as a note or live brief",
   "result": "fails",
   "seen": "An answer has no save button, and no live brief exists in the app. PARITY.md lists G-Recall as open."
  },
  {
   "row": "J11",
   "what": "Today and Week: Not today, Stop learning, Clear history, changed list",
   "result": "partly",
   "seen": "All three controls worked and said what they do. 'Priya promised the warehouse export by 11 December' is not listed as a promise."
  },
  {
   "row": "J11",
   "what": "Two notes with different prices for the same licence",
   "result": "works",
   "seen": "Week showed both under Disagreeing with a Choose button."
  },
  {
   "row": "J12",
   "what": "Names and labels, Summaries, Update summaries view",
   "result": "partly",
   "seen": "Counts matched the notes (Daniel Kim in 5) with sources. People tagged 'person' are labelled Topic. Recall, Reflect, World and Experience have no page of their own."
  },
  {
   "row": "J13",
   "what": "Trace the numbers in the graph, Ask, Canvas and the health score",
   "result": "partly",
   "seen": "152 links = 100 direct + 31 same name + 21 similar. Ask and Canvas say 47 links. The health score averages linked notes and tasks done. Drawer says 8 linked items where there are 9."
  },
  {
   "row": "J14",
   "what": "Trigger task, overdue, injection, token and missing-link alerts; snooze, dismiss, mark done, restart, restore",
   "result": "partly",
   "seen": "Each stated a reason; snooze and dismiss survived a restart and 'Restore 2 hidden' brought them back. Task alerts have no open button. A written password raised no alert."
  },
  {
   "row": "K09",
   "what": "Canvas: ready-made views, typed questions, Save view twice, restart, reopen",
   "result": "partly",
   "seen": "Ready-made views show real data and the pinned view reopens after restart. Typed questions return unrelated notes, and two identical pins appear."
  },
  {
   "row": "K10",
   "what": "Daily clock automation two minutes ahead and a note-added automation",
   "result": "works",
   "seen": "The event run logged at 12:53:47 after adding a note and the clock run at 12:55:00, both with steps and a summary. Run now twice logged two runs and made no duplicate task."
  },
  {
   "row": "B2/L2",
   "what": "Search for an amount from an uploaded file in the command palette",
   "result": "fails",
   "seen": "'12,500' gives '0 results' and 'I did not find this'."
  },
  {
   "row": "-",
   "what": "Connections page: online accounts, On this Mac, AI apps, Connect Gmail with no setup (no Sync, Import or Add pressed)",
   "result": "partly",
   "seen": "Each source says what it copies and that it only reads. Connect Gmail explains the missing client ID. At 1360 wide the WhatsApp card title is cut to 'WhatsAp'."
  },
  {
   "row": "-",
   "what": "Connections, Models: use LM Studio for questions",
   "result": "partly",
   "seen": "'LM Studio: running, 1 model' but the Model field is empty and must be typed; Save said 'Enter the name of a model.'"
  },
  {
   "row": "-",
   "what": "Graph, Living brain, Ask, Canvas, Automations, Alerts and Connections at 390x844; graph views at 900x700",
   "result": "works",
   "seen": "Pages reflow and stay usable. Map labels overlap at 390, and the search dock sits below the fold at 900x700."
  }
 ],
 "findings": [
  {
   "title": "A file I add to the brain is saved, but nothing written inside it can ever be found",
   "severity": "wrong",
   "steps": "Mind graph > Ask > File / Photo. Choose a .txt holding 'Acme invoice 4471: 12,500 EUR due 15 January 2027.' Then ask 'What is the amount of the Acme invoice 4471?' and search '12,500' with Cmd+K.",
   "expected": "The amount is found and the file is cited (BRAIN.md B3: words in attachments, each capture 'saved, and searchable').",
   "seen": "'I did not find this' in Ask and '0 results' in the palette. The note holds only the file name, type and size.",
   "picture": "$SCRATCH/use/mind/shots/cmdk-invoice.png",
   "where": "apps/desktop/src/mercury/views/MindHomeView.tsx:261 (body is only a description); crates/crew-core/src/retrieval.rs:445 and crates/workspace-core/src/search.rs never read attachments",
   "repair": "Extract the attachment's text with the existing extractor and give it to retrieval::notes with the note (skip locked notes). Test: upload a txt and a PDF, then find a word that is only inside each."
  },
  {
   "title": "Asking for a price that does not exist gives me other customers' prices instead of 'I did not find this'",
   "severity": "wrong",
   "steps": "Notes hold a Northwind price and a Kestrel yearly value, nothing about a Helios price. Ask 'What is the price of the Helios contract?' (seen twice).",
   "expected": "'I did not find this.'",
   "seen": "'3 matches in your vault' listing Weekly priorities, Northwind price offer 92,000 EUR and Kestrel renewal 64,000 EUR. With a model chosen the same three go to it as evidence.",
   "picture": "$SCRATCH/use/mind/shots/ask-model.png",
   "where": "crates/crew-core/src/retrieval.rs:344. A named word ('Helios') only has to exist somewhere in the vault, not in the source that answers; 2 of 3 words is enough.",
   "repair": "Require every name term to be in the answering source's title or text (or in a note it links to). Test: a no-answer case that names one client while other clients have prices."
  },
  {
   "title": "Searching 'promise' does not find 'promised', so 'What did Priya promise?' misses her promise",
   "severity": "wrong",
   "steps": "Ask 'What did Priya promise?', then 'What did Priya promised?'.",
   "expected": "Both put 'Priya promised the warehouse export by 11 December 2026' first.",
   "seen": "'promise' lists Lunch with Priya first and shows the steering note fourth with only its Attendees line. 'promised' shows the promise sentence first.",
   "picture": "$SCRATCH/use/mind/shots/ask1.png",
   "where": "crates/crew-core/src/retrieval.rs:151 stem(): 'promise' becomes 'promis' but 'promised' becomes 'promi' (the 's' is cut after 'ed'). The same happens to close, release, increase, propose, raise, purchase.",
   "repair": "Strip a final 's' only before the 'ed/ing' step (or only if the original word ended in 's'). Test: stem(x) == stem(x+'d') == stem(x+'s') for promise, close, release, propose."
  },
  {
   "title": "The week page says nobody owes me anything although a note says a customer promised an export",
   "severity": "wrong",
   "steps": "A note holds 'Priya promised the warehouse export by 11 December 2026.' Open Today > Week.",
   "expected": "It is listed under 'Promised to you' and under 'Late'.",
   "seen": "'Nobody owes you anything that is written down.' A test line 'Sofia will send the signed order by 10 December 2026' is listed, so only this wording is missed.",
   "where": "crates/crew-core/src/extract_claims.rs:291 THEY_PROMISE needs 'promised to <verb>', 'will <verb>' or French forms",
   "repair": "Also accept '<Name> promised|committed to <noun phrase> ... by <date>', and word the empty state 'No promise was recognised'. Test with that exact sentence."
  },
  {
   "title": "A password written in a note raises no security alert although the page says it watches for passwords",
   "severity": "wrong",
   "steps": "Add a note 'Admin login for the demo box. password: Tr0ub4dor-demo-123'. Automations > Alerts > Check now.",
   "expected": "A 'contains a credential' alert, since the Security switch says 'A note that holds a password or key'.",
   "seen": "No alert for that note. A note with a ghp_ token is reported at once.",
   "picture": "$SCRATCH/use/mind/shots/alerts2.png",
   "where": "crates/workspace-core/src/defense.rs:163 scrub_secrets knows only private keys, prefixed tokens and database addresses",
   "repair": "Add a rule for 'password|mot de passe|pwd' followed by ':' or '=' and a value with letters and digits; or say 'keys and tokens' on the switch. Test both sentences."
  },
  {
   "title": "My brain health shows '37% critical' for note connections because one new task is not done yet",
   "severity": "wrong",
   "steps": "With 74% of notes linked, save one reminder due tomorrow, then open Mind graph > Canvas.",
   "expected": "'How connected your notes are' reflects links only, or says it also counts tasks and how.",
   "seen": "37%, 'critical', with chips Links 74% and Tasks 0%. It is the plain average of the two.",
   "picture": "$SCRATCH/use/mind/shots/canvas.png",
   "where": "crates/workspace-core/src/graph.rs:507",
   "repair": "Score the link share only under this title and show tasks separately. Test: an open task does not change the connection score."
  },
  {
   "title": "The Living brain detail panel cuts the note text to half a line and undercounts linked items",
   "severity": "wrong",
   "steps": "Living brain > Grid > open 'Comité Banque Verdure 10 décembre' at 1360x900.",
   "expected": "Readable preview and the true number of linked items.",
   "seen": "The preview box is 26 px high for 63 px of text (measured on two notes). Header says 13 links, the list says 'LINKED ITEMS (8)' while there are 9 distinct items.",
   "picture": "$SCRATCH/use/mind/shots/drawer.png",
   "where": "apps/desktop/src/mercury/views/BrainStudioView.tsx:195 (slice(0, 8) then counted) and :411 (preview shrinks in the flex column)",
   "repair": "Count before slicing and show 'and N more'; add flexShrink: 0 to the preview. Test with a note that has 9 neighbours."
  },
  {
   "title": "I cannot keep an answer: no save as note and no live brief",
   "severity": "blocks",
   "steps": "Ask any question and look for a way to keep the answer.",
   "expected": "Save as note, and a live brief that shows the new answer after the source changes (row J10).",
   "seen": "The answer has only source chips; the chat can only be deleted. No live brief exists in the screens.",
   "picture": "$SCRATCH/use/mind/shots/ask1.png",
   "where": "apps/desktop/src/mercury/views/MindHomeView.tsx (answer rendering); docs/rebuild/PARITY.md:517 G-Recall 'open'",
   "repair": "Add 'Save as note' on each answer (question, text, source links) and 'Keep as brief' that stores only the question and reruns it. Test: change a source and reopen."
  },
  {
   "title": "Orbit view shows only notes and drops the filters, so the three brain views disagree",
   "severity": "wrong",
   "steps": "Living brain: compare 3D map, Orbit and Grid.",
   "expected": "All three show the same items and filters (row J05).",
   "seen": "3D and Grid: 53 items with kind filters. Orbit: notes only, '1 / 10' pages of 4, no filters, no tasks, patterns or summaries.",
   "picture": "$SCRATCH/use/mind/shots/orbit.png",
   "where": "apps/desktop/src/mercury/views/BrainStudioView.tsx:207 (pages overview.notes) and :262 (filters hidden in orbit)",
   "repair": "Page filtered.nodes and keep the filter chips. Test: the Tasks filter in Orbit shows the task."
  },
  {
   "title": "A file that is refused still leaves a note saying it was added",
   "severity": "wrong",
   "steps": "Ask > File / Photo > choose a 0-byte .txt.",
   "expected": "A refusal and nothing saved.",
   "seen": "Toast 'An attachment must be between 1 byte and 10 MB.' but Notes/Store/empty.txt.md exists with 'Added from a file', and the note count went up.",
   "picture": "$SCRATCH/use/mind/shots/upload-empty.png",
   "where": "apps/desktop/src/mercury/views/MindHomeView.tsx:255-272 (note saved before the upload)",
   "repair": "Check the size first, and delete the new note if the upload fails. Test: empty and over-10-MB files leave no note."
  },
  {
   "title": "Typed questions on the Canvas answer with a dozen unrelated notes, and French requests are not understood",
   "severity": "wrong",
   "steps": "Mind graph > Canvas, type 'Which clients are waiting for a proposal?' or 'Mes tâches en retard', press Enter.",
   "expected": "The overdue tasks, or an honest 'I did not find this' as on Ask.",
   "seen": "'The 12 best matches for ...' including GDPR training notes and the Welcome note; the French task request shows no task view.",
   "picture": "$SCRATCH/use/mind/shots/pinned.png",
   "where": "crates/workspace-core/src/genui.rs:60-78 (English keywords only) and the topic branch of compile_genui, which uses a search with no floor",
   "repair": "Use the same ranked search and floor as Ask for topic pages and add the French words (tâche, retard, lien). Test both sentences."
  },
  {
   "title": "'Remind me on Friday to...' makes a task titled 'on Friday to send Priya...'",
   "severity": "annoying",
   "steps": "Ask 'Remind me on Friday to send Priya the revised plan, it is urgent' and press Save.",
   "expected": "Title 'Send Priya the revised plan', due Friday, urgent.",
   "seen": "Title 'on Friday to send Priya the revised plan, it is urgent', repeated in tasks, alerts and the daily brief.",
   "picture": "$SCRATCH/use/mind/shots/draft.png",
   "where": "crates/local-brain-server/src/agent.rs:477 strips only a leading 'to '",
   "repair": "Remove the recognised date phrase and urgency words before the 'to ' strip. Test this sentence."
  },
  {
   "title": "People are listed as 'Topic' in Names, even notes I tagged as person",
   "severity": "annoying",
   "steps": "Mind graph > Names and labels, with person notes tagged [person].",
   "expected": "Priya Raman, Marc Leblanc and others shown as Person, with a Person filter.",
   "seen": "All are 'Topic'; the filters are All, Topic, Project.",
   "picture": "$SCRATCH/use/mind/shots/names.png",
   "where": "crates/workspace-core/src/hindsight.rs:510 (people come only from attendees and assignees)",
   "repair": "Add titles of notes tagged person (or client) to the people and account sets. Test one tagged note."
  },
  {
   "title": "A task alert cannot open the task or the note it came from",
   "severity": "annoying",
   "steps": "Automations > Alerts with an overdue task whose source is a note.",
   "expected": "A way to open the source (row J14).",
   "seen": "Only Mark done, Snooze and Dismiss; the source is not named.",
   "picture": "$SCRATCH/use/mind/shots/alerts.png",
   "where": "crates/workspace-core/src/alerts.rs:386 (complete_task is the only action)",
   "repair": "Add an 'Open' secondary action to the task or its source note. Test that the alert carries a target that opens."
  },
  {
   "title": "One long note title makes the whole Canvas page scroll sideways",
   "severity": "cosmetic",
   "steps": "Have a note with a very long title, then open Canvas and show a topic that lists it.",
   "expected": "The title wraps.",
   "seen": "Page 1398 px wide in a 990 px area; the title button is 866 px wide. Content can end up shifted and half hidden.",
   "picture": "$SCRATCH/use/mind/shots/saved.png",
   "where": "apps/desktop/src/mercury/views/GenUiStudio.tsx:428 (note_grid title button does not wrap)",
   "repair": "white-space: normal on that button and min-width: 0 on its column. Test that scrollWidth equals clientWidth."
  }
 ],
 "ideas": [
  "Make everything that goes in readable (attachments, PDFs, pictures), and after each capture show 'saved and searchable' with one line of what was read.",
  "Make Ask stricter and more useful: answer only from passages that name the customer asked about, mark disagreements it already detects on the Week page, and let the person keep the answer as a note or live brief.",
  "Use one set of people, promises and numbers everywhere: a person tagged in a note is a person in Names, a written promise appears on Today, and 'links' means the same on every page."
 ],
 "notTried": [
  "Meetings: none was created, so meeting decisions and risk alerts, meeting filters and 'Open risks' in summaries are untested.",
  "J03 smoothness at 60 and 120 Hz (needs a real screen); 3D orbit, zoom and drag by mouse; graph zoom and Reset buttons; Names label groups.",
  "The meaning search model (not installed): cross-language and paraphrase questions.",
  "Locked notes against Ask, graph and old chats.",
  "Two windows at once, restart in the middle of an answer or automation run, missed clock triggers while stopped, task-added and meeting-added triggers, Pause and Test schedule.",
  "The Link tab of quick capture, connected folders (B2 folder part) and Obsidian-style outside renames.",
  "Connections sync, import and 'Add to Claude Desktop' style buttons were not pressed, on purpose (they read or change real data on this Mac)."
 ]
}
```

## cause

```json
{
 "checked": [
  {
   "title": "A file added to the brain is saved, but nothing written inside it can be found",
   "verdict": "real",
   "severity": "wrong",
   "seen": "invoice.txt uploaded through Ask > File / Photo: Ask says 'I did not find this', Cmd+K '12,500' gives 0 results. A .txt attached to an existing note behaves the same. The same kind of file sent to /api/capture (a PDF) was found. /api/search?q=invoice shows the attachment words in its snippet, but q=4471 returns nothing.",
   "cause": "The tester's cause is half wrong: the index does read attachments (crates/workspace-core/src/vault.rs:743 with_attached). crates/crew-core/src/retrieval.rs:457 then hands rank() only n.body, so the matching note has none of the words and is dropped. Ask, Cmd+K, /search and the agents all go through it. The existing test (crew-core/tests/capture.rs:135) checks only the index.",
   "repair": "Add WorkspaceVault::attached_words(&NoteItem) that reads the index's kept text for each attachment (index.attached(path, stamp)). In retrieval::notes use n.body + those words for note hits. Locked notes are already excluded by without_locked().",
   "test": "crates/crew-core/tests/retrieval.rs: attach a .txt and a PDF to notes, assert retrieval::find returns each note for a word found only inside the file, and nothing after the note is locked."
  },
  {
   "title": "A price that does not exist returns other customers' prices instead of 'I did not find this'",
   "verdict": "real",
   "severity": "wrong",
   "seen": "'What is the price of the Helios contract?' returned Estimation checklist, Weekly priorities, the Northwind price offer (92,000 EUR) and the Kestrel renewal (64,000 EUR). None of them mentions Helios.",
   "cause": "crates/crew-core/src/retrieval.rs:344 only asks that a named word exist somewhere (unknown |= have == 0). The answering source need not hold it: at lines 368-373 two of three words, or enough rare weight, is enough. The 10 no-answer test questions all use names that exist nowhere.",
   "repair": "In rank(): if the question has name terms, require the answering source (heading or body stems) to hold at least one of them, and apply the same gate to the meaning-only path (near). Requiring at least one, not all as the tester proposed, keeps 'Northwind Foods' finding a note titled 'Northwind price offer'.",
   "test": "crates/crew-core/tests/retrieval.rs: add 'How much does the Frankfurt plan cost?' to UNANSWERED (Frankfurt exists only in Data hosting, plan and cost only in the plan items)."
  },
  {
   "title": "'promise' does not find 'promised'",
   "verdict": "real",
   "severity": "wrong",
   "seen": "'What did Priya promise?' listed Lunch with Priya first and only the Attendees line of the steering note. 'promised' put the promise sentence first. Same cause, also seen: 'briefings' gives 'I did not find this' for a note saying 'The briefing is on Monday.'",
   "cause": "crates/crew-core/src/retrieval.rs:151-171 stem() cuts ed/ing/al and then also a final s: promise gives 'promis' but promised gives 'promi'. A plural of an -ing or -al word keeps its ending (briefings gives 'briefing', briefing gives 'brief').",
   "repair": "Reorder stem(): first cut one final 's' or 'x' (not when the word ends in 'ss', len > 3), then ing/ed/al, then a final 'e', then y to i.",
   "test": "Unit test in retrieval.rs: equal stems for promise/promises/promised/promising, close/closed, propose/proposed, briefing/briefings, business/businesses."
  },
  {
   "title": "The week page says nobody owes you anything although a note says somebody promised an export",
   "verdict": "real",
   "severity": "wrong",
   "seen": "'Priya promised the warehouse export by 11 December 2026' is not listed. 'Sofia will send ... by 10 December' is listed under Promised to you and Late. 'Marc committed to the steering pack by ...' and 'Jonas promised the incident report by ...' are also missed.",
   "cause": "crates/crew-core/src/extract_claims.rs:292 THEY_PROMISE accepts only 'will <listed verb>', '(has) promised/agreed to <verb>' and a few French forms. A promised thing (noun) is never matched.",
   "repair": "Add to the alternation: (?:has[ ])?(?:promised|committed[ ]to)[ ](?:(?:me|us)[ ])?(?:the|a|an)[ ][^.!?]*[ ]by[ ] . Change the empty state in apps/desktop/src/shell/today.js:71 and :89 to 'No promise was recognised in your notes and meetings.'",
   "test": "crates/crew-core/tests/records.rs: 'Priya promised the warehouse export by 11 December 2026.' gives a promise with speaker Priya; 'Priya was promised a discount.' gives none."
  },
  {
   "title": "A password written in a note raises no security alert",
   "verdict": "real",
   "severity": "wrong",
   "seen": "'password: Tr0ub4dor-demo-123' gave no alert after Check now. A note with a ghp_ token was reported. The switch says 'A note that holds a password or key'.",
   "cause": "crates/workspace-core/src/defense.rs:163 scrub_secrets knows only private keys, prefixed tokens and database addresses. findings() (line 90), which the alert reads, is built on it.",
   "repair": "Add a labelled-password rule to scrub_secrets: password|passwd|pwd|mot de passe, then ':' or '=', then a value of 6 or more characters holding a letter and a digit; redact the value only. This also keeps it out of model prompts.",
   "test": "crates/workspace-core/src/defense.rs tests: the tester's sentence and 'mot de passe : Abc12345' are found; 'Les mots de passe sont changés tous les six mois.' and 'password: see the vault' are not."
  },
  {
   "title": "Health shows 'critical' for note connections because one new task is not done",
   "verdict": "real",
   "severity": "wrong",
   "seen": "Canvas: 'How connected your notes are' 33% critical with Links 66% and Tasks 0%, the only task being one due tomorrow.",
   "cause": "crates/workspace-core/src/graph.rs:506-507 averages link share and task completion. The card title (genui.rs:101) speaks of links only. The only place the score is shown is this card.",
   "repair": "graph.rs: let score = link_density_pct. Keep the Tasks chip and the task recommendation as they are. The existing test (50, 50, 50) still passes.",
   "test": "graph.rs tests: two notes linked to each other plus one open task give score 100."
  },
  {
   "title": "The Living brain detail panel cuts the text to half a line and undercounts linked items",
   "verdict": "real",
   "severity": "wrong",
   "seen": "Preview box 24 px high for 140 px of text (140 with flex-shrink 0). The note had 12 distinct neighbours and the panel said 'LINKED ITEMS (8)'. The header '18 links' counts several link kinds per pair, so it differs from the item count by design.",
   "cause": "apps/desktop/src/mercury/views/BrainStudioView.tsx:195 returns out.slice(0, 8) and the heading counts the cut list. The preview div (about line 411) has overflowY auto in a flex column, so it shrinks.",
   "repair": "Line 195: return out (the panel already scrolls). Add flexShrink: 0 to the preview div's style.",
   "test": "apps/desktop mercury UI test: a note with 9 neighbours shows 'Linked items (9)' and 9 buttons; the preview has flex-shrink 0."
  },
  {
   "title": "An answer cannot be kept: no save as note and no live brief",
   "verdict": "partly",
   "severity": "annoying",
   "seen": "Ask answers have only source chips. But Canvas > Save view is a live brief: it stores only the question (Views/*.yaml), shows as 'Pinned: ...', and after I added a matching note, reopening it listed the new note. The tester missed it.",
   "cause": "apps/desktop/src/mercury/views/GenUiStudio.tsx (pinCurrentView, pins about line 555) is row J10; _relay/evidence/ACCEPTANCE-MAP.md:133 names it so. No row promises 'Save as note' on an Ask answer. What is true: Ask (MindHomeView.tsx) offers no way to keep an answer.",
   "repair": "Optional and small: in MindHomeView add 'Keep as view' under an answer, calling client.saveView(question, question, 'topic_deep_dive'). Do not build a second brief store.",
   "test": "UI test: the button under an answer posts the question to /api/views."
  },
  {
   "title": "Orbit view shows only notes and drops the filters",
   "verdict": "partly",
   "severity": "annoying",
   "seen": "Orbit: four note cards, '1 / 12' pages, no filter chips, under a header saying 60 items. 3D map and Grid have all kinds and filters.",
   "cause": "apps/desktop/src/mercury/views/BrainStudioView.tsx:207-212 pages overview.notes only and line 262 hides the chips in orbit mode. It is coded on purpose as a sphere with note cards, but J05 asks the views to show the same items.",
   "repair": "Page filtered.nodes instead of unlockedNotes (a card opens the node's source or selects it) and remove the mode !== 'orbit' condition around the chips.",
   "test": "UI test: with the Tasks filter in Orbit the task's card is shown and no note card."
  },
  {
   "title": "A refused file still leaves a note saying it was added",
   "verdict": "real",
   "severity": "wrong",
   "seen": "A 0-byte file and an 11 MB file each left Notes/Store/<name>.md reading 'Added from a file', with no attachment.",
   "cause": "apps/desktop/src/mercury/views/MindHomeView.tsx:258-269 saves the note first and uploads the attachment after. Same entrance as fault 1, different cause.",
   "repair": "quickCaptureFile posts {name, contentBase64, folder: 'Store'} to the existing /api/capture (capture::file refuses before saving and puts the file's words in the note) and shows res.message. An empty file then answers 'There is nothing to save yet.' This does not replace the retrieval fix for fault 1.",
   "test": "UI test: choosing a file makes one POST to /api/capture and no upsertNote. crates/crew-core/tests/capture.rs: empty and over-10-MB files leave no note."
  },
  {
   "title": "Typed questions on the Canvas answer with a dozen unrelated notes, and French is not understood",
   "verdict": "real",
   "severity": "wrong",
   "seen": "'Which clients are waiting for a proposal?' gave 12 notes including GDPR training, while Ask and /api/search gave one. 'Mes tâches en retard' gave 12 notes including Welcome to Mercury, and no task board.",
   "cause": "crates/workspace-core/src/vault.rs:872 generate_genui uses the raw index self.search (matches any word, no floor) instead of retrieval::rank. crates/workspace-core/src/genui.rs:66-79 lens_of knows English words only.",
   "repair": "In api_genui (local-brain-server/src/lib.rs:435) rank with retrieval as /api/search does and pass those hits into generate_genui (keep the raw search only as the default for the MCP caller, or rank there too). Add 'tâche', 'tache', 'retard', 'échéance', 'lien' to lens_of.",
   "test": "genui.rs: 'mes tâches en retard' gives lens commitments. local-brain-server tests: a topic question lists only the notes /api/search returns."
  },
  {
   "title": "'Remind me on Friday to...' makes a task titled 'on Friday to send...'",
   "verdict": "real",
   "severity": "annoying",
   "seen": "Title 'on Friday to send Priya the revised plan, it is urgent' saved to disk and shown in alerts. The page's own suggested question 'Remind me tomorrow to plan my week' makes 'tomorrow to plan my week'.",
   "cause": "crates/local-brain-server/src/agent.rs:477 strips 'to ' only when it starts the text after 'remind me'.",
   "repair": "If the title splits at ' to ' and every word before it is a date word (on, next, this, today, tonight, tomorrow, a weekday), keep what follows. Then drop a trailing ', it is urgent' or 'asap' clause and capitalise the first letter.",
   "test": "local-brain-server tests: both sentences give 'Send Priya the revised plan' and 'Plan my week', with due date and priority unchanged."
  },
  {
   "title": "People are listed as 'Topic' in Names, even notes tagged person",
   "verdict": "partly",
   "severity": "annoying",
   "seen": "All people notes tagged [person] show 'Topic'; filters are All, Topic, Project. Tagging is not a documented way to type a name: people come from attendees, assignees and @mentions, so without meetings everyone is a Topic.",
   "cause": "crates/workspace-core/src/hindsight.rs:510 builds the people set only from 'given' Person names; lines 318-324 fall back to Topic. Note tags are not consulted.",
   "repair": "Add the titles of notes tagged person or people to the people set; for notes tagged client or company give the kind 'Account'.",
   "test": "hindsight.rs tests: a note 'Priya Raman' tagged person is an entity of type Person."
  },
  {
   "title": "A task alert cannot open the task or its source",
   "verdict": "real",
   "severity": "annoying",
   "seen": "The task alert offers only Dismiss, Mark done and Snooze, and names no source. Row J14 asks for a link to the source.",
   "cause": "crates/workspace-core/src/alerts.rs:376-391 gives task_due only the complete_task action. Section.tsx:185 already handles 'open_task' but no task alert offers it.",
   "repair": "apps/desktop/src/mercury/views/AlertsView.tsx: for category task_due add an 'Open task' button that goes to tasks (open_task).",
   "test": "UI test: a task_due alert card has 'Open task' and pressing it goes to the tasks page."
  },
  {
   "title": "One long note title makes the Canvas scroll sideways",
   "verdict": "real",
   "severity": "cosmetic",
   "seen": "At 1360 wide the page scrolls 1398 px in 990; the title button is 866 px in a 350 px column with white-space nowrap and runs out of its card.",
   "cause": "apps/desktop/src/mercury/views/GenUiStudio.tsx:427-437: the title is a .btn (nowrap) inside a flex child without min-width 0.",
   "repair": "Add whiteSpace: 'normal', textAlign: 'left', overflowWrap: 'anywhere' to the button and style={{ minWidth: 0, flex: 1 }} to its wrapping div.",
   "test": "Browser check: with a 180-character title, .lb-scroll scrollWidth equals clientWidth."
  }
 ],
 "alsoSeen": [
  {
   "title": "Saved Canvas views pile up and cannot be removed",
   "severity": "annoying",
   "steps": "Canvas, ask a question, press Save view, open the pin, press Save view twice more.",
   "expected": "One pin per question, with a way to remove it.",
   "seen": "Three identical 'Pinned: ...' buttons and files -2.yaml and -3.yaml; no remove control.",
   "where": "apps/desktop/src/mercury/views/GenUiStudio.tsx:555-570 and api/client.ts (no deleteView); the server already has DELETE /api/views/{id} (vault_routes.rs:56).",
   "repair": "Add a remove button on each pin calling DELETE, and reuse the existing view when the same question is saved."
  },
  {
   "title": "'Which tasks are overdue?' shows a task that is not overdue",
   "severity": "wrong",
   "steps": "Have one task due tomorrow, type 'Which tasks are overdue?' or 'Show my overdue tasks' on the Canvas.",
   "expected": "No overdue task, said plainly.",
   "seen": "A task board with the task due tomorrow, while the numbers above say 0 overdue.",
   "where": "crates/workspace-core/src/genui.rs:102 (the task board always gets all tasks).",
   "repair": "When the request says overdue or retard, pass only tasks due before today and say when there are none."
  },
  {
   "title": "Parts of note titles are listed as names",
   "severity": "cosmetic",
   "steps": "Mind graph > Names and labels with notes titled 'Comité Banque Verdure 10 décembre' and 'Suivi Verdure A'.",
   "expected": "People, companies and projects.",
   "seen": "'Comité Banque Verdure' and 'Suivi Verdure' listed as names, the first at the top of the list.",
   "where": "crates/workspace-core/src/hindsight.rs:297-327 (any run of two capitalised words is a name).",
   "repair": "Skip runs that start with a meeting word (Comité, Suivi, Point, Weekly) through the OPENERS list."
  }
 ]
}
```
