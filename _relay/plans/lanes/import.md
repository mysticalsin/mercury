# Lane import

Branch `tony/x-import`, worktree `target/swarm/money`.

LANE: bringing agents, skills and habits along. Goal: a person who already works with other assistants is at home in ten minutes, and sees exactly what came along and what did not.
Files: crates/crew-core/src/{agent_imports.rs,discovery.rs,imports.rs,skills.rs} and the file that holds the built-in skills, a new module crates/local-brain-server/src/crew/coding_chats.rs, apps/desktop/src/shell/{import-agent,import-reader,discovery,discovery-view,skills,history-worker}.js, docs/{user,security}.md.
DECISIONS
- Chats of coding assistants on this Mac (Claude Code in ~/.claude/projects, Codex in ~/.codex/sessions): Mercury first only looks whether these folders exist and how many chats they hold, by names, sizes and dates, without opening a file. It then asks, naming the folders and the number. After a yes it reads only the person's own messages of the last 90 days, at most 400 chats and 200 MB, away from the interface, with named steps, a bar, the time left once it can be known, Stop and Resume. Code, paths, addresses and anything that looks like a secret are dropped before anything else happens. It looks for jobs that come back, on this Mac: grouped with the local model if there is one, otherwise by words. A cloud model is used only after a separate yes that says how much text goes to whom. The result is up to five agents with a reason each ("You asked for this 14 times since October"), two of them ticked, and only the job descriptions the person keeps are stored, never the chats. Offer it in the Marketplace beside the export file; expose one function that the setup screens can call later. Tests use made-up folders, never the real ones.
- Import preview: everything that comes along (instructions, tone, skills, files, apps it used, model it asked for) and everything that does not, each with the reason and what to do instead. The hire summary repeats what was left out. A text that is too long is split into numbered pages, and the first line of a shortened one says so.
- After an import the agent asks for each app it used, for reading and drafting only; in a team member by member. Nothing is granted without a yes. The agent's own instructions name the apps its job needs that are not connected, so that it says what is missing and does not guess.
- An agent folder or backup of a personal assistant (persona, instructions, memory and other files, zip or tar.gz as far as existing code can open it) becomes one agent with its files, not several.
- A shared copy of an agent holds its own skills, tools, app levels as wishes, schedules (paused on arrival) and who made it. Before sharing, a list shows what looks private and where: names of members, mail addresses, phone numbers, links, keys. A key blocks sharing until it is taken out.
- Skills get "when to use it" and the tools they need, shown on their page. From one sentence the chosen model drafts name, description, steps and tools for review; without a model the form stays. Several SKILL.md files or a folder can be brought in, each reviewed before it is added.
- An agent knows the names and "when to use it" of its own switched-on skills (a short list, cut to a fixed size) and may open a fitting one itself with one read-only tool; the reply shows "Used skill ...". A skill never widens what the agent may do.
- The fifteen built-in skills are single sentences today. Give each a "when to use it", real steps, what to check before answering, and what never to do, and add about ten for common office work (for example meeting preparation, decision record, weekly review, investor update, customer reply, social post, sales follow-up, hiring scorecard, project status, reading a contract for questions to a lawyer). Write every word yourself, short and concrete, tied to abilities Mercury has today.
- Leave agents-13 (first job in the message box) to the hiring lane.

## Behaviours

### agents-14 (partly, size S)
Behaviour: Without a needed app the agent says what is missing instead of guessing.
Mercury today: A fixed first-job card names unconnected apps; the agent's model is not told which apps are missing, so nothing makes it say so later.

### agents-13 (partly, size S)
Behaviour: After setup the first job is written into the message box; nothing runs until Send.
Mercury today: The text is placed automatically only for a Marketplace agent that lists no apps; others with apps get a Use prompt button, and typed or team hires get nothing. Nothing runs before Send.

### agents-53 (missing, size L)
Behaviour: With consent, the app reads the coding-assistant histories stored on the computer and reports how many it saw.
Mercury today: Only an uploaded export is read; local coding-tool chat folders are never read.

### agents-57 (partly, size S)
Behaviour: Progress shows named steps, a bar and time left; Stop is available.
Mercury today: Count and bar only; no step names or time estimate.

### agents-58 (partly, size M)
Behaviour: Run in background: keep working, see progress on the card and menu bar working list, get a ready notice.
Mercury today: Progress shows on the card, in the in-window working count and as a toast; no menu bar entry and no system notification.

### agents-68 (missing, size M)
Behaviour: At Mac setup, if coding chats exist, the lead asks before reading and offers up to five agents, two preticked.
Mercury today: Setup suggests catalog agents from declared apps and work kinds; it never offers to read chats.

### agents-71 (partly, size M)
Behaviour: An OpenClaw or Hermes agent folder or backup comes over as one agent with its files.
Mercury today: Each persona or instruction file is offered as its own agent, only a few knowledge and memory files can come along (and only when there is one agent), other files are dropped, and only zip backups open.

### agents-75 (partly, size S)
Behaviour: An import preview shows everything being carried (prompt, tone, skills, attachments, app use, requested model) and explains each thing dropped and the remedy.
Mercury today: Omissions are counted by reason only; used apps are not named and no remedy is given.

### agents-78 (partly, size S)
Behaviour: After import, the hire summary repeats what was omitted and offers opening the chat or room.
Mercury today: Summary lists what was made, not what was left out.

### agents-79 (missing, size M)
Behaviour: Once imported, the agent requests access to every app it relied on, limited to reading and drafting; teams are asked member by member.
Mercury today: Imports start with no tools or apps and nothing asks for the ones it used.

### agents-83 (partly, size M)
Behaviour: A shared duplicate also includes standard skills, tool choices, app permissions, timed jobs and who sent it.
Mercury today: Export holds name, face, title, job, instructions and rules only.

### agents-84 (partly, size S)
Behaviour: Before sharing, list what looks private (member names, emails, keys, links, phones) and where it appears.
Mercury today: One generic warning; no list, locations, link or phone detection.

### agents-104 (partly, size M)
Behaviour: Roughly 29 ready skills, among them backer updates, sales funnel, meeting preparation, decision records and social writing.
Mercury today: Fifteen built-ins, each a single sentence of instruction.

### agents-107 (missing, size M)
Behaviour: Describe a new skill and the lead drafts name, one-line description, steps and tools for review.
Mercury today: The form is filled entirely by hand.

### agents-108 (missing, size M)
Behaviour: Each skill has a when-to-use description and a list of the tools it uses, shown on its page.
Mercury today: Skills store only name and instructions.

### agents-110 (partly, size S)
Behaviour: Import SKILL.md files and check each before adding.
Mercury today: One file at a time, under 200 KB.

### agents-113 (missing, size M)
Behaviour: An agent uses a fitting switched-on skill by itself when a request matches it.
Mercury today: Only explicit choice or slash, apart from one revenue question pattern.

### agents-116 (partly, size S)
Behaviour: A copyable request for another assistant to report the facts it holds on the person, their job and ongoing work.
Mercury today: Prompt asks only for working preferences, not role, work or projects.

### company-175 (partly, size M)
Behaviour: If the person agrees, setup scans local coding-assistant history for up to five recurring tasks and proposes an agent for each.
Mercury today: Repeated jobs can be found from a ChatGPT or Claude export chosen in Marketplace, not from local coding-tool chats, and setup does not offer it.

### mac-112 (partly, size M, needs owner decision)
Behaviour: If coding tool chats exist on the Mac, the lead asks before reading them and suggests agents from recurring work, keeping only jobs.
Mercury today: Only reads an export the person picks; does not find local coding chats or offer this in setup.

### changelog-133 (partly, size M)
Behaviour: Oversized knowledge brought in with an agent is split into numbered pages, or the truncation is stated.
Mercury today: Fixed size limits reject or omit; no paging.

### changelog-134 (partly, size S)
Behaviour: Before opening a new hire, the sheet repeats which items failed to transfer.
Mercury today: Preview lists omissions; repeat at hire not confirmed.

### changelog-135 (missing, size S)
Behaviour: A too-long imported document says so at the top.
Mercury today: No truncated-import marker.

### changelog-179 (partly, size S)
Behaviour: The analysis screen lists its stages with progress and a time estimate, and pauses without a network.
Mercury today: Reading shows a progress bar and pauses when offline, but gives no estimate of time left; the pause is untested.

### changelog-180 (partly, size S)
Behaviour: Work pushed to the background appears with its progress among the running items in the menu bar.
Mercury today: Progress shows in the app, not in the menu bar list.

### changelog-226 (partly, size M)
Behaviour: After asking, the app digests recent local coding-assistant conversations and proposes as many as three starter agents.
Mercury today: Reads only an export file the person picks, not chats already on the Mac.
