# Lane plans

Branch `tony/x-plans`, worktree `target/swarm/models`.

LANE: plans and models. Goal: a person chooses what agents think with: a model on this Mac, their own key, or a plan they already pay for through its maker's own command-line program on this Mac.
Files: crates/agent-engine/src/{cli.rs,registry.rs,types.rs}, crates/crew-core/src/{model_status.rs,model_run.rs,settings.rs}, crates/local-brain-server/src/crew/{models.rs,launch.rs}, crates/local-brain-server/src/llm.rs, apps/desktop/src/shell/{model-picker,providers,composer-options,models,rail}.js, apps/desktop/src/mercury/views/ModelsView.tsx.
DECISIONS
- The engine can already run Claude Code, Codex, OpenCode and Gemini CLI, but no screen or route adds one. Add that: rows with the program's name, version, path and state (Ready, Signed out, Not installed, Needs an update, Off because of On-device only or the organisation), Check again, "Use in Mercury" and "Stop using" (which never signs anyone out).
- The makers' rules: Mercury never offers a sign-in for these plans, never reads, copies or stores their sign-in files or tokens, and starts only the person's own unchanged program. For a signed-out program show the exact command to type in Terminal, with Copy, and Check again. Say on the row that the program uses its own sign-in, which Mercury never sees, and that requests go to its maker.
- These programs send text off the Mac: with On-device only they cannot be used, and an organisation's allowed providers apply to them.
- Keys: one row each for Anthropic, OpenAI, OpenRouter, Google Gemini, DeepSeek, xAI, Mistral and Groq (only those the engine can really call at their own address), plus "Another server". On Save a key is checked with one request for the list of models at that provider's own address (through guard, so the on-device question appears); a key with another provider's known prefix is refused with a clear sentence; the row then shows Working and the last four characters, with Test, Replace and Remove. Offline: "Save without checking". A key that is refused later is marked on its row and reported once.
- OpenRouter lists only models that can use tools, has a filter, and none of its models is ever chosen by default.
- Model menu: grouped by where the model runs and who pays ("On this Mac", "Your key", "Your plan"), three per group and then Show all, one line per model with its description on hover, thinking depth under the chosen model for this chat when the model has it, and "Models and keys" always at the foot. The choice sticks to the chat; a new chat starts with the last model picked.
- Limits: use only what the programs themselves report while they run. Show the share left and the reset time only when known, with a ring on the model button; never a guess and never a zero for unknown. A used-up plan's models are greyed with the time they return.
- When the chosen model cannot run (limit, signed out, refused key), the chat stops with one card: what happened, when it is back if known, Try again and Choose another model. Mercury never moves to another model by itself. A schedule stopped by a limit says so once, not once per run.
- Also fix F23, F25, F26 and F27 from docs/rebuild/ontology/README.md: a cloud model is never called local, in the menu, in the record, in the usage list or in a probe.

## Behaviours

### models-4 (partly, size M)
Behaviour: Models are grouped by plan or provider, with the plan app's recommended model listed first and top three per plan before Show all.
Mercury today: One flat list, first three overall; no provider groups or recommended ordering.

### models-5 (partly, size S)
Behaviour: Every model says who pays for it: subscription, own key, or credits; the group heading shows where it runs.
Mercury today: Heading says On this computer even for cloud models with a key; no payer or cloud marking.

### models-6 (missing, size M)
Behaviour: A plan that is used up has its models greyed out until it resets, with the return time shown.
Mercury today: Exhausted models stay selectable and fail only when run.

### models-7 (partly, size S)
Behaviour: A link at the foot of the menu always opens the plans and keys settings.
Mercury today: Link appears only when one model is configured or the chosen one is gone.

### models-8 (partly, size M)
Behaviour: OpenRouter models appear once a key is saved, limited to ones that can use tools, with a filter, and never picked automatically.
Mercury today: An OpenRouter key works only through the generic OpenAI-style server form with a typed address. That route does not limit the list to tool-capable models and has no dedicated filter; the engine's OpenRouter kind is offered on no screen.

### models-9 (missing, size M)
Behaviour: A chat can have its own thinking-depth control, placed with the model choice.
Mercury today: Effort is set per agent or workspace, not per chat.

### models-12 (partly, size S)
Behaviour: Looking at who is in a room also tells you the model behind each agent.
Mercury today: The room member dialog lists names and marks the lead, with no model. A model shows only in the settings fold used when reviewing a private agent before sharing a room (room-editor.js:112).

### models-14 (partly, size M)
Behaviour: Left unset, new agents use the plan each member picked in setup, falling back to a built-in default by subscription tier; upgrades never move agents.
Mercury today: One workspace-wide default with a built-in fallback. There is no default taken from each member's own setup choice; setup only sets the lead agent and the agents hired during setup.

### models-16 (missing, size L)
Behaviour: Rings on the model button show remaining weekly or monthly and five-hour allowance, green turning red as it runs out.
Mercury today: No plan allowance is read or shown.

### models-17 (missing, size L)
Behaviour: Hovering the button, the menu, and settings list each limit's percentage left and reset time.
Mercury today: No limits or reset times anywhere.

### models-18 (missing, size M)
Behaviour: Allowance numbers come from the vendor programs on the Mac and stay there; unknown values are left empty instead of showing zero.
Mercury today: Only a rejected rate-limit event is read; no usage reading.

### models-19 (partly, size M)
Behaviour: Reaching a plan's ceiling during a conversation halts the run and tells the person the reset time.
Mercury today: Claude Code limit reports wait time; Codex and others give only prose errors. Plans also cannot be added in the app.

### models-20 (partly, size M)
Behaviour: The halted chat offers a button to carry on through a paid route such as the person's key; nothing is spent without that press.
Mercury today: Only Retry; the person must change the model first. No card offering another model or key.

### models-23 (partly, size S)
Behaviour: Timed runs blocked by a plan ceiling report it along with the reset time.
Mercury today: Failure carries a wait time only for Claude Code and only as relative duration.

### models-24 (partly, size M)
Behaviour: Agents can think on the person's Claude subscription through Claude Code, with no extra billing.
Mercury today: Engine runs Claude Code, but no screen or route adds it; setup says plans cannot be used.

### models-25 (partly, size M)
Behaviour: Agents can think on a ChatGPT subscription through Codex.
Mercury today: Engine runs Codex, but no screen or route adds it.

### models-26 (partly, size M)
Behaviour: OpenCode runs as a third option: its free models, any provider key, Copilot or a local model.
Mercury today: Engine can run an installed OpenCode, but it cannot be enabled from the app.

### models-29 (partly, size S)
Behaviour: Plan-run agents still get the app's instructions, memory, connected apps and tools, and the app keeps the conversation.
Mercury today: Implemented with the program's own tools removed, but unreachable because plans cannot be added.

### models-30 (partly, size S)
Behaviour: The app drives the vendor programs from a separate place of its own, so the person's projects and existing setup of those programs are not altered.
Mercury today: The engine runs each program in a temporary folder under the workspace with its own tools and settings switched off, but no screen or route adds a plan, so this never happens in the app.

### models-32 (missing, size M)
Behaviour: Plan settings reveal which copy of the vendor program runs and how trustworthy its version is, and allow switching to another copy or deleting the bundled one.
Mercury today: Programs are found on the path; no choice, version shown or removal.

### models-33 (partly, size M)
Behaviour: Each plan row states Ready, Not set up, Signed out or Update needed, with Check again.
Mercury today: Engine computes these states except update needed; the sheet shows fixed not-connected text.

### models-35 (missing, size M)
Behaviour: A login already made on the command line can be adopted only by an explicit step, and later account changes there do not affect agents.
Mercury today: No connect step; the engine would use whatever Terminal login exists.

### models-37 (missing, size S)
Behaviour: A plan can be detached from the app and reattached later, without logging the person out of the vendor's program.
Mercury today: Engine can remove a provider, but no route or button does.

### models-38 (missing, size M)
Behaviour: First-run setup lets the person move the lead agent onto their own subscription.
Mercury today: Setup offers local and keyed models and states that subscriptions cannot be used yet.

### models-43 (missing, size M)
Behaviour: Where a provider imposes a periodic allowance, the settings show the current month's figure.
Mercury today: No quota display.

### models-45 (partly, size M)
Behaviour: Save an OpenAI or OpenRouter key from its own row, with no address to type.
Mercury today: Only via the generic OpenAI-style server with a typed address; engine has both kinds. One such server at a time.

### models-46 (partly, size M)
Behaviour: Keys for Gemini, DeepSeek, Grok, Qwen, Mistral and others work, through an aggregator or directly.
Mercury today: Services with an OpenAI-style address, aggregators included, work through the one generic server form if the person types the address. There are no named rows, only one such server at a time, and the engine's Gemini, xAI, Groq, DeepSeek and Mistral kinds cannot be picked.

### models-47 (missing, size S)
Behaviour: Saving checks the key with its provider and the row then reads Working.
Mercury today: Key is stored without a check; it fails only at use.

### models-48 (missing, size S)
Behaviour: A key of the wrong provider, recognised by its prefix, is refused with a clear message.
Mercury today: No prefix or ownership check.

### models-50 (missing, size S)
Behaviour: A saved key shows its last four characters.
Mercury today: The field only says a key is saved; no characters of it are shown.

### models-51 (partly, size S)
Behaviour: Each saved key has Test, Replace and Remove.
Mercury today: Replace by typing a new one; no Test or Remove button.

### models-53 (partly, size M)
Behaviour: A rejected key is marked rejected in settings and owners or admins get a notification until it is fixed.
Mercury today: Status check knows a wrong key, but the keys screen shows no state and nobody is notified.

### models-55 (partly, size S)
Behaviour: Only owners and admins add or change keys; other members can see which are saved.
Mercury today: Keys belong to the notes folder on this Mac; the save route shows no owner or admin check.

### models-56 (partly, size M, needs owner decision)
Behaviour: One run paid by the person's key has a money ceiling, around 20 US dollars, as a guard against runaways.
Mercury today: Caps of 40 steps and a million tokens exist, not a money cap.

### models-75 (partly, size M)
Behaviour: See which agents used how much since a date, with who paid.
Mercury today: Per-agent seven-day run counts and per-run tokens only; no per-agent token totals or payer.

### models-76 (partly, size S)
Behaviour: When hosted or provider funds run out, work stops and its chat says why and what to do.
Mercury today: Shows the provider's message with Retry, but no suggested next step such as another model.

### models-88 (partly, size M)
Behaviour: A preference unfolds the reasoning and tool activity of every answer automatically.
Mercury today: The setting opens tool steps. Model thinking is streamed by the server but dropped by the interface, so it is never shown.

### models-x2 (missing, size S)
Behaviour: A model that needs a newer vendor program is left out of the list on older copies, and an agent already set to it stops and says how to fix that.
Mercury today: The engine only asks for an update when a program cannot list models at all; there is no per-model version check.

### agents-44 (partly, size S)
Behaviour: A workspace default can follow each member's own model account chosen at setup, naming what is used otherwise.
Mercury today: One workspace-wide model; no per-member choice.

### agents-51 (missing, size M)
Behaviour: When the chosen plan or model is exhausted or signed out: warn before sending, then ask or move to another.
Mercury today: The model picker notes a model that is no longer set up, but there is no warning above the message box before sending and no ask-or-switch choice.

### changelog-13 (partly, size S)
Behaviour: New conversations default to whatever model was last chosen by the person.
Mercury today: Only a new side chat copies its parent chat's model. A new chat or agent does not remember the person's last pick.

### changelog-19 (missing, size M, needs outside service)
Behaviour: When a plan usage read fails, the plan says usage is not available yet and keeps retrying instead of showing no limits.
Mercury today: No plan usage is read at all.

### changelog-43 (missing, size S)
Behaviour: A model needing a newer copy of the coding app than installed is hidden, with advice to update or use the bundled copy.
Mercury today: No version check of installed coding apps.

### changelog-46 (partly, size S)
Behaviour: When an answer breaks off midway, the chat identifies the engine and the cause and offers a retry below.
Mercury today: Errors name the provider and Retry exists; program crashes get generic wording.

### changelog-78 (partly, size S)
Behaviour: Model entries are one row each, with details appearing on pointer hover.
Mercury today: Hover shows only the model name.

### changelog-80 (partly, size M)
Behaviour: Hitting a plan limit mid-reply shows one card naming the plan, the limit and the reset day and time in local language and zone.
Mercury today: Message gives only a relative wait; no limit name or reset time.

### changelog-119 (partly, size S)
Behaviour: Reasoning effort is adjusted with a slider beneath the chosen model in any chat.
Mercury today: Thinking level is set in the agent panel, not in the model menu.

### changelog-124 (missing, size M, needs outside service)
Behaviour: Plan settings warn when a Claude sign-in will end within two weeks, with the day and time.
Mercury today: Sign-in expiry is not read.

### changelog-184 (missing, size S)
Behaviour: A lost sign-in is reported to the person only once.
Mercury today: Every failed run repeats it.

### changelog-248 (missing, size S)
Behaviour: Subscriptions are shown as compact tiles, with installation details tucked into an advanced section.
Mercury today: Plan rows open a side sheet; no Advanced grouping or accounts.

### changelog-253 (missing, size M)
Behaviour: At a weekly plan limit the agent asks how to continue and says when it resets.
Mercury today: The run fails with a wait time; no choice offered.

### work-63 (missing, size S)
Behaviour: Each schedule can use its own model.
Mercury today: Runs use the agent’s model; schedules have no model field.
