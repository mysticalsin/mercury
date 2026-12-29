# Lane lead

Branch `tony/x-lead`, worktree `target/swarm/tools`.

LANE: asking the lead agent for changes. Goal: what the person can do by hand can also be asked for in a private chat with Mercury, in plain words, and every change is one card with before and after that needs a yes.
Files: a new module crates/crew-core/src/lead.rs (tools offered only to the lead agent in the person's own private chat), the modules it calls (agents, rooms, schedules, brain, workflows), a new apps/desktop/src/shell/change-card.js with the few lines that connect it in decisions.js.
DECISIONS
- At most nine tools with short schemas, because local models get lost in long lists: propose an agent, propose a room with its team, change an agent (name, job, rules, model, permission, tools, apps), archive or restore an agent, change a room (name, lead, members, goal, rules, sharing), create or change or run a schedule, correct or forget a memory, and look at the state (what needs the person, what agents are doing, which models work).
- Each tool goes through the same functions and permission checks as the screens and never does more than the person themselves may do. The card pins the versions it was made from; if something changed since, it says so and changes nothing.
- One card per request, also when it changes several things; all apply together or none. The card shows label, before and after per line, has a button named for the action ("Hire Nora", "Pause schedule"), Change something, and No. An unanswered proposal closes after 30 days.
- Running a schedule now needs no card when the person asked for it in that message; it says when one is already running. Deleting for good is not offered to the agent.
- A schedule card says when it runs in the person's time zone, with which agent and model, whether it asks first, and its daily limit.
- When the person asks for an app Mercury does not have, the lead says how to add an own server under Connections.
- Sharing something others can see says so on the card.
- The existing commands and fixed sentences keep working. A model that cannot use tools still gets them.

## Behaviours

### work-57 (partly, size M)
Behaviour: Saying what and when in ordinary language makes the agent create the schedule and report back what it set.
Mercury today: Recognised phrases open a prefilled form for the person to save; the agent does not set it up.

### work-62 (partly, size M)
Behaviour: Before creating, the app proposes schedule, model, check-first setting, approval and daily limit with cost.
Mercury today: Form offers timing and approval defaults only; no model or check-first recommendation.

### work-78 (missing, size S)
Behaviour: Asking an agent in chat to run a schedule now starts it without a card.
Mercury today: Only the Run now button; no chat request.

### work-79 (partly, size M)
Behaviour: Change requests in chat show before and after and save only on confirmation.
Mercury today: Needs the fixed wording and covers timing, pause and resume; time zone, limit or approval changes need the form.

### work-84 (partly, size M)
Behaviour: Asking the lead agent in chat for a room schedule shows a card, with share and create if others are there.
Mercury today: Done through the schedule form with a room picker, not by asking.

### work-161 (partly, size M)
Behaviour: The lead agent proposes a room from a plain request; the card lists agents, lead and brief, and posts it on approval.
Mercury today: Only fixed sentences (on the built-in local model) or /room syntax propose a room; free wording with a connected model does not.

### work-166 (partly, size M)
Behaviour: One request drafts new agents plus their room on one card, hiring all at once.
Mercury today: A form builds a custom team from typed roles with a room; the lead does not draft new agents and the room from a plain request.

### work-167 (missing, size M)
Behaviour: The lead agent can hire new agents into an existing room on one card, each introducing itself.
Mercury today: Changes add only existing agents.

### work-175 (partly, size L)
Behaviour: Asked in chat, the lead agent proposes changes to steps, roles, checks, schedules, limits or results, listing every difference.
Mercury today: Form edits only name, task, workers, reviewer, parallel and delivery; no chat proposals.

### work-x2 (missing, size M)
Behaviour: Asking the lead to rename, re-rule, re-equip or archive an agent produces a before-and-after card that needs a yes.
Mercury today: No chat command or agent tool changes an agent; only rooms can be changed this way. Editing happens in agent settings.

### agents-6 (missing, size L)
Behaviour: Ask the lead agent in chat for an agent; it answers with a proposal card and only the person's press hires.
Mercury today: Chat only proposes listed ready-made teams via a slash command; no single-agent proposal from plain words.

### agents-7 (missing, size L)
Behaviour: For work no listed team covers, the lead writes a new set of agents with room, leader and timed jobs, approved in a single card.
Mercury today: Custom teams are typed by hand as role lines; the lead drafts nothing, and custom teams get no apps or schedules.

### agents-8 (partly, size M)
Behaviour: A lead proposal can be adjusted through a Change something button and stays open 30 days.
Mercury today: An unhired proposal stays usable and the hire sheet lets roles and names be changed; there is no change-request button on the card and no expiry.

### agents-37 (partly, size M)
Behaviour: Ask the lead in chat to use a specialist by name, or message it directly.
Mercury today: @Name or the Delegate choice works; a plain-language request to use an agent is not routed.

### agents-38 (missing, size M)
Behaviour: Per agent switch that lets the lead bring it in on its own whenever the work fits.
Mercury today: No such setting.

### agents-97 (missing, size L)
Behaviour: Ask the lead to rename or change rules, apps, place, permission or model; a before/after card waits for approval, refused if stale.
Mercury today: No chat tool edits agents.

### agents-98 (missing, size M)
Behaviour: Retiring or reviving an agent can be requested in chat and takes effect only after a card is accepted.
Mercury today: No chat tool for archive or restore.

### brain-45 (partly, size M)
Behaviour: Telling the lead agent something is wrong or to forget it corrects or removes the memory, asking first when needed.
Mercury today: The lead agent handles "forget <title>" and "that's wrong, it's ..." with approval, only for a personal written memory matched by exact title or cited in its last reply; shared, uploaded and contact entries must be changed in the Brain.

### models-68 (missing, size M)
Behaviour: Ask the lead agent about plan status and usage, and have it recheck or open a sign-in for you with approval.
Mercury today: No tool reports or checks model or plan status.

### changelog-61 (missing, size S)
Behaviour: If the wanted service is not supported, the lead agent proposes hooking it up through a user-supplied connector.
Mercury today: The connect screen suggests an own server, but the lead agent has no such knowledge.

### changelog-90 (partly, size M)
Behaviour: Asking in chat to change a room's lead, place, members, access and goal yields one card listing all changes, applied together on approval.
Mercury today: Only the lead agent's command form and a few fixed sentences are understood.

### changelog-92 (partly, size M)
Behaviour: A schedule for a room can be asked for in conversation with the lead or a participant; the confirmation shows which room and has a button to share and create it.
Mercury today: Schedule form exists with that button; asking for a named room from a private chat was not found.

### changelog-93 (missing, size S)
Behaviour: Asking an agent to run a schedule now starts it without a card, or says a run is already under way.
Mercury today: Run now is a button only.

### mac-44 (partly, size S)
Behaviour: A "what they call you" name, defaulting to first name, is how the lead and all agents address the person.
Mercury today: The nickname is saved and used in the Canvas greeting, but agents are never told it.

### mac-45 (partly, size S)
Behaviour: The person's role tells agents what needs them and what can wait.
Mercury today: Role is saved in the profile but not given to agents.
