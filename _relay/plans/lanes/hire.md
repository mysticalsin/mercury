# Lane hire

Branch `tony/x-hire`, worktree `target/swarm/gaps`.

LANE: hiring agents. Goal: hiring feels like briefing a capable person, and a new agent is useful in its first hour.
Files: apps/desktop/src/shell/{agents,editor,marketplace,teams,first-job,room-editor}.js, crates/crew-core/src/{agents.rs,catalog.rs,first_run.rs} and a new module crates/crew-core/src/drafting.rs.
DECISIONS
- From one sentence the chosen model drafts name, title, purpose, working rules, up to five apps with the least access each needs, up to three schedules, and the moments where the agent must stop for a yes. The draft is shown for editing; nothing is hired without a press. Without a model, today's simple draft stays and the screen says it was made without one. The draft is validated in Rust; unknown apps or tools are dropped and named.
- The ready-made agents and team roles already in the catalogue each get three to six working rules, their own job text, the moments they stop for a yes, and a suggested working time where it makes sense (added paused, started only by a yes). Write all of it yourself in plain words that fit Mercury; do not add agents only to have more.
- After hiring, the new agent's chat shows: the apps its job needs with Connect beside each one, a suggested time with "Set it" and "Not now", and its "stop and ask me" moments as switches. A team's lead introduces itself in the new room with what each member does, as text written by the app and marked so.
- The hire sheet sets what the agent may do per app before hiring; paying and deleting always ask.
- Team agents are listed under their team, not among the personal agents, until the person writes to one directly. A Show menu groups agents by team or kind of work. Each list line says what the agent is doing now; whoever waits for the person comes first, with the question and since when.
- An agent can have up to twenty reference pages it reads before it works; a page that was removed or became private is reported and skipped.
- The Marketplace shows one suggestion that fits the company and apps, with its reason, and can be put away.
- The agent panel says what it is doing right now and who made it.

## Behaviours

### agents-2 (partly, size M)
Behaviour: The lead agent drafts name, look and one-line purpose from the job sentence, as the person types or submits.
Mercury today: Name is the first four words and title is a fixed default; no model drafts name, look or job except for six preset examples.

### agents-3 (partly, size M)
Behaviour: Drafting an agent also proposes up to five needed apps and three routines, each app limited to what the work requires.
Mercury today: Only one schedule is read from the sentence; no app suggestions or per-app access are drafted.

### agents-9 (partly, size M)
Behaviour: Right after a hire, the chat offers a Connect control for every app that agent relies on, which can be postponed.
Mercury today: The card links to app details and points to Settings for connecting; no inline connect or connected state. These setup cards appear only for a single agent added from the Marketplace; agents hired from a typed job or in a team get none.

### agents-10 (partly, size S)
Behaviour: Second card suggests a specific working time for this job, with Set it or Not now.
Mercury today: No proposed time for the job; the card opens a schedule editor or is skipped. These setup cards appear only for a single agent added from the Marketplace; agents hired from a typed job or in a team get none.

### agents-11 (partly, size M)
Behaviour: Third card lists the moments the agent stops for a yes, specific to its job, each switchable.
Mercury today: The card only ticks local tools under one permission level; no job-specific checkpoints. These setup cards appear only for a single agent added from the Marketplace; agents hired from a typed job or in a team get none.

### agents-17 (partly, size M)
Behaviour: Each ready-made agent carries working rules that do the job: e.g. reminders escalate with age, stop on disputes, never discount.
Mercury today: Catalog entries hold a purpose line and task type, no written instructions. Only the overdue-invoice command has rules (tone by age, disputed invoices held); no rules for the other jobs.

### agents-18 (partly, size M)
Behaviour: Ready-made agents bring their own schedules (weekly collections, Monday numbers, weekday bug sweep, Friday slip report, monthly close).
Mercury today: Only the Finance team has two (Monday numbers, weekday overdue search), saved paused. Single ready-made agents and other teams have none.

### agents-21 (partly, size M)
Behaviour: A lead suggestion card atop the Marketplace names an agent or team fitting company and apps, says why, one press adds.
Mercury today: Setup suggests agents from declared apps and kinds of work with a short reason, and history matches are suggested in the sidebar; nothing sits atop the Marketplace or uses the company profile or live connections.

### agents-24 (partly, size S)
Behaviour: Each team role has its own distinct job description and apps (e.g. prospector, deal desk, screener).
Mercury today: Roles without a catalog agent get a generic placeholder purpose and all team apps.

### agents-27 (partly, size M)
Behaviour: Before a team is hired, per-app permissions are set for each new member; destructive or paying actions keep prompting.
Mercury today: The step chooses local tools only; app access must be granted later.

### agents-28 (missing, size S)
Behaviour: Apps not yet connected can be connected from inside the hire sheet.
Mercury today: No connect action in the sheet.

### agents-33 (missing, size S)
Behaviour: After a team hire, its leader posts an opening message in the fresh room.
Mercury today: The room shows only an automatic line listing its members; no message from the leader.

### agents-35 (missing, size S)
Behaviour: Team agents stay out of the personal agents list until the person works with one directly.
Mercury today: Every hired agent appears in the list at once.

### agents-39 (missing, size M)
Behaviour: Give an agent up to 20 reference pages it reads before working; a removed or private page is reported.
Mercury today: No list of reference pages on an agent; knowledge or pages tied to one agent can only be searched or read on demand.

### agents-41 (missing, size L)
Behaviour: Build or refine the agent together with the lead in a panel beside the editor, including Ask to change it.
Mercury today: The editor has no assistant.

### agents-93 (partly, size S)
Behaviour: The agent's side panel reports current activity and its creator.
Mercury today: No right-now section.

### agents-102 (partly, size S)
Behaviour: The agent list shows current activity per entry and floats entries needing a decision upward.
Mercury today: Rows show a status word or title, not the current activity; a separate Needs you entry sits above the list, but waiting agents are not moved up.

### agents-x6 (partly, size M)
Behaviour: A new conversation can be opened from the sidebar or by keyboard, with starting ideas that fit the workspace and hour.
Mercury today: Each agent has one main chat plus side chats started from a menu; the Command-N key hires instead, and no time-aware starting ideas are offered.

### models-80 (partly, size M)
Behaviour: Command-N opens a To field that searches your agents, reopens hidden ones, or hires one with the typed name.
Mercury today: Command-N opens the hire form only; finding an agent is done in Command-K.

### models-81 (partly, size M)
Behaviour: Describe a job or pick an example and the lead agent drafts the new agent.
Mercury today: Draft is filled from presets and the typed text, not written by the lead agent.

### models-82 (partly, size S)
Behaviour: Command-K, type, Return: the first row asks the lead agent, sends it and opens the chat.
Mercury today: Return opens the first match; asking is the last row and needs Command-Return when anything matches.

### models-85 (partly, size S)
Behaviour: The agent list shows each agent's current activity, and the open chat reveals progress step by step.
Mercury today: The list line shows only a status such as Replying, Queued or Done, not what the agent is doing. Steps do appear in the chat.

### changelog-32 (partly, size S)
Behaviour: A blocked agent remains in the list, stating the request and its age, and a click goes to the chat with the question.
Mercury today: The agent list row shows only a Needs you caption and a relative time, not what is being asked.

### changelog-34 (missing, size S)
Behaviour: A Show menu groups agents into teams by kind of work.
Mercury today: Filter offers All, Mine, Workspace and A-Z only.

### work-117 (partly, size S, needs owner decision)
Behaviour: Command N starts a new conversation with the lead agent.
Mercury today: Command N opens hiring an agent instead.
