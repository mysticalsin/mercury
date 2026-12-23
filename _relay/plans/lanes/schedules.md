# Lane schedules

Not started when this was written. Base it on the newest `tony/integration`.

LANE: schedules and what needs the person. Goal: work that repeats is set up in one sentence, does nothing when nothing is new, and the list of open things is short and useful.
Files: crates/crew-core/src/{schedules.rs,schedule_review.rs,schedule_log.rs,attention.rs,todos.rs,headlines.rs} and new modules, apps/desktop/src/shell/{schedules,schedule-details,schedule-language,attention,canvas,todos,notch}.js, docs/user.md.
DECISIONS
- From one sentence Mercury proposes name, instructions, time in the person's time zone, agent, model (the agent's own, unless the person says otherwise), "look first", ask first or on its own (never looser than the agent), and runs per day, each with a short reason. Cost is shown only when prices are known; otherwise "cost not known". Everything can be changed before Save.
- Look first: before a run, a cheap look compares the sources the schedule names (a page on an allowed site, a connected folder, saved knowledge, notes) with the last run. If nothing is new, the run is skipped and the log says "Nothing new since ...". The person can ask for at least one full run a day. The look never asks a model and never changes anything.
- A task can sleep until a date, a reply in its chat, or a change in a page, folder or file, for at most 31 days, and then goes on with what it knew. It shows "Sleeps until ..." with Wake now and Stop, survives a restart, holds no place in the queue and does not keep the Mac awake.
- Calendar link: a read-only address on this Mac with a secret part gives names and times of the next 60 days; it can be reset, and the text says that only calendar apps on this Mac can read it.
- Needs you: the first entry stands out and says what to do; less urgent ones are folded under Later. It also lists runs that failed in the last three days, schedules that stopped themselves, and work that is stuck. Every kind of entry has Done, Tomorrow, Next week, Dismiss and Hand to an agent with a note where they make sense, plus pin and open where it came from, all with Undo.
- At most three check questions about knowledge a day, at least two hours apart.
- One vocabulary for the state of a schedule everywhere: Working, Waiting for you, Waiting for this Mac, Stuck (Retry), Missed while the Mac was off (Run now), Paused, Next run at. The notch uses it too.
- Canvas: a field that asks Mercury and shows the answer in place, through the normal chat, with Open chat.
- A message about a plan's limit belongs to the lane "plans": leave work-90 and changelog-58 to it.

## Behaviours

### work-62 (partly, size M)
Behaviour: Before creating, the app proposes schedule, model, check-first setting, approval and daily limit with cost.
Mercury today: Form offers timing and approval defaults only; no model or check-first recommendation.

### work-64 (missing, size L)
Behaviour: Optionally a run first looks for news and is skipped when there is none, with at least one full run daily.
Mercury today: Every due time runs; no new-activity check.

### work-86 (missing, size L)
Behaviour: A running task can sleep until a set day, an outside change or a reply, for as long as a month, then resume.
Mercury today: Jobs wait only for answers or approvals; no date or event wake-up.

### work-87 (partly, size M)
Behaviour: A subscribable calendar link shows 60 days of run names, refreshes itself and can be reset.
Mercury today: One-off .ics download only; no subscription link or reset.

### work-90 (missing, size M)
Behaviour: A run that a model plan limit stops is reported once in Needs you with the reset time.
Mercury today: No grouped Needs you item for schedules blocked by a model usage limit.

### work-92 (missing, size S)
Behaviour: Failed scheduled runs from the last three days appear in the list.
Mercury today: Only waiting items count; failed runs show in notifications and schedule rows.

### work-102 (missing, size S)
Behaviour: The top entry is emphasised with what to do first, and less urgent ones are tucked into a separate group.
Mercury today: No lead row treatment or Later group.

### work-104 (partly, size S)
Behaviour: Items can be marked done, put off to tomorrow or next week, dismissed or delegated with instructions.
Mercury today: To-dos have the full menu and drafts have Not now; room tasks and note checks have no put-off, dismiss or delegate.

### work-105 (missing, size S)
Behaviour: An entry's menu can also refuse it, keep it pinned, or jump to the app it came from.
Mercury today: No decline, pin or open-in-source choices.

### work-114 (missing, size M)
Behaviour: An ask-anything widget answers in place on the canvas.
Mercury today: No ask widget.

### work-x4 (partly, size S)
Behaviour: Work that has gone stuck is listed as waiting on the person, besides overdue and soon-due work.
Mercury today: Blocked room tasks return to their author; personal to-dos and promises have no stalled state.

### changelog-58 (missing, size S)
Behaviour: Several runs of one schedule stopping on the same plan limit produce one message, not one per run.
Mercury today: No grouping of identical limit failures.

### changelog-95 (missing, size S)
Behaviour: Memory limits itself to three questions daily and spaces them out rather than asking back to back.
Mercury today: No memory question queue or daily cap.

### changelog-128 (partly, size S)
Behaviour: The notch says work is waiting for the Mac to pick it up rather than thinking.
Mercury today: Chat shows queue reasons; the notch shows the raw status.

### changelog-157 (partly, size S)
Behaviour: A working agent's status says what it is really doing, not starting for long while a sign-in renews.
Mercury today: Status shows queued or thinking only; sign-in renewal is not distinguished.

### changelog-160 (partly, size S)
Behaviour: A schedule's status uses the agent vocabulary, covering busy, awaiting the computer, stalled (retry offered) and missed while the Mac was off.
Mercury today: Rows show Scheduled, Stuck or Waiting; working and skipped wording is narrower.

### changelog-337 (missing, size M)
Behaviour: From a description, the app recommends schedule, model, approvals and daily limit, each with reason and cost.
Mercury today: Only frequency and time are read from the sentence.

### changelog-338 (missing, size M)
Behaviour: A repeating job looks for fresh material and does nothing if there is none.
Mercury today: No source check before running.

### agents-10 (partly, size S)
Behaviour: Second card suggests a specific working time for this job, with Set it or Not now.
Mercury today: No proposed time for the job; the card opens a schedule editor or is skipped. These setup cards appear only for a single agent added from the Marketplace; agents hired from a typed job or in a team get none.
