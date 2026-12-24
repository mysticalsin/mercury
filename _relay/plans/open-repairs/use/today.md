# today

## use

```json
{
 "tried": [
  {
   "row": "-",
   "what": "Started my copy, made a workspace, chose the scripted model, restarted once during the schedule test, stopped it at the end",
   "result": "works",
   "seen": "Data survived the restart. start.sh and end.sh had to run outside the sandbox because nohup fails inside it."
  },
  {
   "row": "J01",
   "what": "Opened Today, empty and then full",
   "result": "partly",
   "seen": "First, Needs you, Meetings today, Tasks, Promised to you, Dates nobody is on, What changed, Learning. No greeting, brain, capture bar, recap, suggestions, recent memories or any way to add a task (the B8 design replaced them)."
  },
  {
   "row": "K06",
   "what": "Added 15 tasks on the Tasks page with priority, owner and date (overdue, today, later, none, emoji, accents)",
   "result": "works",
   "seen": "15 files in vault/Tasks with exactly those values. A year typed as 122820 was refused with a clear message."
  },
  {
   "row": "K06",
   "what": "Edit, reorder and reschedule tasks",
   "result": "fails",
   "seen": "Task-file cards offer only move and delete. Columns are newest first, so the task 6 days late was at the bottom."
  },
  {
   "row": "B8",
   "what": "Typed a new date into date fields on Today and on Tasks",
   "result": "fails",
   "seen": "Day 28 saved as 2026-12-02 and day 15 as 2026-12-01; focus jumped away."
  },
  {
   "row": "K06",
   "what": "Added by words: 'call Maria tomorrow at 3' in the Task field, and 'Remind me ...' in Mind > Mind graph > Ask",
   "result": "partly",
   "seen": "The Task field keeps the words as a title with no date. Ask drafts a task with the right date but a title of 'tomorrow to call Maria at 3'; the time is dropped."
  },
  {
   "row": "K06",
   "what": "Marked done on Today, moved back on Tasks; deleted a task and restored one from Notes > Trash",
   "result": "works",
   "seen": "Files changed both ways and restore kept priority and date. The 'Done' and 'Moved to the trash' notices have no Undo."
  },
  {
   "row": "K06",
   "what": "Searched tasks with Cmd K ('invoice', 'elodie', 'welcome kit') and opened one",
   "result": "partly",
   "seen": "Found, accents ignored. Opening it lands on the top of the board and does not show or mark that task (seen once; today.js:112 does the same)."
  },
  {
   "row": "K06",
   "what": "Looked for task projects and repeating tasks",
   "result": "not possible here",
   "seen": "The add form has title, priority, owner and date only; there is no project or repeat field."
  },
  {
   "row": "B8",
   "what": "Double-clicked Add task; added a very long unbroken title",
   "result": "partly",
   "seen": "Only one task was made. The long word runs across the other columns of the board."
  },
  {
   "row": "B8",
   "what": "Delegated a to-do to an agent (Canvas > Needs you > ... > Add a to-do, then Delegate with instructions)",
   "result": "works",
   "seen": "The agent ran and the to-do moved to In progress. Add a to-do is hidden until hover, and task files and note checkboxes cannot be delegated."
  },
  {
   "row": "B8",
   "what": "Wrote 6 notes with promises and decisions in English and French",
   "result": "partly",
   "seen": "Decisions and most 'I will' and 'Name will' lines were read, with working source links. 'He will confirm the budget by Friday' and 'Elodie va reserver' were not listed."
  },
  {
   "row": "B8",
   "what": "Saved 3 meetings from typed notes",
   "result": "partly",
   "seen": "Decisions and Action lines were read and listed under Meetings today. 'Camille: I will call the sponsor tomorrow' became neither a task nor a promise."
  },
  {
   "row": "M9",
   "what": "Brought in an .ics calendar file",
   "result": "not possible here",
   "seen": "Brain > Add a source > Files said 'Unsupported document - week.ics'. The capture window that reads .ics is only in the Mac app."
  },
  {
   "row": "B8",
   "what": "Week page: decided, promised by me and to me, late, disagreeing, new",
   "result": "partly",
   "seen": "Lines had sources; the day rate conflict appeared and 'The first is right' removed it. Two lines were dated 2001."
  },
  {
   "row": "B8",
   "what": "Write to them, Ask again dates, Add a task from 'Dates nobody is on', open source",
   "result": "partly",
   "seen": "The draft is copy only and the added task has the date. It keeps no link back to the note it came from."
  },
  {
   "row": "J11",
   "what": "Not today, Stop learning, Clear history, Start learning; personalise Today",
   "result": "partly",
   "seen": "All four learning controls did what they say. There is no control to personalise Today."
  },
  {
   "row": "H04",
   "what": "Typed 'every weekday at 7, brief me on today' and Fill in",
   "result": "works",
   "seen": "Weekdays 07:00 in the computer's zone, then saved."
  },
  {
   "row": "H04",
   "what": "Sentences with a time zone and in French",
   "result": "fails",
   "seen": "'9 Paris time' and '(Europe/Paris)' stayed America/Bahia; French gave Daily 07:00 'You named no time'."
  },
  {
   "row": "H05",
   "what": "Run now, and runs by the clock (once, daily, hourly, watched notes)",
   "result": "works",
   "seen": "Each left a chat result and a log line; the 13:00 runs showed under Handled."
  },
  {
   "row": "N6",
   "what": "Scheduled morning briefing and 'brief me on today' in chat",
   "result": "fails",
   "seen": "Lists only agent runs and planned runs; nothing about 3 overdue tasks or the meetings."
  },
  {
   "row": "K10",
   "what": "Stopped the program across two daily times, one per 'while away' setting, then restarted",
   "result": "partly",
   "seen": "Skip was logged 'Didn't run - Mercury was closed'. 'Wait until the next time is due' ran at once on restart."
  },
  {
   "row": "N6",
   "what": "Pause a schedule; make a look-first schedule on my notes",
   "result": "works",
   "seen": "Paused showed Next run: Paused; the notes schedule ran at 13:00."
  },
  {
   "row": "H06",
   "what": "A scheduled run that needs approval",
   "result": "works",
   "seen": "Needs you showed it with Review; after Add note the file existed and the entry went away."
  },
  {
   "row": "H08",
   "what": "Approval and question in Needs you; answer, put off to tomorrow, restore",
   "result": "works",
   "seen": "Counts matched on Today, Canvas, footer and page title, and all cleared when done."
  },
  {
   "row": "J14",
   "what": "Alerts: dismiss, snooze, reload",
   "result": "partly",
   "seen": "Both stayed hidden after reload and 'Restore 2 hidden' appeared. Task alerts have no link to their source, and 'disagree' alerts are wrong."
  },
  {
   "row": "-",
   "what": "Notification settings: pause choices, quiet hours, count on title, browser banners, Check access",
   "result": "works",
   "seen": "Quiet hours and Show count were kept after reopening the page. No real banner or quiet-hour behaviour was observed."
  },
  {
   "row": "-",
   "what": "Today, Week, Tasks and the schedule window at 900x700 and 390x844",
   "result": "works",
   "seen": "Nothing cut off or overlapping with normal titles."
  }
 ],
 "findings": [
  {
   "title": "Typing a due date saves a wrong day after the first digit",
   "severity": "blocks",
   "steps": "Today > Tasks, on a task that already has a date: click the date field, press Right twice to reach the day, type 2 then 8. The same on Mind > Tasks for a note or meeting action.",
   "expected": "The 28th is saved.",
   "seen": "'2' is saved at once as day 02, the page redraws, focus goes to the page body and '8' is lost. File showed due 2026-12-02; on Tasks, typing 15 saved 2026-12-01; typing a year saved before month and day.",
   "picture": "$SCRATCH/use/today/shots/30-datebug.png",
   "where": "apps/desktop/src/shell/today.js:163-167 (save on every change, then redraw); apps/desktop/src/mercury/views/TasksBoard.tsx:288-293 (field re-keyed on its own value)",
   "repair": "Save on blur or Enter, or when the value comes from the picker, and do not redraw or re-key the field while it has focus. Test: send the keys 2, 8 into the day part and expect one save with day 28."
  },
  {
   "title": "A task added on the Tasks page cannot be changed: no new date, title, owner or priority, and no reordering",
   "severity": "blocks",
   "steps": "Mind > Tasks, add a task due next week, then try to move its date or fix its title. Look on Today too.",
   "expected": "Open the task and change it; columns sorted by date or reorderable (K06).",
   "seen": "The card has only 'In progress', 'Completed' and delete. Note and meeting items have a date field, task files do not. Today only lists tasks due now or undated, so a later task cannot be rescheduled anywhere in the pages I used. Newest is on top and overdue is not marked.",
   "picture": "$SCRATCH/use/today/shots/07-tasks-full.png",
   "where": "apps/desktop/src/mercury/views/TasksBoard.tsx:212-270",
   "repair": "Give task cards an edit row (title, date, owner, priority) using the existing patchTask, sort each column by due date and mark overdue. Test: change the date of a future task file from the board and read the file."
  },
  {
   "title": "A renewal disappears from Today when any unrelated task is due the same day",
   "severity": "wrong",
   "steps": "Write a note 'The contract renews on 2027-01-04.' Add the task 'Order the welcome kit' due 2027-01-04. Open Today. Then complete that task, and restore it.",
   "expected": "'Dates nobody is on' shows the renewal in all three states.",
   "seen": "Hidden while the welcome kit task is open, shown with 'Add a task' once it is done, hidden again after restoring.",
   "picture": "$SCRATCH/use/today/shots/23-today-c.png",
   "where": "crates/crew-core/src/recap.rs:205 (parsed(&task.due) == Some(day) alone counts as covered)",
   "repair": "Drop that clause or require a shared name or word as well. Test: a date and an unrelated task on the same day, the date is still listed."
  },
  {
   "title": "Late tasks I gave to my team are nowhere on Today",
   "severity": "wrong",
   "steps": "Add 'Collect references' owner Priya, due two days ago, and 'Send the signed NDA' owner Maria, due today. Open Today.",
   "expected": "Today shows what others owe me and is late.",
   "seen": "Neither is in First, Tasks or Promised to you. They appear only under Week > Late and in Mind > Automations > Alerts.",
   "picture": "$SCRATCH/use/today/shots/11-today-tasks.png",
   "where": "crates/crew-core/src/recap.rs:273-276 (only tasks with no owner; 'theirs' holds promises only)",
   "repair": "Add owned tasks that are due or late to Promised to you (or a 'Given to others' list) with the owner and 'Write to them'. Test: today.read returns a task assigned to Priya that was due yesterday."
  },
  {
   "title": "The morning briefing says there is nothing while tasks are overdue and meetings are on",
   "severity": "wrong",
   "steps": "With overdue tasks and meetings today, create 'every weekday at 7, brief me on today' and press Run now; or type 'brief me on today' to Mercury.",
   "expected": "The same content as the Today page.",
   "seen": "'0 waiting for a decision. 0 completed today. 0 scheduled later today.' The second time it listed my own chat commands as completed. No task, meeting or promise.",
   "picture": "$SCRATCH/use/today/shots/38-ran.png",
   "where": "crates/crew-core/src/runner.rs:58 and 91-131 (the phrase maps to /today, which counts only jobs and schedules)",
   "repair": "Build /today from the same data as today.read (first, meetings, tasks, promised to you). Test: /today with one overdue task names it."
  },
  {
   "title": "A schedule sentence ignores the time zone and French, and says the opposite",
   "severity": "wrong",
   "steps": "New schedule > Describe it: 'every Monday at 9 Paris time review the sales pipeline', then 'every Friday at 17:00 (Europe/Paris) ...', then 'tous les lundis a 8h30 prepare ma semaine' (with accents), each followed by Fill in.",
   "expected": "Europe/Paris and Monday 08:30, or a clear 'I could not read that'.",
   "seen": "09:00 and 17:00 in America/Bahia with 'The time you wrote, in your time zone' and 'Paris time' left in the task. French gives Daily 07:00 with 'You named no time, so this is a starting point'.",
   "picture": "$SCRATCH/use/today/shots/43-french.png",
   "where": "apps/desktop/src/shell/schedule-language.js:4-47 (parser) and :95 (reason text)",
   "repair": "Read 'IANA zone' and '<city> time' into the zone, add the French cadence words, and say the time was not understood when a time-like word is left over. Test propose() with these three sentences."
  },
  {
   "title": "'Wait until the next time is due' runs the missed job as soon as Mercury starts",
   "severity": "wrong",
   "steps": "Daily schedule two minutes ahead with 'While the server is away: Wait until the next time is due'. Stop the program, pass the time, start it again.",
   "expected": "Nothing runs until the next day, as the words say.",
   "seen": "It ran at once on restart, and so did a one-time schedule with the same default. The other choice, Skip, was correctly logged 'Didn't run'.",
   "picture": "$SCRATCH/use/today/shots/48-after-restart.png",
   "where": "apps/desktop/src/shell/schedules.js:112 (label) against crates/crew-core/src/schedules.rs:421-447 (only Skip is skipped; Wait runs the latest due time)",
   "repair": "Rename to 'Run it once when Mercury is back'. Test: the label and the Rust behaviour for Wait are asserted together."
  },
  {
   "title": "Meeting actions that name somebody else land in my own tasks",
   "severity": "wrong",
   "steps": "Save meeting notes with 'Action: Jonas to update the staffing plan' and, in French, 'Action : Elodie reserve la salle avant vendredi' (with accents). Open Today when due or undated.",
   "expected": "Jonas's and Elodie's actions are listed as theirs.",
   "seen": "Both are under my Tasks with 'Mark done' and no owner. The Jonas one showed once I gave it today's date (edited in the meeting file).",
   "picture": "$SCRATCH/use/today/shots/96-jonas.png",
   "where": "crates/workspace-core/src/meetings/rules.rs:136 (owner() only knows 'will', 'va', 'doit' and a few future forms)",
   "repair": "After an action label, take a leading attendee name ('Name to ...', 'Name + verb') as owner, and mark actions with no known owner. Test: 'Action: Jonas to update the plan' gives owner Jonas."
  },
  {
   "title": "A promise made to me can never be marked as received",
   "severity": "wrong",
   "steps": "Note: 'Sofia will send the signed statement of work by 2026-12-23.' Look for a way to say she sent it: Today, Week, Brain > Records.",
   "expected": "A 'Received' or 'Done' button that removes it from Promised to you and Late.",
   "seen": "Today offers only 'Ask again' and 'Write to them'; Week and Records only open the source. Unless the note itself is edited it stays open and late for good.",
   "picture": "$SCRATCH/use/today/shots/23-today-c.png",
   "where": "apps/desktop/src/shell/today.js (theirs line, about line 61); crates/crew-core/src/recap.rs:130-175",
   "repair": "Add a 'Received' action kept per person like today_asks, skipped by promises(). Test: after it, today.read and today.week no longer list the line, and it can be restored."
  },
  {
   "title": "The week page dates things in the year 2001",
   "severity": "wrong",
   "steps": "Save meeting notes with 'Decision: We move the go-live to January 11.' and 'Decision: The pilot starts on 1 February.' Open Today > Week.",
   "expected": "Jan 11, 2027 and Feb 1, 2027, or no date.",
   "seen": "'Thu, Jan 11, 2001' and 'Thu, Feb 1, 2001'. Brain > Records prints the raw 'Date - --01-11', and such dates never appear under 'Dates nobody is on'.",
   "picture": "$SCRATCH/use/today/shots/24-week.png",
   "where": "crates/crew-core/src/extract_claims.rs:196-200 (stores --MM-DD); crates/crew-core/src/recap.rs:347 passes it on and unattended() cannot parse it; apps/desktop/src/shell/time.js:40 (Date.parse gives 2001)",
   "repair": "Resolve a yearless date to the first such day on or after the day it was said, before showing or comparing. Test: 'January 11' said on 2026-12-24 gives 2027-01-11 in week and unattended."
  },
  {
   "title": "Every new note adds a task called 'First checklist item'",
   "severity": "wrong",
   "steps": "Notes > New, type a title, click in the text, type, Save. Open Today.",
   "expected": "Only what I typed.",
   "seen": "The note is saved with '- [ ] First checklist item' above my text. Two such tasks appeared on Today and Records offered to join them as 'Said twice'.",
   "picture": "$SCRATCH/use/today/shots/22-today-b.png",
   "where": "apps/desktop/src/mercury/views/NotesStudio.tsx:434",
   "repair": "Start a new note with an empty body (body: from ?? ''). Test: New, type, save, and the file has no checkbox."
  },
  {
   "title": "Alerts say my notes disagree when nothing does",
   "severity": "wrong",
   "steps": "Save one meeting with 'Risk: two consultants are not available in January.' Open Mind > Automations > Alerts.",
   "expected": "One open-risk alert.",
   "seen": "Four cards, 'Your notes disagree about Alpine Bank / Camille / Jonas / Camille Roy', each with that same open risk as its text.",
   "picture": "$SCRATCH/use/today/shots/97-alerts.png",
   "where": "crates/workspace-core/src/alerts.rs:429 (the 'contradictions' field holds open risks, see hindsight.rs:111)",
   "repair": "Title it 'Open risk that names <who>', show each risk once, and rename the field. Test: one risk, one alert, no word 'disagree'."
  },
  {
   "title": "'Remind me on Friday to ...' keeps the day words in the task title and loses the time",
   "severity": "wrong",
   "steps": "Mind > Mind graph > Ask: 'Remind me tomorrow to call Maria at 3', then 'Remind me on Friday to send the Orion NDA'.",
   "expected": "'Call Maria' due tomorrow at 3; 'Send the Orion NDA' due Friday.",
   "seen": "Drafts titled 'tomorrow to call Maria at 3' and 'on Friday to send the Orion NDA'; dates right, the hour nowhere but in the title.",
   "picture": "$SCRATCH/use/today/shots/93-remind.png",
   "where": "crates/local-brain-server/src/agent.rs:476-477 (only strips a leading 'to ')",
   "repair": "Cut the day and time words before the first ' to ' from the title, and keep the time or say it was not kept. Test both sentences for the title."
  },
  {
   "title": "A waiting approval or question is shown twice on Today and breaks the First block",
   "severity": "annoying",
   "steps": "Make an agent ask for approval or ask a question, then open Today.",
   "expected": "One full-width line.",
   "seen": "Under First the label sits alone on the left, the card is squeezed into the right half with 'Not today' under it, and the same card repeats under Needs you.",
   "picture": "$SCRATCH/use/today/shots/52-needs.png",
   "where": "apps/desktop/src/shell/today.js:55 (the whole ticket goes into the button column) and :63-66",
   "repair": "Render the ticket in the main column and leave out of Needs you what First already shows. Test: one waiting job appears once."
  },
  {
   "title": "The schedule proposal runs its words together",
   "severity": "cosmetic",
   "steps": "New schedule, describe it in one sentence, press Fill in.",
   "expected": "Value and reason on separate lines.",
   "seen": "'brief me on todayThe first words of the task.', 'Look first - OffEvery time runs.' The schedule detail also shows Owner 'local@example.invalid'.",
   "picture": "$SCRATCH/use/today/shots/34-filled.png",
   "where": "apps/desktop/src/shell/schedules.js:101 with no rule in schedules.css; apps/desktop/src/shell/schedule-details.js:92 (raw address)",
   "repair": "Add .schedule-why small{display:block} and show who(item.owner). Test: screenshot or computed style of the two lines."
  }
 ],
 "ideas": [
  "Make one editable task line used everywhere (Today, Tasks, search result): click to change date, title, owner, or delegate; overdue marked; 'Done' with Undo; and a single 'add by words' box at the top of Today.",
  "Let the 7:00 briefing be the Today page in words, including what my team owes me and is late, with 'Received' and 'Write to them' on each promise.",
  "Ask 'Whose is this?' once when a meeting action or promise has no clear owner or year, instead of silently filing it as mine or dating it 2001."
 ],
 "notTried": [
  "Real Mac calendar, upcoming meetings and the before-call brief (M9); the after-call follow-up, Save as Word and PDF buttons (M10) were seen but not pressed.",
  "A watched web page (no internet) and a watched folder (I connected no folder); a Monthly schedule; room schedules.",
  "A change of day: whether 'Not today' returns tomorrow and whether 'Ask again' brings a promise back on its day.",
  "Real notification banners, quiet hours in effect, the notch, and a run missed through sleep (H07).",
  "Two windows at once, the back button, and reload in the middle of a save.",
  "Mail drafts waiting in Needs you."
 ]
}
```

## cause

```json
{
 "checked": [
  {
   "title": "Typing a due date saves a wrong day after the first digit",
   "verdict": "real",
   "severity": "blocks",
   "seen": "Today, 'Call the Orion sponsor' (12-24): Right, Right, 2 saved 2026-12-02 at once, focus went to BODY, the 8 was lost and the file read due: \"2026-12-02\". Mind > Tasks, meeting action (12-29): typing 15 wrote (due 2026-12-01) into the meeting file. The calendar picker is the only way round.",
   "cause": "apps/desktop/src/shell/today.js:162-169 saves on every `change`, then set() calls again() which redraws the page. apps/desktop/src/mercury/views/TasksBoard.tsx:286-293 does the same and re-keys the input on `${read}:${tk.version}:${tk.due}`. A date field fires `change` for each digit that leaves a valid date; the <1970 guard only covers the year.",
   "repair": "Mark a date field as being typed on keydown (any key but Tab and Enter). While marked, ignore `change`; save once on focusout or Enter if the value differs, and clear the mark. A picker choice (no keydown) still saves at once. Apply in the today.js listener (due and ask-again) and the TasksBoard input, with no redraw or re-key while the field has focus.",
   "test": "apps/desktop/src/test/today.test.ts: keydown '2', change(…-02), keydown '8', change(…-28), focusout; expect exactly one tasks.set with day 28. The same for the board in mercury.test.tsx."
  },
  {
   "title": "A task added on the Tasks page cannot be changed: no new date, title, owner or priority, and no reordering",
   "verdict": "real",
   "severity": "wrong",
   "seen": "Each task card has only 'In progress', 'Completed' and delete. Overdue is not marked and order is not by date. A task due 12-28 is not on Today, so it cannot be rescheduled there either. The agent has add_task but no tool to change a task. The only way round is delete and add again, so I rate it wrong rather than blocks. K06 promises reorder and schedule.",
   "cause": "apps/desktop/src/mercury/views/TasksBoard.tsx:212-270: the task-file card renders status buttons and Trash only; move() at :106 is the only patchTask call and sends status. patchTask (api/client.ts:1038) already accepts title, due, assignee and priority.",
   "repair": "On the task card add an Edit toggle with title, date, owner and priority fields saved through the existing patchTask (date field with the same typing guard as fault 1). Sort each column by due date (undated last), then priority, and mark overdue. Hand-made drag order would need a new stored field: that is the owner's decision.",
   "test": "apps/desktop/src/test/mercury.test.tsx: edit the date and title of a future task card and expect one patchTask with them; an earlier due task renders above a later one and is marked overdue."
  },
  {
   "title": "A renewal disappears from Today when any unrelated task is due the same day",
   "verdict": "real",
   "severity": "wrong",
   "seen": "'The contract renews on 2027-01-04.' plus task 'Order the welcome kit' due that day: 'Dates nobody is on' gone. Task completed: shown with 'Add a task'. Restored: gone again.",
   "cause": "crates/crew-core/src/recap.rs:204-205: `parsed(&task.due) == Some(day)` alone counts the date as covered. The plan (BRAIN.md:110) promises dates 'that nobody works on'.",
   "repair": "recap.rs:205: `(parsed(&task.due) == Some(day) && !title.is_disjoint(&said)) || title.intersection(&said).count() >= 2 || …`. A task made with 'Add a task' carries the line's words, so it still covers.",
   "test": "crates/crew-core/tests/today.rs: a renewal date and an unrelated task due that day; the renewal stays in `unattended`."
  },
  {
   "title": "Late tasks I gave to my team are nowhere on Today",
   "verdict": "real",
   "severity": "wrong",
   "seen": "'Collect references' (Priya, 2 days late), 'Check travel budget' (Marc, late) and 'Send the signed NDA' (Maria, due today) are in no section of Today. They show under Week > Late without the owner's name, and in Alerts with it.",
   "cause": "crates/crew-core/src/recap.rs:273 keeps only `t.owner.is_empty()` tasks; `theirs` (:276) is built from promises only. So with just delegated late tasks the section says 'Nobody owes you anything that is written down.'",
   "repair": "In read() also return `given`: open tasks with an owner and due <= today, leaving out those whose (source, words) is already a line in `theirs` (a meeting action is both). today.js shows 'Given to others' with owner, date and 'Mark done' (and 'Write to them' if a draft is made for it).",
   "test": "crates/crew-core/tests/today.rs: today.read returns a task assigned to Priya that was due yesterday, once."
  },
  {
   "title": "The morning briefing says there is nothing while tasks are overdue and meetings are on",
   "verdict": "real",
   "severity": "wrong",
   "seen": "'brief me on today' with several overdue tasks and meetings today: '0 waiting, 0 completed, 0 scheduled'. '/today' next listed 'brief me on today' as completed. Later runs, including both scheduled ones, listed only earlier /today commands.",
   "cause": "crates/crew-core/src/runner.rs:91-131 today() reads only `job` and `schedule` entries of the room; :58 routes the sentence to it. It never reads tasks, meetings or promises.",
   "repair": "Make recap's read() pub(crate) and have today() print First, Meetings today, Tasks and Promised to you from it, but only when the job has no room (a room answer must not show private tasks). Keep waiting and scheduled; drop earlier briefing runs from 'completed'. Do it after fault 4 so delegated tasks are included.",
   "test": "crates/crew-core/tests/today.rs: /today with one overdue task and a meeting today names both; a second run does not list the first as completed."
  },
  {
   "title": "A schedule sentence ignores the time zone and French, and says the opposite",
   "verdict": "real",
   "severity": "wrong",
   "seen": "'every Monday at 9 Paris time …' and 'every Friday at 17:00 (Europe/Paris) …' gave America/Bahia, 'The time you wrote, in your time zone', with the zone words left in name and task. French gave Daily 07:00 'You named no time'. French cadences were never promised; the false reason is the fault there.",
   "cause": "apps/desktop/src/shell/schedule-language.js:4-47 reads English cadence and 'at H' only, no zone; :83 takes the window's zone; :95 has two fixed reasons, one of them 'You named no time'.",
   "repair": "After readTime, consume `(Area/City)`, `Area/City` or `<City> time` and match it against Intl.supportedValuesOf('timeZone') into settings.zone; use it with the reason 'The zone you named'. When nothing was parsed but the text holds a time or cadence word (digit+h, 'tous les', 'chaque', 'at N'), say 'I could not read the time in your sentence'. French cadence words are a small separate addition for the owner to decide.",
   "test": "apps/desktop/src/test/first-hour.test.ts (already tests findSchedule): the three sentences give Europe/Paris twice, and for French a reason that does not say no time was named."
  },
  {
   "title": "'Wait until the next time is due' runs the missed job as soon as Mercury starts",
   "verdict": "real",
   "severity": "wrong",
   "seen": "Daily-wait, Once-wait and Daily-skip due 13:42; program stopped 13:40, started 13:44:02. Daily-wait and Once-wait ran at 13:44:03. Daily-skip did not and reads 'Missed while the Mac was off'. The running once is on purpose (A6, and the comment in schedules.rs); only the label is wrong.",
   "cause": "Label at apps/desktop/src/shell/schedules.js (select 'away', about line 112) and schedule-details.js:95, against crates/crew-core/src/schedules.rs:421-447, where only Skip is skipped and Wait runs the latest due time once.",
   "repair": "Change the text in both places to 'Run it once when the server is back' (stored value stays Wait).",
   "test": "A vitest that the option and the detail line read 'Run it once…', next to a Rust test in crates/crew-core that a Wait schedule three days overdue starts exactly one job."
  },
  {
   "title": "Meeting actions that name somebody else land in my own tasks",
   "verdict": "real",
   "severity": "wrong",
   "seen": "Meeting with attendees Jonas and Élodie: 'Action: Jonas to update the staffing plan' and 'Action : Élodie réserve la salle avant vendredi' both under my Tasks with Mark done and no owner.",
   "cause": "crates/workspace-core/src/meetings/rules.rs:136-147 owner() finds a name only before 'will', 'va', 'doit' and a few French futures; meetings.rs:440-454 extract_owner has nothing else.",
   "repair": "In parse_meeting (meetings.rs, next to `dated(&mut action_items, &date)`), and in the transcript path, give an ownerless action the attendee whose full or first name starts it. Matching attendees only avoids reading 'Email to the client' as a person called Email. With no attendee list it stays unowned.",
   "test": "workspace-core meetings test: with attendee Jonas, 'Jonas to update the plan' has owner Jonas, the French line has Élodie, 'Email to the client' has none."
  },
  {
   "title": "A promise made to me can never be marked as received",
   "verdict": "real",
   "severity": "wrong",
   "seen": "Sofia's line offers only 'Ask again' date and 'Write to them' on Today; Week and Records offer only the source. My own plain 'I will …' lines have no done button either. Ticking works only if the line in the note is a checkbox.",
   "cause": "apps/desktop/src/shell/today.js:59-61 (theirs) has no such action; crates/crew-core/src/recap.rs:130-175 promises() drops a claim line only for a ticked box, a tracked to-do or value 'done', and no action sets any of them.",
   "repair": "Add action today.received {key, received} that keeps the closed key per person (a small table beside today_asks), skipped by promises(); a 'Received' button (and 'Done' for my own) with Undo. To-do promises keep using todo.decide. tasks.rs says a promise to you 'ends with a follow up, not with a tick': confirm with the owner that an explicit Received is wanted.",
   "test": "crates/crew-core/tests/today.rs: after today.received the line is gone from today.read and today.week (including late); restoring brings it back."
  },
  {
   "title": "The week page dates things in the year 2001",
   "verdict": "real",
   "severity": "wrong",
   "seen": "'January 11' and '1 February' show as 'Thu, Jan 11, 2001' and 'Thu, Feb 1, 2001'; Records prints 'Date · --01-11'. Worse than reported: a note 'I will send the budget by January 11.' is listed under Late.",
   "cause": "crates/crew-core/src/extract_claims.rs:196-200 stores --MM-DD. recap.rs passes it on; its overdue test is a string compare, so '--01-11' < '2026-12-24' is true; unattended() cannot parse it; apps/desktop/src/shell/time.js Date.parse reads it as 2001.",
   "repair": "Where claims are read (crates/crew-core/src/records.rs, the loop that builds Claim, about lines 730-755), turn a `--MM-DD` in both value and date into the first such day on or after the day of stated_on (skip years without 29 February). Today, Week, Records and unattended then agree.",
   "test": "crates/crew-core/tests/today.rs: 'by January 11' said on 2026-12-24 reads 2027-01-11 in week, is not in `late`; a yearless date within 14 days appears in `unattended`."
  },
  {
   "title": "Every new note adds a task called 'First checklist item'",
   "verdict": "real",
   "severity": "wrong",
   "seen": "New note, title, typed after the prefilled line, Save: the file holds '- [ ] First checklist item' above my text, and Today's Tasks then lists it once.",
   "cause": "apps/desktop/src/mercury/views/NotesStudio.tsx:434: `body: from ?? \"- [ ] First checklist item\\n\"`. The field's placeholder already explains checklists.",
   "repair": "`body: from ?? \"\"`.",
   "test": "apps/desktop/src/test/mercury.test.tsx: New, type title and text, Save; the body sent holds no '- [ ]'."
  },
  {
   "title": "Alerts say my notes disagree when nothing does",
   "verdict": "real",
   "severity": "wrong",
   "seen": "One meeting risk gave 'Your notes disagree about Jonas' with 'Open risk: two consultants are not available in January.' beside the meeting's own risk alert. Nothing disagrees. One card per top name that shares the meeting, so several as the tester saw.",
   "cause": "crates/workspace-core/src/alerts.rs:423-431 titles every model with a non-empty `contradictions` as disagreement, but hindsight.rs:836-858 fills that field with open meeting risks (documented at :111).",
   "repair": "alerts.rs: title 'Open risk that names <name>' and raise each distinct risk once (skip a model whose first risk was already used). Renaming the field to `risks` is tidy but not needed.",
   "test": "alerts.rs test: one risk naming three people gives one ontology alert and no title contains 'disagree'."
  },
  {
   "title": "'Remind me on Friday to ...' keeps the day words in the task title and loses the time",
   "verdict": "partly",
   "severity": "annoying",
   "seen": "Drafts 'tomorrow to call Maria at 3' and 'on Friday to send the Orion NDA', dates right. The title part is real. The time is not lost: a task holds only a day by design, and 'at 3' stays in the title.",
   "cause": "crates/local-brain-server/src/agent.rs:475-477 only strips a leading 'to '.",
   "repair": "If the words before the first ' to ' are all day or time words (today, tomorrow, tonight, on, by, at, next, week, weekday names, numbers), cut them from the title; if the hour was among them, append it ('Call Maria at 3'). Leave trailing words as they are.",
   "test": "agent.rs tests: both sentences give 'call Maria at 3' and 'send the Orion NDA'."
  },
  {
   "title": "A waiting approval or question is shown twice on Today and breaks the First block",
   "verdict": "partly",
   "severity": "annoying",
   "seen": "A question from the agent: under First the label 'Question · Mercury' sits alone left, the card is squeezed right with 'Not today' below, and the same card repeats under Needs you. The layout fault is real. The repeat follows the page's pattern (tasks also appear in First and in Tasks).",
   "cause": "apps/desktop/src/shell/today.js:55 puts the whole ticket() into the row's button column (step(), :44-47); :65 lists all waiting items again.",
   "repair": "In first(), for step 'decide' render `<li>` + ticket(item) + the 'Not today' button, without the label row. Leave out of Needs you what First shows, and hide that section (not 'Nothing waits') when nothing is left.",
   "test": "apps/desktop/src/test/today.test.ts: one waiting job renders one ticket, inside First, outside the button column."
  },
  {
   "title": "The schedule proposal runs its words together",
   "verdict": "real",
   "severity": "cosmetic",
   "seen": "'Paris time review the sales pipelineThe first words of the task.', 'OffEvery time runs.'; the schedule detail shows Owner 'local@example.invalid'.",
   "cause": "apps/desktop/src/shell/schedules.js:99-101 emits two inline <small> and no rule for .schedule-why exists in any stylesheet; schedule-details.js:92 prints item.owner raw.",
   "repair": "Add `.schedule-why small{display:block}` to shell/schedules.css (imported by components.css) and use who(item.owner) in schedule-details.js:92.",
   "test": "A vitest that the detail shows the member's name and no '@example.invalid'; a screenshot for the two lines."
  }
 ],
 "alsoSeen": [
  {
   "title": "A meeting from my calendar file today is not under 'Meetings today'",
   "severity": "wrong",
   "steps": "Add an .ics with an event today (capture), then open Today.",
   "expected": "The 5 pm event is listed with today's meetings.",
   "seen": "/api/meetings/upcoming returns 'Northwind quarterly review', but 'Meetings today' lists only the meeting notes dated today.",
   "where": "crates/crew-core/src/recap.rs:314 reads vault.load_meetings() only; workspace-core/src/brief.rs upcoming() is not used.",
   "repair": "Merge today's events from brief::upcoming (by the person's zone) into `meetings`, leaving out ones that already have a meeting note. Test in today.rs with a calendar_file event dated today."
  },
  {
   "title": "My own overdue promise is nowhere on Today",
   "severity": "wrong",
   "steps": "Note 'I will send the revised price by 2026-12-22.' Open Today on 12-24, then Week.",
   "expected": "Today shows what I promised and is late.",
   "seen": "Not in First, Tasks or any section of Today; only under Week > Promised by you and Late.",
   "where": "crates/crew-core/src/recap.rs:273-296: First takes waiting items, own tasks, `theirs` and dates; promises with by_me are dropped.",
   "repair": "Add due or late by_me promises to First (same rank as late tasks), skipping ones already filed as tasks or to-dos. Test in today.rs."
  },
  {
   "title": "A meeting or note dated today reads as yesterday in Brain > Records",
   "severity": "wrong",
   "steps": "In a zone west of UTC (America/Bahia here), save a meeting dated 2026-12-24 with a decision; open Brain > Records.",
   "expected": "December 24.",
   "seen": "'Decision · December 23' for two meetings dated 12-24; a note made today reads December 24.",
   "where": "crates/crew-core/src/retrieval.rs:409-416 millis() makes a meeting's day midnight UTC (records.rs:161); known-records.js formats it in the local zone.",
   "repair": "Store a bare day as noon UTC in millis() (holds for zones within 12 hours), or send the day string and format it as a day. Test: a meeting dated D shows D in America/Bahia."
  },
  {
   "title": "'Every Monday' is proposed as 'Weekdays at 09:00'",
   "severity": "wrong",
   "steps": "New schedule: 'every Monday at 9 …' and read the Time line of the proposal.",
   "expected": "'Mondays at 09:00' or 'Mon · 09:00'.",
   "seen": "'Time · Weekdays at 09:00' for Monday only, and the same for Friday only. The checkboxes below are right.",
   "picture": "$SCRATCH/use/today-d/shots/05-fill.png",
   "where": "apps/desktop/src/shell/schedule-language.js:95 prints timing.frequency and ignores timing.days.",
   "repair": "When frequency is Weekdays, print the day names, as cadence() in schedule-details.js:40-47 already does. Test: propose('every Monday at 9 x') Time holds 'Mon' and not 'Weekdays'."
  },
  {
   "title": "The week's Late list does not say whose task is late",
   "severity": "annoying",
   "steps": "Give Priya and Marc overdue tasks; open Today > Week.",
   "expected": "Their names beside those lines.",
   "seen": "'Collect references · Tasks' and 'Check travel budget · Tasks' look like my own.",
   "picture": "$SCRATCH/use/today-d/shots/09-week.png",
   "where": "crates/crew-core/src/recap.rs:71-73 of_task() drops task.owner.",
   "repair": "Prefix source_title with the owner ('Priya · Tasks') when it is not empty. Test in today.rs."
  }
 ]
}
```
