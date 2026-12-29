# Lane rooms

Not started when this was written. Base it on the newest `tony/integration`.

LANE: rooms where several agents and people work. Goal: the lead really leads: it passes work to the right member, keeps a plan, and reports what came out.
Files: crates/crew-core/src/{rooms.rs,room_requests.rs,room_tasks.rs,room_changes.rs,workflows.rs} and a new module delegation.rs, few lines in jobs.rs, apps/desktop/src/shell/{rooms,room-editor,room-tasks,workflows,rail}.js, docs/{user,security}.md.
DECISIONS
- A message that names nobody goes to the lead, which answers or hands it to the member who fits best (a tool that lists members with job and abilities). The room shows it in one line ("Mercury asked Nora"). A name written by a person always wins. At most three hand-overs deep, six for one request, never back to someone who had it. With a model that cannot use tools the lead answers itself, as today.
- Handing over never widens anything: each agent acts with its own permission and never beyond what the person asking may do; "always allow" does not cover handed-over work.
- Larger jobs: the lead proposes a plan on a card: tasks, who does each (agents or people), order, and how one can tell it is done. The person edits and starts it. Tasks run in parallel up to the room's limit, late ones are mentioned once in the room, each result is checked against its own line, and the lead ends with one report: what is done, what is missing, what failed. It survives a restart, and Stop ends all of it. The same plan card is available in a private chat ("Plan first").
- Helpers: during its work an agent can start up to four temporary helpers for parts that stand alone, each with its own context, the same or less permission, at most 20 steps and 10 minutes. They are not in the list of agents, their steps are visible under the reply, and they cannot start helpers.
- "From now on ..." said in a room offers "Make this a rule of the room?" to those who may edit rules; others can propose it. Rules keep their history with who and when, and can be restored.
- In a room an agent can be set to a narrower permission than its own, never a wider one.
- The room's line in the list says which agent does what.
- Three more ways of working beside Department, written by you: content from idea to approval, a client project, a weekly money check. Each has steps, roles, what starts it and where a person must say yes. The page of standing work sorts them by what starts them.
- Weekly review: a schedule, off until switched on, in which the lead reads the week's refusals and feedback and proposes rules on one card; without any, nothing happens.
- A newer version of a hired ready-made team is offered with what is new; its extra schedules arrive paused.
- An outside agent the person has connected can be invited to a room by its owner. It sees only messages that mention it and come after it joined. Each message to it leaves the Mac: it goes through guard, the record and On-device only, and the room shows that it is there.

## Behaviours

### work-140 (partly, size L)
Behaviour: A message naming nobody is taken by the lead, who decides who should answer and delegates.
Mercury today: Unaddressed messages do go to the lead, but it answers itself; it cannot pick another member or hand work over outside the /work workflow.

### work-142 (partly, size L)
Behaviour: For a larger job the lead makes a task list across agents and people, chases it and reports the outcome.
Mercury today: People assign tasks to people; agent cards only via /work lines. No lead-made plan or write-up.

### work-147 (partly, size S)
Behaviour: In the sidebar, a room's entry describes the current activity and which agent is on it.
Mercury today: Shows Replying, Needs you or open count, not which agent is doing what.

### work-156 (partly, size M)
Behaviour: A rule told to agents in the room is kept in room memory and followed every turn.
Mercury today: Rules are typed in room settings; saying a rule in chat does not add it.

### work-165 (missing, size L)
Behaviour: Outside agents and AI apps can be invited to a room and see only what follows.
Mercury today: The member picker lists only workspace agents and people.

### work-170 (partly, size L)
Behaviour: The owner gives a room a set way to take in, do and check work, from templates, by asking.
Mercury today: One Department template set up by form; no asking, other templates or several workflows.

### work-171 (partly, size M)
Behaviour: A standing-work view sorts procedures by what starts them and lays out each step, its agent and the human checkpoints.
Mercury today: One fixed four-step outline; no trigger groups.

### work-176 (missing, size M)
Behaviour: A scheduled weekly review has the lead read lessons and propose room rules on one card.
Mercury today: No lesson review schedule or rule proposals.

### agents-34 (partly, size L)
Behaviour: Untagged messages in a room go to the leader, who picks a member and passes the task along.
Mercury today: Without @ or a chosen delegate the lead answers itself; it cannot hand off on its own.

### agents-36 (partly, size L)
Behaviour: The lead splits big self-contained chunks to fresh helper workers with their own context and step, time and cost limits.
Mercury today: In a room with a saved workflow, /work turns lines the person typed into cards for fixed roles. The model cannot split work itself or start temporary helpers with their own step, time and cost limits.

### changelog-70 (missing, size M)
Behaviour: The support team ships a weekly room review where its lead proposes rules from lessons on one card each Monday.
Mercury today: No team schedule that reviews lessons.

### changelog-71 (missing, size M)
Behaviour: A hired team's newer release can bring extra schedules, listed in the update and set up when it is accepted.
Mercury today: No versioning or update of hired teams.

### changelog-121 (partly, size M, needs owner decision)
Behaviour: Everyone in the room can edit its rules, with a version history.
Mercury today: Only the owner edits; no rules version history.

### changelog-168 (missing, size M)
Behaviour: Under members, one agent can be given its own access level for that room.
Mercury today: No per-agent override.

### changelog-261 (partly, size M)
Behaviour: Big requests start with an editable plan that the result is verified against before completion is claimed.
Mercury today: Workflow plans and file plans exist; no general editable plan with self-check for a single agent.
