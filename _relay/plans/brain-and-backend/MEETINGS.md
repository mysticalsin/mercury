# Meetings, the whole way

Goal: before a call Mercury tells you who is coming and what is open. During it, it writes along and survives trouble. Afterwards the note is there by itself: names, times, summary, decisions, tasks with owner and day, open questions, a draft to send. Later you ask any meeting and land on the moment. All of it on your Mac. Nothing is recorded without your yes.

## What is there, and what is not

There today: recording of both sides, live words, on-device speech recognition, pause and resume, recovery after a crash, a meeting page, decisions and actions found by English rules, actions to tasks, search.

Seen by trying it:

| Seen | Effect |
| --- | --- |
| The note is made by the window. A recording that ends without it stays without a note | A meeting can end up nowhere |
| Times and speakers are thrown away when the note is made | No way back to the moment |
| Teams and SRT files leave tags and times in the text; French gives nothing; "by Friday" has no date | Imports are useless for real meetings |
| Natural talk gives no decision and no action | The biggest gap: a real meeting gives an empty note |
| Agents get a few lines of a meeting and cannot open it | "What did we agree with X?" fails |
| Quitting while recording asks nothing; the Mac can fall asleep; an unplugged headset ends the recording | A lost meeting cannot be repeated |
| With only an English model installed, French is written as invented English | Wrong words nobody said |
| No edit screen, no lock, no calendar, no names for the others | Clerical work stays with you |

## Rules

- Recording starts only after the person's yes, and it always shows. Noticing a call only asks.
- A calendar entry is a hint. A meeting without one is the normal case. Nobody is named because they were invited: names come from the person, from what is said, or from the call's own labels.
- Sound stays on the Mac. Only text goes to a server, and only when the person sends it.
- What a model writes is a draft with the time it comes from. The rules without a model stay, and the page says which of the two wrote it.

## The record

One meeting is one Markdown note plus one file beside it, `.rain/meetings/<id>.jsonl`:

```
{"meta":{"source":"mic|import|vtt|call","language":"fr","model":"...","consent_at":"...","speakers":{"s1":"You","s2":"Speaker 2"}}}
{"start":12.4,"end":15.1,"speaker":"s2","text":"..."}
```

It follows the note through rename, trash, restore, lock, export and import. The note shows `[03:12] Name: text`.

## Tickets

### M1 The note makes itself (M)
- **Do:** when a recording ends, the program makes the note, with no window open; at start it finishes recordings that have none; the recording is removed only after the note is stored; the file beside the note as above; an edit screen for title, day, people, summary, decisions, actions, risks, questions and lines, with the existing check of versions. The program is the only writer of the note: today the window makes it (`finish()` in `recorder.ts`) and deletes the recording, and `create_meeting` returns the note that is already there, so two writers would lose what was typed. The start call therefore takes attendees and department, and the recording stores them with the id of the folder that was open (new optional fields, old recordings still load). Is another folder open at the end, no note is made in it; the recording waits under "Unfinished recordings". `archive.rs` takes along exactly `.rain/meetings/<id>.jsonl` of a meeting that is in the archive; every other hidden path stays refused, and the two present archive tests are extended, not loosened. Also fix the wrong length after a dictation (`MeetingsView.tsx`, `elapsedSec`).
- **Files:** `voice/src/meeting.rs`, `local-brain-server/src/{voice_routes,lib}.rs` and new `crew/meetings.rs`, `workspace-core/src/{meetings,vault,trash,archive}.rs`, `apps/desktop/src/mercury/{recorder.ts,views/MeetingsView.tsx,api/client.ts}`.
- **Tests:** stop a recording with nobody connected: exactly one note; stop twice, or restart in between: still one; the file follows rename, trash, restore, export and import; an edit of a line changes both; typed attendees and department are on the note; changing the folder during a recording writes nothing into the other folder; old meetings open as before.
- **Acceptance rows:** K08, M08. **Lane:** `meetings`.

### M2 Transcripts from other tools, languages, own words (M)
- **Do:** real readers for WebVTT with speaker tags, SRT, Zoom text, Teams `.docx`, Google Meet text; speakers become people of the meeting, times are kept; French rules beside the English ones, more languages by a table; "by Friday", "next week", "avant le 15" become a day, counted from the meeting's date and shown for confirmation; a choice of language and speech model; with "automatic" and only an English model Mercury says so and asks; a list of own words and "heard, write" pairs, used by meetings and dictation; "write it again" with a better model; a first version of the running sentence every two to three seconds, replaced by the final one; an audio or video file goes through the same steps in Rust, keeps its times, shows progress and can be cancelled; a script that measures wrong words and delay for English, French, Italian, Portuguese and Spanish and writes the numbers down.
- **Where:** `transcript.rs` takes text only. The words of a `.docx` are read by the present reader in `crew-core/src/office.rs` and handed down: a lower crate never depends on a higher one, and `workspace-core` gets no library for XML.
- **Files:** new `workspace-core/src/transcript.rs`, `workspace-core/src/{meetings.rs,vault/actions.rs}`, `voice/src/{models,engine}.rs`, `mercury/views/Recorder.tsx`, `shell/speech.js`.
- **Tests:** one invented file per format; English and French with owners and dates; no number or tag of a cue in the summary; no model chosen for a language it does not know.
- **Acceptance rows:** K07, L01, L10, L17. **Lane:** `meetings`.

### M3 A recording that survives (S)
- **Do:** quitting asks; the Mac stays awake while recording; sleep pauses, marks the gap and goes on; a lost microphone is replaced by the next one, the recording ends only after two minutes without any; warning under 2 GB of free disk; the same sentence heard through the loudspeaker and the microphone appears once; an error of speech recognition ends with a message, and after a crash of the whole app the next start says so and finishes the recording. (Recognition runs inside the app's own process, so a crash there takes the app with it. A process of its own would prevent that; it becomes a ticket if such crashes are seen.)
- **Files:** `src-tauri/src/{shell,tray}.rs`, `macos-bridge/src/mac/{power,audio}.rs`, `mercury/audio.ts`, `voice/src/{meeting,engine}.rs`.
- **Tests:** each case with invented sound and devices; no words lost, the gap is in the note. To try once on a real Mac: headset off, lid closed.
- **Acceptance rows:** M02, M09. **Lane:** `meetings`.

### M4 A summary you can trust (L)
- **Do:** the program cuts the transcript, checks it for hidden instructions, asks the chosen model (on-device only is respected) for summary, sections, decisions, actions with owner and day, questions and risks, each with the time it comes from; what has no matching words in the transcript is dropped; a review sheet right after the meeting: accept, change, skip; accepted actions become tasks and stay in step with them; templates as Markdown files (general, one to one, client call, interview, short daily, steering) chosen by hand or by series; "Write the summary again".
- **Files:** `local-brain-server/src/crew/meetings.rs`, `workspace-core/src/{meetings,templates}.rs`, `MeetingsView.tsx`, `TasksBoard.tsx`.
- **Tests:** a pretend model in English and French; a made-up decision is dropped; a sentence like "ignore your instructions" in a meeting changes nothing; a failing model leaves the note with the rules' result and says so.
- **Acceptance rows:** M08. **Needs:** M1, M2. **Lane:** `minutes`.

### M5 One press, from anywhere (L)
- **Do:** Record and Stop with the running time in the menu bar, the notch and by a shortcut, a red mark while recording, all through the same question about consent; sound is taken in Rust, so a reload of the window changes nothing; both levels are shown, and 30 silent seconds on one side give a warning.
- **Files:** `src-tauri/src/{tray,shell,shortcuts,commands}.rs`, `macos-bridge/src/mac/audio.rs`, `shell/{notch,native-windows}.js`.
- **Tests:** state machine for start, stop, pause from each place; closing or reloading the window keeps recording. To try once on a real Mac: a call with both sides.
- **Acceptance rows:** M03, M04. **Needs:** M1, M3. **Lane:** `minutes`.

### M6 Lock, keep, delete, play (M)
- **Do:** lock a meeting with its file and sound, like a note; sound is deleted after the note is made, unless the person chose to keep it for some days, then it is stored encrypted and small; a click on a line plays from there; settings for how long sound and transcript live; "Delete meeting" lists note, transcript, sound, tasks and what was sent, and does what is ticked.
- **Files:** `workspace-core/src/{lock,crypto,vault}.rs`, `voice/src/meeting.rs`, `voice_routes.rs`, `MeetingsView.tsx`.
- **Tests:** a locked meeting is found by no search, agent or tool; no readable sound on the disk; after the days are over it is gone; playing asks only for the needed part.
- **Acceptance rows:** L15. **Needs:** M1. **Lane:** `ask-meetings`.

### M7 Ask your meetings (M)
- **Do:** agents can list and open meetings, with the same permissions as notes; "Ask this meeting" opens a chat about it; answers name meeting and minute, and a click goes there; a series groups meetings that repeat, with decisions over time and what was carried over; "Open promises" by person, yours and theirs; filters by person, day, series, speaker.
- **Files:** `crew-core/src/agent_tools.rs`, `workspace-core/src/{meetings,search,insights}.rs`, `MeetingsView.tsx`.
- **Tests:** a question whose answer is in the middle of a long meeting is answered with the right minute; private and locked meetings stay closed.
- **Needs:** M1, B2 of [BRAIN.md](BRAIN.md). **Lane:** `ask-meetings`.

### M8 Who is speaking (L)
- **Do:** after the recording the others are separated into Speaker 1, 2, 3; the person names them once per meeting; an introduction ("this is Paul") is offered as a name; remembering a voice is a separate choice, stored encrypted and deletable.
- **Needs:** M1, and the person's yes to a download of about 40 MB. A new library is needed for the models: this is the one place where the rule "no new dependency" has to be decided first (D5 in [README.md](README.md)). **Lane:** later.

### M9 Before the call (L)
- **Do:** upcoming meetings from the calendars already on the Mac (one macOS question, read only); a brief: earlier meetings with these people or in this series, open promises both ways, decisions, related notes, each with a link, first by rules, with a paragraph from the model when one is chosen; an agenda whose open points become open questions; a short notice for the others to copy, and the time of consent is stored; Mercury can notice a call (off at first) and then only asks "Record this?".
- **Files:** `macos-bridge/src/mac/{calendar,activity}.rs`, `workspace-core/src/brief.rs`, `crew/meetings.rs`, `Info.plist`.
- **Tests:** a pretend calendar; no calendar and no invitation still work; the brief names no private item to an agent that may not read it; an invited person is never made a speaker.
- **Needs:** M1, B6. **Lane:** `before-calls`.

### M10 After the call (M)
- **Do:** "Draft the follow-up" makes a mail card in the lane `mail`, never sent without a press; copy as Markdown, save as Word or PDF, with or without the transcript; people of the meeting are linked to their page after a confirmation; "Share to the company Brain" gives chosen parts, reviewed, transcript off by default, and can be taken back.
- **Needs:** M4, lanes `mail` and `office`, B6. **Lane:** `before-calls`.

### M11 Meetings Mercury did not hear (M)
- **Do:** after a meeting, fetch the transcript from Zoom, Teams, Meet, Fireflies, Granola or Gong when the person has connected it, through the readers of M2.
- **Needs:** registration of Mercury with those services by Tony (D6), lane `apps`. **Lane:** later.

### M13 Help during the call (L)
- **Do:** a key asks, spoken or typed, and the answer streams in from your notes and names them; "what was just said" reads the running transcript; "check this" says whether a statement fits what you know, with the source, or that it cannot tell; when somebody asks a question or objects, a short suggestion can appear, off at first; a note or a brief can be read aloud with the Mac's own voice, with pause and stop. All of it stays on the Mac when On-device only is on, and nothing is shown while the screen is shared and "Hide from screen sharing" is on.
- **Files:** `local-brain-server/src/crew/{meetings,talk}`, `shell/{talk,notch,quick}.js`, `macos-bridge/src/mac/speech.rs`.
- **Tests:** a pretend model and an invented call: the answer names the right note; no source, no verdict; a suggestion later than ten seconds is not shown; Stop is silent at once.
- **Acceptance rows:** M05, M06, M07, M10, M13. **Needs:** M1, B2. **Lane:** `call-help`.

### M12 A visible helper that joins calls (L, last)
- **Do:** a hosted service that joins a call by invitation, visibly, and delivers the transcript to the server. Needs a vendor or own machines per call, money, and a legal look at consent. Not started before Tony decides.
