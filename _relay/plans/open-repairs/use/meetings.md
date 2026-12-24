# meetings

## use

```json
{
 "tried": [
  {
   "row": "M03",
   "what": "Record meeting: consent window, Start without the tick, Escape, Not now, copy notice text",
   "result": "works",
   "seen": "Start recording is disabled until the box is ticked; Escape closes the window; the tick is asked anew each time."
  },
  {
   "row": "M01",
   "what": "Four recordings of the made-up meeting with English chosen: live words, level meter, time",
   "result": "partly",
   "seen": "Words appear sentence by sentence and match the sound. Both voices are labelled 'You' (browser has the microphone only). Lines often hold 3 sentences (about 15 s)."
  },
  {
   "row": "M3",
   "what": "Pause for 6 s, then Resume",
   "result": "works",
   "seen": "Says 'Paused. Nothing is being recorded.'; the sentence spoken during the pause is not in the note."
  },
  {
   "row": "M3",
   "what": "Kill the program during a recording, then start it again",
   "result": "works",
   "seen": "Page said 'Mercury stopped answering, so listening ended'. After restart the note existed with all heard lines and '(Mercury closed during this recording...)'. While the program was down the heading still said 'Writing the transcript...'."
  },
  {
   "row": "M1",
   "what": "Go to Tasks and back during a recording, double press Stop",
   "result": "works",
   "seen": "Recording went on; exactly one note, with the typed title, department, attendees and agenda."
  },
  {
   "row": "M08",
   "what": "Judge the recorded note as a manager",
   "result": "fails",
   "seen": "Summary is the two greetings; 0 decisions although the oven was bought from Contoso; 1 action of 3; no risk; the open night shift question is missing."
  },
  {
   "row": "K07",
   "what": "Import VTT sales call, SRT project status, TXT interview, French VTT",
   "result": "partly",
   "seen": "Times and names are kept and no cue tags remain. Sales call: 0 decisions, 0 actions, 0 risks. French: decision, one action with @Julien and a risk found; 'Je vous envoie... avant le 15 janvier' missed."
  },
  {
   "row": "M2",
   "what": "Import a Teams text export with one space between name and time",
   "result": "fails",
   "seen": "Attendees 'Anna Dupont 0' and 'Peter Novak 0', no times."
  },
  {
   "row": "M2",
   "what": "Transcribe a WAV file (standup, meeting.wav), a broken WAV, a broken DOCX, an empty VTT",
   "result": "works",
   "seen": "Good words with times; 'This file has no sound Mercury can read.' and 'Could not read the transcript file'; Save stays disabled for the empty one."
  },
  {
   "row": "M2",
   "what": "French sound file with Language spoken = Automatic and only an English model",
   "result": "works",
   "seen": "Refused with a clear sentence; no invented English."
  },
  {
   "row": "M2",
   "what": "Your words: names and 'heard = write' pairs, then record again",
   "result": "works",
   "seen": "'Contazo/Contazou' became 'Contoso' and 'North Wind' 'Northwind'."
  },
  {
   "row": "K08",
   "what": "Save a text meeting without times or recording",
   "result": "works",
   "seen": "No duration_minutes in the interview and Teams notes."
  },
  {
   "row": "M1",
   "what": "Edit screen: title with accents and emoji, decision, actions with owner and [x], risk; save",
   "result": "works",
   "seen": "File on disk and list show the changes; owners and due phrases are read from the typed lines. Unsaved text is lost on switching meetings."
  },
  {
   "row": "M4",
   "what": "Confirm a day, Add actions to Tasks twice, tick a task in Tasks",
   "result": "works",
   "seen": "No duplicate task; the confirmed date reaches the existing task; ticking the task writes [x] into the meeting note."
  },
  {
   "row": "M4",
   "what": "Write the summary and templates with the pretend model",
   "result": "not possible here",
   "seen": "The pretend model only repeats; page says it could not read minutes and keeps the rules' result."
  },
  {
   "row": "M7",
   "what": "Ask this meeting (budget), click the cited minute",
   "result": "works",
   "seen": "Answer quotes 95,000 euros at 00:14; the click opens the meeting with the passage marked."
  },
  {
   "row": "M7",
   "what": "Ask all meetings: go-live decision, what we agreed with Acme, what I still owe",
   "result": "partly",
   "seen": "Acme answered. Go-live answer lists two other meetings' decisions and not the go-live one. 'What do I still owe?' returns another person's promise."
  },
  {
   "row": "M7",
   "what": "Name a series on two meetings; reload",
   "result": "fails",
   "seen": "series: Billing migration is in both files, the page still says 'Not part of a series' and Filter has no Series."
  },
  {
   "row": "M7",
   "what": "Open promises",
   "result": "partly",
   "seen": "Lists 8 and groups named owners; most of the person's own promises are under 'Nobody named', none under 'Yours'."
  },
  {
   "row": "M10",
   "what": "Draft the follow-up, Show whole draft, Save locally",
   "result": "works",
   "seen": "Mail card with address and subject, 'Saved locally in Drafts. Not sent.' Its summary is the opening talk."
  },
  {
   "row": "M10",
   "what": "Copy as Markdown, Save as Word, Save as PDF with and without transcript",
   "result": "partly",
   "seen": "Files downloaded and readable; emoji in the PDF becomes ? with a note saying so; attendees are not in the export; done actions are not marked."
  },
  {
   "row": "M10",
   "what": "Link people to their pages; Share to the company Brain with preview; Take back",
   "result": "works",
   "seen": "Preview shows the exact words, then 'Waiting for review'; taken back after a second press."
  },
  {
   "row": "M6",
   "what": "Lock a meeting, search and ask for it, wrong then right passphrase",
   "result": "works",
   "seen": "Note and file leave the folder, Ask finds nothing about Karim, wrong passphrase is refused, unlock restores. Old lines were still readable in workspace.sqlite-wal right after locking (not in the database itself)."
  },
  {
   "row": "M6",
   "what": "Delete a meeting with its places list, restore from Trash",
   "result": "works",
   "seen": "Ticks are honoured, the task stays when not ticked, restore from Notes > Trash brings note and file back."
  },
  {
   "row": "M6",
   "what": "How long to keep: 7 days of sound, record, click a line",
   "result": "works",
   "seen": "Consent text then says 'locked away, deleted after 7 days'; an encrypted .sound file exists; a press on a line plays and shows Stop playing."
  },
  {
   "row": "M9",
   "what": "Add a calendar file with two meetings (through /api/capture, the page has no way), Use, Prepare the brief, agenda",
   "result": "partly",
   "seen": "'Coming up' shows both with the right local time; the brief names the earlier meeting, what they still owe and decisions. Risks are not in the brief. No way in the browser to add the file."
  },
  {
   "row": "M13",
   "what": "Help during the call: said, ask, check and hint routes during a browser recording",
   "result": "partly",
   "seen": "said returns the last lines and ask answers naming the Contoso note; check says it cannot tell; the controls and suggestions exist only in the Mac quick window and notch."
  },
  {
   "row": "-",
   "what": "Looked at 1360x900, 900x700 and the narrowest window the tool gives (500 wide, not 390)",
   "result": "partly",
   "seen": "At 900 the list sits above the note, so opening a meeting shows no change; a Confirm button is cut off at 1360."
  }
 ],
 "findings": [
  {
   "title": "A normally spoken meeting comes out with almost no decisions, actions, risks or open questions",
   "severity": "wrong",
   "steps": "1. Record sound/meeting.wav with English chosen (or import a VTT of ordinary talk). 2. Read the note. Imported sales call: 'I'll send you the revised quote by Friday', 'Let's book a follow-up next week'. Project status: 'I will finish the interface tests before 8 January', 'Yes, I will do that'.",
   "expected": "Oven meeting: decision (buy from Contoso), actions 'call Contoso on Monday' and 'send budget to Maria by Friday', the delivery worry, the open night shift question. Each as its own line.",
   "seen": "Oven: 0 decisions, 0 or 1 action, 0 risks; the only open questions are the unticked agenda points. When one line holds several sentences, the single 'action' is all three together, including the decision. Sales call: 0/0/0. Standup: 'I will write the release notes' and 'Tom will call the provider' missed.",
   "picture": "$SCRATCH/use/meetings/shots/11-note-mid.png",
   "where": "crates/workspace-core/src/meetings/rules.rs:52-54 (English knows only 'we decided to', 'agreed to', 'will send/prepare/review', 'risk of', 'blocked by'); crates/workspace-core/src/meetings.rs:294-400 (one line is one item, no sentence split)",
   "repair": "Split each transcript line into sentences before classifying; add \"I will/I'll <verb>\", '<Name> will <verb>', \"let's/let us\", 'we decided/we buy', 'worried/main risk', and take a spoken question answered by 'leave that open' as an open question. Test: meeting.txt as fixture must give the oven decision and the two actions as separate items."
  },
  {
   "title": "The summary is just the greetings, and it goes into the follow-up mail to the customer",
   "severity": "wrong",
   "steps": "Record or import any meeting, read Summary, then type an address and press 'Draft the follow-up'.",
   "expected": "A summary of what the meeting was about, or none when no model wrote it.",
   "seen": "'Good morning Daniel. Thanks for joining. Today we talk about...'. The Acme mail draft opens with 'Claire Dubois: Thanks for your time... Marc Martin: Great. The price is 120,000 euros'. The same text is in Word, PDF, Copy and the Share preview.",
   "picture": "$SCRATCH/use/meetings/shots/25-followup.png",
   "where": "crates/workspace-core/src/meetings.rs:408-412 (first decision plus the first two ordinary lines)",
   "repair": "Leave the summary empty without a model (or build it only from decisions and actions) and leave it out of the mail when empty. Test: a transcript starting with greetings must not have them in the summary."
  },
  {
   "title": "Adding a transcript file throws away the notes already typed, without asking",
   "severity": "blocks",
   "steps": "Meetings > New. Type notes into 'Transcript or live notes'. Press 'Add transcript file' and pick any .txt or .vtt (an empty one too). Press Cmd+Z. Done twice.",
   "expected": "The file is added below the notes, or Mercury asks before replacing them.",
   "seen": "The typed notes are gone and Cmd+Z does not bring them back. An empty file says 'Loaded transcript' and leaves the box empty.",
   "where": "apps/desktop/src/mercury/views/MeetingsView.tsx:221-227 (setTranscript(text); drop and sample use the same way)",
   "repair": "When the box is not empty, append with the existing addWords(text). Test: type, upload, both texts are there."
  },
  {
   "title": "A series you name is saved but never shown, so there is no decisions over time and nothing carried over",
   "severity": "wrong",
   "steps": "Open project-status, 'Not part of a series', type 'Billing migration', Save series. Do the same on standup. Reload.",
   "expected": "'Series: Billing migration · 2 meetings' and a Series filter.",
   "seen": "Both files have 'series: Billing migration', both pages still say 'Not part of a series'; Filter offers no series. Automatic series by title cannot show either.",
   "picture": "$SCRATCH/use/meetings/shots/28-series.png",
   "where": "crates/workspace-core/src/vault.rs:825-829 (overview() uses files.meetings() without meetings::series::mark, unlike load_meetings at line 501-504)",
   "repair": "Make meetings mutable in overview() and call meetings::series::mark on them. Test: overview() of two meetings with the same series has series set."
  },
  {
   "title": "Asking all meetings what was decided about something leaves out the answer",
   "severity": "wrong",
   "steps": "With the project status imported and newer meetings present: Mind graph > Ask, 'What did we decide about the go-live?' (done twice).",
   "expected": "'We decided to move the go-live from 1 February to 15 February', with its minute.",
   "seen": "'From your last meetings:' dark mode and a French pilot. The right meeting only appears as a source button [1] with no line in the answer.",
   "picture": "$SCRATCH/use/meetings/shots/21-golive.png",
   "where": "crates/local-brain-server/src/agent.rs:561-605 (the words decide/decision/meeting list the two newest meetings) and agent.rs:891 (the search hits are written only if there is no other block)",
   "repair": "List the recent meetings only when the search found nothing, or always write the hits first. Test: an older meeting with the asked decision and two newer others."
  },
  {
   "title": "A Teams export with one space before the time makes people called 'Anna Dupont 0'",
   "severity": "wrong",
   "steps": "Add a transcript file with lines 'Anna Dupont 0:03' / text / 'Peter Novak 0:15' / text, then Save.",
   "expected": "People Anna Dupont and Peter Novak, lines with times.",
   "seen": "Attendees 'Anna Dupont 0' and 'Peter Novak 0' on the page and in the file; no times; no action owner.",
   "where": "crates/workspace-core/src/transcript.rs:190-194 (heading() needs two spaces or a tab); crates/workspace-core/src/meetings.rs speaker split then takes the text before the colon as a name",
   "repair": "Accept one space when at least two such headings alternate with text lines, and never accept a name ending in a bare number. Test: the one-space fixture."
  },
  {
   "title": "Your own promises are listed under 'Nobody named'",
   "severity": "wrong",
   "steps": "Record the meeting or import the interview or Teams file, then open 'Open promises' and Tasks.",
   "expected": "'Yours' for what was said on your microphone, the speaker's name for 'I will' or 'We will' said by a named voice.",
   "seen": "'Great, I will send the budget...' (said by You), 'Sophie: We will send you the case study' and the three-sentence recorded action are under 'Nobody named'; the tasks have no owner. In a two-person recording every line says 'You'.",
   "picture": "$SCRATCH/use/meetings/shots/41-promises.png",
   "where": "apps/desktop/src/mercury/views/MeetingLists.tsx:81-87 (only an action that begins with I or je takes its speaker)",
   "repair": "Set the owner in the program from the line's speaker when the sentence holds 'I will/I'll/je vais', also after 'Great,' or 'Agreed,'. Test: 'You: Great, I will send...' gives Yours."
  },
  {
   "title": "Finished actions look the same as open ones, also in the export and follow-up mail",
   "severity": "wrong",
   "steps": "Edit a meeting and start an action with [x], or tick its task in Tasks. Look at the meeting, press Copy as Markdown and Draft the follow-up.",
   "expected": "A done mark or tick box on the page; done items marked or left out of the mail.",
   "seen": "'Book the follow-up' (done) is a plain card; export and mail list it as an action still to do. The note file has [x].",
   "picture": "$SCRATCH/use/meetings/shots/42-actions.png",
   "where": "apps/desktop/src/mercury/views/MeetingsView.tsx:678-690; crates/workspace-core/src/meetings/words.rs:39",
   "repair": "Show a tick box bound to done, and write '(done)' in words.rs. Test: export of a meeting with one done action."
  },
  {
   "title": "Typed title, notes and agenda are gone after a reload, and the chosen language falls back to Automatic",
   "severity": "wrong",
   "steps": "Meetings > New, type a title, notes and an agenda point, choose English, reload the page (done twice).",
   "expected": "The unsent meeting is still there and English is still chosen.",
   "seen": "All three fields are empty and Language spoken is 'Automatic' again.",
   "where": "apps/desktop/src/mercury/kept.ts:3 (kept only in memory); views/SpeechChoice.tsx",
   "repair": "Keep meeting.* in sessionStorage and language and model in localStorage. Test: reload keeps them."
  },
  {
   "title": "The note starts below two boxes of tools, so the summary is off the screen",
   "severity": "annoying",
   "steps": "Open any meeting at 1360x900.",
   "expected": "Title, summary, decisions, actions, risks, questions first; template, mail and export after.",
   "seen": "First screen shows the recorder with language and model choices, the title, a template box with a greyed 'Write the summary', and the mail box. Summary and actions need scrolling. With no meeting open there are also two record buttons ('Record meeting' and 'Live Dictate').",
   "picture": "$SCRATCH/use/meetings/shots/10-note.png",
   "where": "apps/desktop/src/mercury/views/MeetingsView.tsx:630-631 (Minutes and AfterCall come before the summary)",
   "repair": "Move <Minutes> and <AfterCall> below the questions and sections. Test: the Summary heading comes before 'Draft the follow-up'."
  },
  {
   "title": "In a narrower window, clicking a meeting seems to do nothing",
   "severity": "annoying",
   "steps": "Set the window to 900x700, open Meetings, click a meeting in the list. Also start a recording and look for Stop.",
   "expected": "The note (and the running recording) comes into view.",
   "seen": "The view stays on the list; the note starts 1085 px down in a 557 px view. Recording time and Stop are down there too.",
   "picture": "$SCRATCH/use/meetings/shots/36-900-click.png",
   "where": "apps/desktop/src/mercury/styles/rain.css:1340-1344 (one column, list first, nothing scrolls to the note)",
   "repair": "In one column, scroll the section into view when a meeting is chosen, or show list or note with a Back button. Test: at 900 wide the heading is visible after a click."
  },
  {
   "title": "Unsaved changes in the meeting editor are lost when you look at another meeting",
   "severity": "annoying",
   "steps": "Edit a meeting, type a decision, click another meeting, click the first again (done twice).",
   "expected": "The typed text is still there, or Mercury asks before leaving.",
   "seen": "The editor is open again with the old values; the typed text is gone without a word.",
   "where": "apps/desktop/src/mercury/views/MeetingsView.tsx:530 and views/MeetingEdit.tsx (the form state lives only in the component)",
   "repair": "Keep the form with useKept per meeting id, or confirm when it has changed. Test: switch and come back."
  },
  {
   "title": "The Lock form cannot be closed and does not say why its button stays grey",
   "severity": "annoying",
   "steps": "Open a meeting, press Lock, type 'bakery2026' twice, press Escape.",
   "expected": "A Cancel button, Escape closes, and 'at least 12 characters' is written.",
   "seen": "'Lock meeting' stays disabled with no reason; no Cancel; Escape does nothing; the form pushes Edit and Delete onto a new row.",
   "picture": "$SCRATCH/use/meetings/shots/29-lock.png",
   "where": "apps/desktop/src/mercury/views/MeetingKeep.tsx:89-160",
   "repair": "Add the hint under the field and a Cancel button with Escape. Test: a short passphrase shows the rule."
  },
  {
   "title": "In the browser there is no way to add a calendar file, so 'Coming up' stays empty",
   "severity": "annoying",
   "steps": "Look for a place to add an .ics: Meetings, Connections, Brain > Add a source > Files and notes.",
   "expected": "'Add a calendar file' beside 'Before the meeting'.",
   "seen": "None of these takes .ics (the Brain file field lists .pdf .docx ... .pages). Only the program's /api/capture route does; through it the list and brief work.",
   "where": "apps/desktop/src/mercury/views/BeforeCall.tsx (no file field); crates/crew-core/src/capture.rs:254 already reads .ics",
   "repair": "A file button in BeforeCall that posts to /api/capture and reloads upcoming. Test: upload an .ics, the event is listed."
  },
  {
   "title": "The 'Confirm date' button of an action is cut off",
   "severity": "cosmetic",
   "steps": "1360x900, a meeting with an action that has an owner, a spoken date and an unconfirmed day, such as '@Claire take it to the board before 15 January'.",
   "expected": "The whole button inside its card.",
   "seen": "'Confirm 2' only; the button ends at x=1344 while the card ends at x=1243.",
   "picture": "$SCRATCH/use/meetings/shots/42-actions.png",
   "where": "apps/desktop/src/mercury/views/MeetingsView.tsx:682 (flex row without wrapping)",
   "repair": "Add flexWrap: 'wrap' to that div. Test: button right edge within the card."
  }
 ],
 "ideas": [
  "Make the note without a model worth reading: work sentence by sentence, give each promise its speaker, and show each found item with its minute for a quick accept or drop; never present opening talk as a summary.",
  "Put the meeting page in the order a manager reads it (summary, decisions, actions with tick boxes, risks, questions) and gather template, mail, export, share and lock under one 'After the meeting' area below.",
  "Give the browser the two things that exist only elsewhere: add a calendar file in 'Before the meeting', and the call help (what was just said, ask my notes, check this) beside the running recording."
 ],
 "notTried": [
  "Minutes written by a real model, the review sheet (accept, change, skip) and templates: the pretend model cannot produce readable minutes.",
  "'Word it with' the model in the brief, and Ask answered by a model.",
  "Both sides of a call, headset unplug, sleep, menu bar, notch suggestions and the call help controls (Mac app only); suggestions were never switched on.",
  "A true 390 px width (the window would not go below 500), two windows at once, drag and drop of files, a changed vault folder during a recording, low disk space.",
  "Send to department and company server sharing (no server), Teams .docx, Zoom and Google Meet text formats, very long meetings.",
  "Transcript retention actually removing old transcripts and kept sound expiring after its days (all meetings were from today).",
  "One live recording lost the words 'I have two offers. Northwind' at a line start; it did not happen again in the next recording or in file transcription, so it is not reported as a finding."
 ]
}
```

## cause

```json
{
 "checked": [
  {
   "title": "A normally spoken meeting comes out with almost no decisions, actions, risks or questions",
   "verdict": "partly",
   "severity": "wrong",
   "seen": "Recorded oven meeting: 0 decisions, 1 action, 0 risks. meeting.txt imported: the one action is three sentences in one ('Great. I will send the budget... She has to approve it.') and 'I will call Contoso' is missing. Sales: 0/0/0. Standup: 0 actions. Status: 1 decision, 0 actions. French interview ('Je vais vous envoyer... avant vendredi'): 0 actions. Not a fault of the rules: inferring the worry, the open night-shift question or 'We buy...'. The plan gives natural talk to a model (MEETINGS.md M4) and keeps the rules as fallback, and I did not run a model for minutes.",
   "cause": "crates/workspace-core/src/meetings.rs:294-406 classifies a whole line as one item and never splits sentences. crates/workspace-core/src/meetings/rules.rs:52-54 knows only 'will send/prepare/review', 'we decided to', 'agreed to', 'risk of', 'blocked by'. So 'I will call/write/finish', \"I'll send\" and French 'je vais ...' are missed.",
   "repair": "1) meetings.rs: add fn sentences(line)->Vec<String>. Let said = the line after unstamp and (who,text) = transcript::speaker_of(said). Return the line whole if it starts with '- ', '* ', '#' or '(', or if rules::label(said) or rules::label(text) is Some. Else split text where a word ends in . ! ? and the next starts with a capital, and give each part the 'who: ' prefix. Use `.flat_map(labelled).flat_map(sentences)` in the loop (the item type becomes String). 2) rules.rs English acting: add \" will call \", \" will write \", \" will finish \", \" will book \", \" will sign \", \" will share \", \"i'll send \", \"i'll call \", \"i'll write \", \"i'll finish \", \"i'll prepare \"; decided: add \"we decided \", \"we've decided\", \"we agreed\"; risky: add \"main risk\", \"worried about \". French acting: add \"je vais envoyer \", \"je vais vous envoyer \", \"je vais préparer \", \"je vais la préparer\", \"je vais le préparer\", \"j'enverrai \". Leave the rest to the model.",
   "test": "crates/workspace-core/tests/meetings.rs: add meeting.txt as fixture and assert two separate actions ('Daniel: I will call Contoso on Monday and sign the offer.' and 'Anna: I will send the budget to Maria by Friday.'), none containing 'She has to approve it'. Also the VTT line \"I'll send you the revised quote by Friday\" and 'Je vais vous envoyer l'étude de cas avant vendredi' must each give one action. Not compiled; existing unit tests with several sentences on one unlabelled line need a run."
  },
  {
   "title": "The summary is just the greetings, and it goes into the follow-up mail",
   "verdict": "real",
   "severity": "wrong",
   "seen": "Oven summary is 'Good morning Daniel. Thanks for joining...'. The follow-up draft to maria@example.com and Copy as Markdown both carry it under Summary. The sales summary is the opening line plus the price.",
   "cause": "crates/workspace-core/src/meetings.rs:408-412 builds the summary from the first decision plus the first two ordinary lines (prose_lines). The code comment shows the quoting was chosen, but no plan page asks for it and it goes out as if it were a summary.",
   "repair": "meetings.rs: replace lines 410-412 with `let summary = clip_words(&decisions.iter().take(3).cloned().collect::<Vec<_>>().join(\" \"), 320);` and delete prose_lines (declaration at about line 292 and the push at about 404). words.rs already leaves out an empty part and the page hides an empty summary, so the mail needs no change.",
   "test": "crates/workspace-core/tests/meetings.rs: a transcript that opens with greetings and has no decision gives summary == \"\", and words::document of it has no 'Summary' heading."
  },
  {
   "title": "Adding a transcript file throws away the notes already typed",
   "verdict": "real",
   "severity": "blocks",
   "seen": "Typed 'MY TYPED NOTES...', added other.txt: the box holds only the file's line, and Cmd+Z does not restore. With empty.txt the box is empty and the page says 'Loaded transcript from empty.txt'.",
   "cause": "apps/desktop/src/mercury/views/MeetingsView.tsx:221-233, loadTranscriptFile does setTranscript(text) unconditionally (line 227); drop uses the same function. loadSample (line 257) overwrites in the same way (read in code, not tried).",
   "repair": "In loadTranscriptFile: `if (!text.trim()) return say(`${file.name} has no words in it`);` then `if (transcript.trim() && /^\\uFEFF?WEBVTT|-->/.test(text)) return say(\"Save or empty your typed notes first: a caption file has to be added on its own.\");` then `if (!transcript.trim()) dictated.current = 0; addWords(text.trimEnd());` in place of the two lines that reset and set. Do not simply append captions: transcript::read recognises WEBVTT only at the top, so appended cues would be kept raw. In loadSample: return early with a message when the box has words.",
   "test": "apps/desktop/src/test/meetings.test.tsx: type notes, upload a .txt, both texts are in the box; upload an empty file and a .vtt, the typed notes are unchanged."
  },
  {
   "title": "A series you name is saved but never shown",
   "verdict": "real",
   "severity": "wrong",
   "seen": "Saved 'Billing migration' on status and standup. Both files have `series: Billing migration`; after reload both pages say 'Not part of a series' and Filter offers no Series.",
   "cause": "crates/workspace-core/src/vault.rs:829: overview() uses files.meetings() without meetings::series::mark, unlike load_meetings (vault.rs:501-505). The page reads the overview.",
   "repair": "In overview(): bind `mut meetings` in that tuple and add `meetings::series::mark(&mut meetings);` right after the block, before it is used.",
   "test": "crates/workspace-core/tests/meetings.rs: give two meetings the same series and assert vault.overview(false).meetings have series == Some(name). The present series test only checks load_meetings, which is why this passed."
  },
  {
   "title": "Asking all meetings what was decided leaves out the answer",
   "verdict": "real",
   "severity": "wrong",
   "seen": "'What did we decide about the go-live?' answered 'From your last meetings:' with promise and entretien. status appears only as source [1] 'status · 00:06', with no line in the answer.",
   "cause": "crates/local-brain-server/src/agent.rs:561-605: the word 'decide' lists the two newest meetings whatever the question is about. agent.rs:891 writes the search hits only when there is no other block.",
   "repair": "agent.rs, meetings branch: `let found: Vec<_> = citations.iter().filter(|c| c.kind == \"meeting\").filter_map(|c| meetings.iter().find(|m| m.id == c.id)).take(2).collect();` and loop over `found` when it is not empty and the question has no 'recent', 'last' or 'latest', else over meetings.iter().take(2). For a found meeting with no decisions, write its citation excerpt instead of m.summary, and head the block 'From your meetings:'.",
   "test": "crates/local-brain-server/tests/meeting_ask.rs: one older meeting with the go-live decision and two newer ones; the answer contains '15 February'."
  },
  {
   "title": "A Teams export with one space makes people called 'Anna Dupont 0'",
   "verdict": "partly",
   "severity": "wrong",
   "seen": "Attendees 'Anna Dupont 0' and 'Peter Novak 0', no times. The fault is wider: typed notes 'We start at 10:00 on Monday.' and 'Next call Monday 10:00' produced attendees 'We start at 10' and 'Next call Monday 10'. Not reading a one-space line as a heading is on purpose (transcript.rs:192; a test keeps 'Lunch 12:00' notes whole).",
   "cause": "crates/workspace-core/src/meetings.rs:315-332 takes whatever stands before the first ':' as a name, so any clock time makes a person. The heading rule is transcript.rs:190-194.",
   "repair": "meetings.rs, on the condition that pushes the attendee (about line 327): add `&& !(sp.ends_with(|c: char| c.is_ascii_digit()) && rest.starts_with(|c: char| c.is_ascii_digit()))`. Do not loosen heading() to one space as the report proposes: typed_notes_with_times_in_them_are_kept_whole has one-space times alternating with text and would break. Read the one-space form only after a real Teams export shows it.",
   "test": "crates/workspace-core/tests/meetings.rs, typed_notes_with_times_in_them_are_kept_whole: assert that no attendee ends in a digit (today it compares with 'Review' and 'Lunch' only, so 'Review 10' slips through), and add the 'Anna Dupont 0:03' fixture."
  },
  {
   "title": "Your own promises are listed under 'Nobody named'",
   "verdict": "real",
   "severity": "wrong",
   "seen": "All 5 open promises under 'Nobody named', including 'You: Great, I will send the budget to Marc' and 'Sophie: We will send you the case study'; the tasks have no owner. Every line of a browser recording saying 'You' is not a fault: it is microphone only, and telling speakers apart is M8, planned later.",
   "cause": "apps/desktop/src/mercury/views/MeetingLists.tsx:81-87 takes the speaker only when the action begins with I or je, and looks only at lines starting '['. In the program, MeetingActionItem::new has no speaker: 'Sophie: We will' reads as the pronoun 'We' (rules.rs owner()), and the 'You: ' prefix is stripped before the action is made.",
   "repair": "meetings.rs: add fn promised(actions, transcript), called beside every dated() (lines 245, 637, 722). For each action with owner None: (named, text) = speaker_of(&action.text); if ' ' + lower(text) contains ' i will ', \" i'll \", ' we will ', \" we'll \", ' je vais ' or ' nous allons ', set owner = named, else the speaker_of the unstamped transcript line that contains text; skip 'Others' and 'Speaker N'. 'You' already shows as Yours. In words.rs filter out owner 'You' so the mail does not say '(owner: You)'. Trade-off: in a one-microphone room recording the other person's promise will also show as Yours.",
   "test": "crates/workspace-core/tests/meetings.rs: 'You: Great, I will send...' gives owner You; 'Sophie: We will send...' gives Sophie; words::document has no 'owner: You'."
  },
  {
   "title": "Finished actions look the same as open ones, also in export and mail",
   "verdict": "real",
   "severity": "wrong",
   "seen": "Ticked the task: the note file has [x], the page shows a plain card that still offers 'Confirm 2026-12-25', and Copy as Markdown and the follow-up draft list it as an action.",
   "cause": "apps/desktop/src/mercury/views/MeetingsView.tsx:673-694 never reads a.done. crates/workspace-core/src/meetings/words.rs:25-35 does not either.",
   "repair": "MeetingsView.tsx: in the chip row add `{a.done ? <span className=\"chip\">done</span> : null}` and change the button condition to `a.dueDay && !a.done`. words.rs: after the due part, `if action.done { line += \" (done)\"; }`.",
   "test": "crates/workspace-core/tests/meetings.rs: the export of a meeting with one done action contains '(done)'. apps/desktop/src/test/meetings.test.tsx: the done action shows 'done' and no Confirm button."
  },
  {
   "title": "Typed title, notes and agenda are gone after a reload and the language falls back to Automatic",
   "verdict": "partly",
   "severity": "annoying",
   "seen": "Twice: title, notes and agenda empty and Language spoken 'Automatic' after reload. Losing unsent form text on reload is what kept.ts promises (it keeps across pages only). A language choice that does not last is a real nuisance.",
   "cause": "apps/desktop/src/mercury/kept.ts:3 holds everything in a Map in memory, including meeting.language and meeting.model, which are settings (views/SpeechChoice.tsx:17-18).",
   "repair": "kept.ts: for 'meeting.language' and 'meeting.model' also write localStorage under 'mercury.kept/'+slot(key, at), and fall back to it in keptText. If typed meeting text should survive a reload too (note and chat drafts elsewhere in the app do), do the same for the other meeting.* keys in sessionStorage and clear it on sign-out.",
   "test": "apps/desktop/src/test/kept.test.tsx: set meeting.language, vi.resetModules, import again, the value is still there."
  },
  {
   "title": "The note starts below two boxes of tools",
   "verdict": "real",
   "severity": "annoying",
   "seen": "Window 1360x900 (757 px inside): the Summary heading is at y=834 and Decisions and Actions at y=1034. The 'two record buttons' part is not a fault: Live Dictate types into the notes box, Record meeting records.",
   "cause": "apps/desktop/src/mercury/views/MeetingsView.tsx:630-631 renders Minutes and AfterCall above the summary.",
   "repair": "Move the <Minutes> and <AfterCall> lines below the templateSections block (before 'Also found'). Because Minutes also holds the model's review sheet, have it call scrollIntoView on itself when a draft arrives.",
   "test": "apps/desktop/src/test/meetings.test.tsx: the 'Summary' text precedes the 'Draft the follow-up' button in document order."
  },
  {
   "title": "In a narrower window, clicking a meeting seems to do nothing",
   "verdict": "real",
   "severity": "annoying",
   "seen": "At 900x700 the click only highlights the row; the screen stays on the list (picture use/meetings-d/shots/09-900.png). The record button and the note are in the section below.",
   "cause": "apps/desktop/src/mercury/styles/rain.css:1340-1345 puts the list above the note in one column, and MeetingsView.tsx open() (used at line 379) scrolls nothing.",
   "repair": "MeetingsView.tsx: `const detail = useRef<HTMLElement>(null);` on the <section> at line 404, and in open(): `requestAnimationFrame(() => detail.current?.scrollIntoView?.({ block: \"start\" }));`. In two columns it is already in view.",
   "test": "apps/desktop/src/test/meetings.test.tsx: stub scrollIntoView, click a list row, it was called on the note section."
  },
  {
   "title": "Unsaved changes in the meeting editor are lost when you look at another meeting",
   "verdict": "real",
   "severity": "annoying",
   "seen": "Twice: typed a decision, clicked status, clicked sales again: the editor is still open and the field is empty.",
   "cause": "apps/desktop/src/mercury/views/MeetingEdit.tsx: from and form live only in component state, which is unmounted when another meeting is shown (MeetingsView.tsx:530).",
   "repair": "MeetingEdit.tsx: `const [draft, setDraft] = useKept(`meeting.edit.${meeting.id}`);`, start from and form from JSON.parse(draft) when it is set, write JSON {from, form} in an effect on form, and setDraft(\"\") after a save and on Cancel. Keeping `from` keeps the version check.",
   "test": "apps/desktop/src/test/meetings.test.tsx: type in the editor, choose another meeting, come back, the text is there; Cancel, then Edit shows the saved values."
  },
  {
   "title": "The Lock form cannot be closed and does not say why its button stays grey",
   "verdict": "real",
   "severity": "annoying",
   "seen": "'bakery2026' twice (10 characters): 'Lock meeting' disabled, no rule written, no Cancel, Escape does nothing.",
   "cause": "apps/desktop/src/mercury/views/MeetingKeep.tsx:92 requires 12 characters and never says so; LockMeeting (about lines 135-163) sets open and has no way to unset it. The unlock form already has a Cancel.",
   "repair": "In Passphrase, when twice: `<p className=\"mind-note\">At least 12 characters.</p>`. Give it an optional onCancel that renders a 'Cancel' button (type=\"button\") and runs on Escape via onKeyDown on the form; LockMeeting passes () => setOpen(false).",
   "test": "apps/desktop/src/test/meeting-keep.test.tsx: the rule is visible; Escape and Cancel bring back the Lock button."
  },
  {
   "title": "In the browser there is no way to add a calendar file",
   "verdict": "partly",
   "severity": "annoying",
   "seen": "There is a place (Mind graph > Ask > New chat > File / Photo takes any file), but an .ics added there is only attached to a note 'today.ics' and 'Coming up' stays empty, while the page says Saved. The same file sent to /api/capture made the event, the list and the brief. A button in Meetings was never promised (M9 reads the Mac's calendars); .ics reading is promised for captured files (BRAIN.md:78).",
   "cause": "apps/desktop/src/mercury/views/MindHomeView.tsx:254-278: quickCaptureFile makes a plain note with an attachment and bypasses /api/capture, so crates/crew-core/src/capture.rs:179 (the .ics and .eml readers) never runs.",
   "repair": "api/client.ts: add captureFile(name, contentBase64) posting {name, contentBase64, folder: 'Store'} to /api/capture. In quickCaptureFile, for /\\.(ics|eml)$/i call it, say the returned message (or the first 'refused' entry) and return before upsertNote.",
   "test": "apps/desktop/src/test/mercury.test.tsx: choosing an .ics in File / Photo posts to /api/capture and not to the notes route."
  },
  {
   "title": "The 'Confirm date' button of an action is cut off",
   "verdict": "real",
   "severity": "cosmetic",
   "seen": "1360x900: the button ends at x=1274, its card at x=1186, and the note column gets a sideways scroll bar (picture use/meetings-d/shots/13-actions.png).",
   "cause": "apps/desktop/src/mercury/views/MeetingsView.tsx:682: a flex row of chips and button without wrapping.",
   "repair": "`<div style={{ display: \"flex\", gap: 6, flexWrap: \"wrap\" }}>`.",
   "test": "jsdom cannot measure layout: check in the browser that the button's right edge is within the card and the section's scrollWidth <= clientWidth for an action with owner, due phrase and date."
  }
 ]
}
```
