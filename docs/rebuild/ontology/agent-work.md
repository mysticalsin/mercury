# What agents do

Detail pages of the [ontology audit](README.md). Read at commit `2690177`; paths and line numbers are from the root of the repository at that commit. "Bug, confirmed by reading" means the code was followed from both ends, not that it was run.

## W1. Where a run came from is not modelled
**Concept.** A job should carry one typed origin (person in own chat, schedule, folder change, delegation, handoff, workflow card, to-do, follow-up) plus its audience. Gates should ask that. Today each gate keeps its own list of field names.
**Model fault.** Separate optional fields set at crates/crew-core/src/jobs.rs:331-340 (`delegatedBy`, `handoff`, `schedule`), crates/crew-core/src/jobs.rs:368 (`parentJob`), crates/crew-core/src/folders.rs:216, crates/crew-core/src/todos.rs:357.
**Workarounds** (the lists disagree):
- crates/crew-core/src/computer/allow.rs:16: who may grant or use a standing allowance
- crates/crew-core/src/jobs.rs:133-134: whose result counts as words from elsewhere
- crates/crew-core/src/history.rs:83-84: whose results are never reused as history
- crates/crew-core/src/history.rs:117: who gets no chat history
- crates/crew-core/src/browsing.rs:30-31: who may browse
- crates/crew-core/src/folder_output.rs:30: who may save into a folder
- crates/crew-core/src/invoices.rs:142-145: who may review invoices
- crates/crew-core/src/statements.rs:314: who may run a ledger job
- crates/crew-core/src/note_requests.rs:40: which earlier reply a correction may refer to
- crates/crew-core/src/note_requests.rs:95: who may state a correction
- crates/crew-core/src/page_chats.rs:108-109: who may edit a page
- crates/crew-core/src/page_chats.rs:146: which earlier page reply may be revised
- crates/crew-core/src/plans.rs:65-66: whose plain words are read as a draft request
- crates/crew-core/src/plans.rs:84: who may plan a room
- crates/crew-core/src/plans.rs:111: who may plan files
- crates/crew-core/src/room_requests.rs:73-74: who may request room changes
- crates/crew-core/src/local_tools.rs:245: who may use a reviewed tool call
- crates/crew-core/src/runner.rs:256: who may ask what needs them
- crates/crew-core/src/agent_tools.rs:109: who may read notes
- crates/crew-core/src/computer/mod.rs:49-54: who gets computer tools
- crates/crew-core/src/apps.rs:627-632: who gets app tools
- crates/crew-core/src/jobs.rs:434-436: copies `folderEvent` onto a retry by hand
- crates/crew-core/src/folders.rs:216: marks a folder-started run a second way (it is already a schedule run)
**Harm so far.**
- **bug, confirmed by reading:** crates/crew-core/src/computer/allow.rs:13-14 says handed-over work asks each time, but the list at :16 has `delegatedBy` and not `handoff`. "Hand off" offers every agent including the chat's own (apps/desktop/src/shell/composer-options.js:31-36, apps/desktop/src/shell/conversation.js:469-480); choosing it leaves `delegatedBy` empty (crates/crew-core/src/jobs.rs:329,334). The handoff does end "this chat" grants (crates/crew-core/src/history.rs:111-112), but an "always" rule still covers the run (crates/crew-core/src/computer/allow.rs:20-35) and new grants can be offered (crates/crew-core/src/agent_run.rs:98-100).
- **possible, needs a run:** a to-do run (`todo`) is covered in the same way. Its prompt is the person's instructions (crates/crew-core/src/todos.rs:353), so it may be meant.
**Fix.** Add `origin` (enum with payload) and `audience`, set once in `submit`, with one `may(origin, action)` table. Medium; old jobs can be derived from the fields on read.
**Confidence.** Confirmed.
**Verdict: holds** because the lists answer different questions but each re-derives the same origin from field presence, and one has a gap.

## W2. A chat's exposure to outside words is not a fact about the chat
**Concept.** "Allow in this chat" holds until the chat reads words from elsewhere (docs/rebuild/CONTRACTS.md:70). That is a relation between grant time and the chat's inputs. The model stores only the grant and relies on every input path to delete it.
**Model fault.** The `allowance` entry `{lasts, agent, thread, pin, ...}` (crates/crew-core/src/computer/allow.rs:49-52) has no "valid since", and the thread records nothing about what it has read.
**Workarounds** (all callers of `computer::outside`, crates/crew-core/src/computer/allow.rs:68-81):
- crates/crew-core/src/jobs.rs:133-136: at finish, guessed from `modelled` plus the origin list
- crates/crew-core/src/jobs.rs:395-396: at submit with attachments
- crates/crew-core/src/model_run.rs:113-115: material or files sent to the model
- crates/crew-core/src/agent_run.rs:307-308: a tool whose result carries outside words
- crates/crew-core/src/local_tools.rs:285: reviewed tool reply
- crates/crew-core/src/history.rs:111-112: handoff
- crates/crew-core/src/browsing.rs:268-269: page read
- crates/crew-core/src/model_run.rs:162-163: sets `modelled`, read at finish
**Harm so far.** No missing call found. The command-line model programs have their own tools taken away (crates/agent-engine/src/cli.rs:1-3,506), so they are not a hidden input path. crates/crew-core/tests/computer.rs:350,367,669 pin individual paths.
**Fix.** Record a sequence number on the thread when content enters and have `covers` compare it with the grant. This only helps if content enters at one recording point; otherwise every path must still remember to record. Small to medium.
**Confidence.** Confirmed.
**Verdict: holds in part** because the deletion calls show the missing relation, but the rule itself is documented and a timestamp without a single input point keeps the same risk.

## W3. An approval is not a thing
**Concept.** A request for consent (what was shown, who may answer, choices, expiry, answer) should be its own record, several per job. Today it is loose fields on the job, in several shapes told apart by which other field exists.
**Model fault.** `status=waiting` + `wait` + `question` + `proposal` + `decision`, plus `modelCall`+`run` (a model's tool call), `toolCall` (reviewed MCP call) or `proposal.tool` (typed command). A second slot, `roomApprover`/`roomDecision`, covers the room owner. The call being asked about lives inside the engine's saved run (crates/agent-engine/src/types.rs:247-251 `Transcript.pending`, crates/agent-engine/src/types.rs:262-263). The proposal is erased when the run resumes (crates/crew-core/src/agent_run.rs:250).
**Workarounds.**
- crates/crew-core/src/agent_run.rs:94-105: writes `modelCall` and `proposal` side by side
- crates/crew-core/src/agent_run.rs:119-147: keeps the chosen grant and the send delay on the job
- crates/crew-core/src/agent_run.rs:246-250: wipes both and the decision to make room
- crates/crew-core/src/jobs.rs:149-166: labels the request from `wait`
- crates/crew-core/src/jobs.rs:461-514: one responder branching on `wait`
- crates/crew-core/src/jobs.rs:468-484: separate room-owner approval path
- crates/crew-core/src/jobs.rs:517-531: digs arguments out of `run.transcript.pending[0]`, else `proposal`
- crates/crew-core/src/jobs.rs:533-574: choices depend on which hook matches
- crates/crew-core/src/jobs.rs:566: `confirmedDeletion` is one more kind of consent
- crates/crew-core/src/local_tools.rs:43-46: tells the two tool approvals apart
- crates/crew-core/src/schedule_review.rs:46-63: compares 11 job fields to decide two asks are the same
- crates/crew-core/src/notch.rs:24-43: card identity is (job, version)
- crates/crew-core/src/notch.rs:52-60: a dismissal is stored against that pair, so any job save shows a new card
- crates/agent-engine/src/run.rs:357-359: the engine takes the first pending call as the one that waits
- apps/desktop/src/shell/decisions.js:10-19: verdict label from `wait`, `modelCall`, `toolCall`, tool string
- apps/desktop/src/shell/decisions.js:29-46: which buttons exist, from the same flags
- apps/desktop/src/shell/notch.js:82-90: re-derives what is asked
- apps/desktop/src/shell/attention.js:15-23: same
- apps/desktop/src/shell/state.js:25-29: re-derives who is asked, for four entry kinds
**Harm so far.**
- **bug, confirmed by reading (wrong numbers):** apps/desktop/src/shell/rooms.js:17 counts a decision only when `j.proposal` exists and `decision` is approved or denied. An approved model tool call has both wiped (crates/crew-core/src/agent_run.rs:250); a denied one keeps them (crates/crew-core/src/jobs.rs:489-497). "How its work lands" drops approved model approvals and keeps refusals.
- **possible, needs a run:** crates/crew-core/src/history.rs:82-84 keeps `remember`, `save` and others out of later history by `proposal.tool`. A completed model run has no proposal left (and under Just do it never had one, crates/crew-core/src/agent_run.rs:79-83), so the rule reaches only typed commands. Whether it was meant to cover model calls is not stated; the test (crates/crew-core/tests/history.rs:115) uses the typed `/remember`.
- A job keeps only the latest request; earlier ones survive as steps and in the action record.
**Fix.** An `approval` record (job, kind, card, pin, approver, answer, expiry) rendered the same way for all sources. Large; waiting jobs must be converted.
**Confidence.** Confirmed.
**Verdict: holds** because every consumer rebuilds "what is being asked" from flags and the erasure already gives a wrong count.

## W4. There are two assistants
**Concept.** "Ask" (vault server) and the crew's agents are both a conversation with a model that reads notes and proposes things. They share no thread, message, draft, approval or provenance model.
**Model fault.** crates/local-brain-server/src/agent.rs:20 (chats as `.rain/chats/*.json`), :66-93 `Draft`, :108-115 `ChatThread`, against crew entries `thread`, `job`, `proposal`.
**Workarounds** (each thing done twice):
- crates/local-brain-server/src/agent.rs:160-188: rewrites stored conversation text when a note is locked
- crates/local-brain-server/src/agent.rs:192-227: applies that to every chat
- crates/crew-core/src/agent_tools.rs:267-345: the crew's version, flags jobs and withholds on read
- crates/local-brain-server/src/agent.rs:638-665: saves an Ask draft after review
- crates/crew-core/src/jobs.rs:533-574: the crew's decision
- crates/crew-core/src/runner.rs:365-375: the crew's apply
- crates/local-brain-server/src/agent.rs:320-322: injection screening in Ask
- crates/local-brain-server/src/agent.rs:341-350: flags cited records
- crates/crew-core/src/model_run.rs:52-74: screening in the crew
- crates/local-brain-server/src/agent.rs:598: model choice through `llm::chosen`, while a job carries its own `model`
**Harm so far.** None seen as a bug. crates/local-brain-server/src/agent.rs:155-159 says a whole conversation is hidden because later messages can retell the note.
**Fix.** Make Ask a thread with the lead agent in the crew store. Large; `.rain/chats` must be imported or left read-only.
**Confidence.** Confirmed for the two models; screens not compared.
**Verdict: holds in part** because the models are duplicated, but docs/rebuild/PLAN.md:5 keeps Mercury's own features in a section of their own, so this is a product decision first.

## W5. A job is also every other kind of record of work
**Concept.** A job means "a message a model answers". Direct actions, unsent emails, reports and coordinators are different things. They are built by submitting an invented chat message and then overwriting it.
**Model fault.** `job` with optional `browser`, `cards`, `toolCall`, `invoiceReport`, `invoiceRequest`, `filePlan`, `roomRequest`, `folderTarget`; hooks selected by field presence.
**Workarounds.**
- crates/crew-core/src/mail.rs:97-108: fake prompt "Prepare email draft · …", then forced to waiting
- crates/crew-core/src/local_tools.rs:220-230: fake prompt "Use …", then forced to waiting
- crates/crew-core/src/plans.rs:168-175: turns a structured file plan back into a `/file name | text` message
- crates/crew-core/src/mail.rs:199-208: `defer` cancels the job
- crates/crew-core/src/mail.rs:210-233: `restore` turns a terminal job back to waiting
- crates/crew-core/src/invoices.rs:164-189: edits `result` and `decision` of ended drafts to withdraw them
- crates/crew-core/src/invoices.rs:221-228: scans all jobs for the latest one with the same request
- crates/crew-core/src/invoices.rs:127-128: finds reports by scanning jobs
- crates/crew-core/src/invoices.rs:265: finds duplicates by scanning jobs
- crates/crew-core/src/history.rs:82-84: excludes non-conversation jobs from history
- apps/desktop/src/shell/activity-data.js:24: excludes invented messages from message counts
- apps/desktop/src/shell/conversation.js:237: long field list deciding whether Hand off is offered
- apps/desktop/src/shell/conversation.js:179-193: renders the result differently per hidden kind
**Harm so far.** crates/crew-core/src/jobs.rs:186 says "Terminal jobs are immutable"; crates/crew-core/src/mail.rs:228 and crates/crew-core/src/invoices.rs:183 change them. That comment is about Stop, so this is a broken expectation, not a shown bug. Request chains use five links (`retryOf`, `revises`, `supersedes`, `replacedBy`, `previousAsk`).
**Fix.** Give email draft, invoice review and direct action their own records and keep job for one attempt at answering. Large; data must move.
**Confidence.** Confirmed.
**Verdict: holds in part** because email drafts, reports and direct calls are clearly other things, but workflow cards and to-do runs really are model messages.

## W6. A model choice is one label string, and "no model" is a fake label
**Concept.** A choice of model is a provider and a model, or none. It is one string, `"<Provider> · <model>"` or `Local tools`, compared and split wherever it is used.
**Model fault.** crates/crew-core/src/model_status.rs:10 and crates/crew-core/src/jobs.rs:19 `LOCAL`; default crates/crew-core/src/settings.rs:100; crates/agent-engine/src/registry.rs:26 the separator; crates/agent-engine/src/types.rs:104-105 the label is what is stored; crates/agent-engine/src/registry.rs:554-558 finds the provider by its editable name, although it has an id (crates/agent-engine/src/registry.rs:98).
**Workarounds.**
- crates/agent-engine/src/registry.rs:377: bans `·` in provider names
- crates/agent-engine/src/registry.rs:380: bans a provider called "Local tools"
- crates/agent-engine/src/registry.rs:556: splits the label into name and model
- crates/local-brain-server/src/llm.rs:110: splits it again for the Ask settings
- crates/local-brain-server/src/crew/hover/brain.rs:39: splits it for Hover
- crates/crew-core/src/model_run.rs:43-47: splits it for the step name
- crates/crew-core/src/model_run.rs:155: splits it for the model name
- crates/crew-core/src/model_status.rs:11: builds labels from a prefix
- crates/crew-core/src/runner.rs:237: branch on `LOCAL`
- crates/crew-core/src/runner.rs:251: branch on `LOCAL`
- crates/crew-core/src/runner.rs:267: branch on `LOCAL`
- crates/crew-core/src/workflows.rs:396: branch on `LOCAL`
- crates/crew-core/src/page_chats.rs:188: branch on `LOCAL`
- crates/crew-core/src/page_chats.rs:201: branch on `LOCAL`
- crates/crew-core/src/plans.rs:66: branch on `LOCAL`
- crates/crew-core/src/room_requests.rs:51: branch on `LOCAL`
- crates/crew-core/src/revenue.rs:20: branch on `LOCAL`
- crates/crew-core/src/statements.rs:43: branch on `LOCAL`
- crates/crew-core/src/skills.rs:110: the literal "Local tools"
- crates/crew-core/src/agents.rs:172: literal default
- crates/crew-core/src/agents.rs:246: literal default
- crates/crew-core/src/invoices.rs:153: rewrites the model field after the fact
- crates/crew-core/src/statements.rs:318: same
- crates/crew-core/src/mail.rs:103: same
- crates/crew-core/src/local_tools.rs:226: same
- apps/desktop/src/shell/page-chat.js:139: compares the literal
- apps/desktop/src/shell/first-run.js:75: reads "on this computer" from the label by regex
- apps/desktop/src/shell/first-run.js:79: splits the label for the provider name
- apps/desktop/src/shell/first-run.js:76: the literal
- apps/desktop/src/shell/rail.js:238: groups usage by the literal
**Harm so far.** None seen. The `modelled` flag (crates/crew-core/src/model_run.rs:163) is not caused by this: a run with a model chosen can still be answered by a command, so who wrote the result must be recorded anyway. The step-text fallback at apps/desktop/src/shell/activity-data.js:30 only serves jobs saved before `usageAt` (old data).
**Fix.** `model: Option<{provider id, model}>` on agent, thread, workspace and run. Medium; stored labels can be parsed on read.
**Confidence.** Confirmed.
**Verdict: holds** because the string is split and banned-around in many places that a two-field value would not need.

## W7. A run's lifecycle is several fields that must agree
**Concept.** One state with its data (queued, running-model, running-work, held send, waiting-on-X, ended-because-Y) is spread over `status`, `wait`, `phase`, `decision`, `claim`, `sendAt`, `sendBoot`, `writing`, `unconfirmed`, `stopped`, `cut`.
**Model fault.** crates/crew-core/src/jobs.rs:17-18 (strings), crates/crew-core/src/jobs.rs:337-338 (set at submit). The engine below already returns a typed outcome (crates/agent-engine/src/types.rs:259-267).
**Workarounds.**
- crates/crew-core/src/worker.rs:30: claim prefix "model-" says which kind of work is out
- crates/crew-core/src/worker.rs:40: reads the prefix after a restart
- crates/crew-core/src/worker.rs:366-371: writes it
- crates/crew-core/src/agent_run.rs:144: held send is `running` + `sendAt`
- crates/crew-core/src/agent_run.rs:177-192: undo strips fields and waits again
- crates/crew-core/src/folder_output.rs:184-188: `writing` turns into `unconfirmed`
- crates/crew-core/src/jobs.rs:405: retry checks `unconfirmed`
- crates/crew-core/src/jobs.rs:409-412: retry checks `replacedBy` and `decision`
- crates/crew-core/src/mail.rs:152: status + wait to recognise an open draft
- crates/crew-core/src/mail.rs:202: status + wait + tool
- crates/crew-core/src/mail.rs:213-215: status + decision + tool
- crates/crew-core/src/schedule_review.rs:67-69: superseded is `cancelled` plus a `decision`
- crates/crew-core/src/mail.rs:194-195: replaced, the same way
- crates/crew-core/src/jobs.rs:611-613: redirected, the same way
- crates/crew-core/src/invoices.rs:177-181: withdrawn, the same way
- crates/crew-core/src/queueing.rs:131-136: progress text chosen from `phase`
- apps/desktop/src/shell/conversation.js:194-202: progress text from `status` and `queuedFor`
- apps/desktop/src/shell/attention.js:22: shows `wait||status` raw
- apps/desktop/src/shell/rooms.js:21: shows `wait||status` raw
**Harm so far.** None seen beyond cause 5.
**Fix.** A serialized enum `state` with per-variant data, written only by jobs functions. Medium to large; about 20 lines of SQL read `$.status` or `$.wait`, so keep `status` as the tag.
**Confidence.** Confirmed.
**Verdict: holds in part** because one state type would replace the field combinations, but `sendBoot`, the claim token and `writing`/`unconfirmed` are crash safety and stay as state data.

## W8. What a run has read is modelled several ways
**Concept.** A run has inputs, each with an id, version and kind. Note locking, permissions and reuse should derive from that one list.
**Model fault.** `evidence`, `fileVersions`, `citations`, `pageTarget`, `notes`+`vault`, `historyIds` on the job, plus derived flags `locked` and `unchecked`.
**Workarounds.**
- crates/crew-core/src/history.rs:44-53: merges four of them
- crates/crew-core/src/history.rs:87-99: checks and copies notes separately from the other references
- crates/crew-core/src/jobs.rs:647-659: checks `evidence`, then `citations`
- crates/crew-core/src/jobs.rs:660: then attachments
- crates/crew-core/src/agent_tools.rs:267-291: recomputes locked/hidden, trusting a stored flag for other vaults
- crates/crew-core/src/agent_tools.rs:310-345: rewrites the `locked` flag on every lock change
- crates/crew-core/src/jobs.rs:84-86: sets `unchecked` on restored jobs with notes
- crates/crew-core/src/jobs.rs:123: a second test of locked at finish
- crates/crew-core/src/jobs.rs:42: withholding applied per reader
- crates/crew-core/src/exports.rs:212-218: same, for export
- crates/crew-core/src/store.rs:82-89: `vault_of` and `moved`
- crates/crew-core/src/jobs.rs:408: retry refuses another vault
**Harm so far.** None seen as a bug. Comments at crates/crew-core/src/jobs.rs:83 and crates/crew-core/src/agent_tools.rs:276-277 describe cases the flags cannot settle alone. crates/crew-core/tests/history.rs:67 guards inheritance.
**Fix.** One `inputs: [{kind, id, version, vault}]`, with lock state computed and not stored where the vault is open. Medium; convert on read.
**Confidence.** Confirmed.
**Verdict: holds in part** because the lists could be one, but a stored "was locked" or "unchecked" is still needed when the vault is away or the database came from a backup.

## W9. Everything is an `Entry` with a free `kind` and untyped `data`: the cost
**Concept.** 32 kinds with different fields and relations share one type (crates/crew-core/src/entry.rs:5-17, access crates/crew-core/src/store.rs:517-528). The job alone uses close to 100 distinct keys.
**Where the cost lands.**
- crates/crew-core/src/rooms.rs:189-192: relations cleaned by hand through a JSON path
- crates/crew-core/src/account_removal.rs:313-323: same
- crates/crew-core/src/agents.rs:272-307: same (`stop_dependent`)
- crates/crew-core/src/local_tools.rs:128-134: same
- crates/crew-core/src/agents.rs:151-156: referential check by query
- crates/crew-core/src/agents.rs:457-461: same
- crates/crew-core/src/account_removal.rs:211-235: person fields found by a hand list
- crates/crew-core/src/jobs.rs:36-37: strips `claim`/`run` for one reader
- crates/crew-core/src/exports.rs:214-215: strips them for another
- crates/local-brain-server/src/crew/people.rs:208-217: strips them for a third
- crates/crew-core/src/agents.rs:332: main thread found by scan
- crates/crew-core/src/agents.rs:210: lead found by scan
- crates/crew-core/src/invoices.rs:128: loads every job to find some
- crates/crew-core/src/invoices.rs:225: same
- crates/crew-core/src/invoices.rs:265: same
- crates/crew-core/src/plans.rs:163: same
- crates/crew-core/src/local_tools.rs:129: same
- crates/crew-core/src/entry.rs:41-47: a misspelled key reads as empty or 0
- crates/crew-core/src/todos.rs:357: `todo` is a to-do id on a job
- crates/crew-core/src/sites.rs:52-53: `todo` is a page queue on a website
- About 90 lines of SQL using `json_extract`, `json_set`, `json_each`, `json_remove` or `json_array` in crew-core and local-brain-server
**Harm so far.** None seen as a live bug; causes 1, 3, 5, 7 and 8 are what it enables.
**Fix.** Typed structs per kind over the same table (serde on `data`), starting with job. Large, incremental; no data move.
**Confidence.** Confirmed.
**Verdict: holds** because typed records would remove the hand lists and unchecked key access, though cross-record clean-up also needs real relations.

## W10. Two automation systems
**Concept.** A schedule and an automation (orb) are both "standing work that starts on a trigger", with separate identity, triggers, run record and pause.
**Model fault.** Orbs are files in `Orbs/` with strings "schedule <cron>" / "event <name>" (crates/orbs-runtime/src/lib.rs:124-139); crew schedules are entries with frequency, time and days (crates/crew-core/src/schedules.rs:22-30) plus a folder trigger (crates/crew-core/src/folders.rs:201-221).
**Workarounds** (duplicates):
- crates/orbs-runtime/src/cron.rs:51: due computation for orbs
- crates/orbs-runtime/src/lib.rs:258-271: runs due orbs
- crates/crew-core/src/schedules.rs:132-136: next time for crew schedules
- crates/crew-core/src/schedules.rs:450: runs due schedules
- crates/local-brain-server/src/background.rs:72: separate timer for orbs
- crates/local-brain-server/src/lib.rs:138: separate event path for orbs
**Harm so far.** None seen. The earlier claim that the screen asks for text a run ignores is not harm: the screen says so ("Effort (saved, not used yet)", "Description (for you, a run does not read it)", apps/desktop/src/mercury/views/OrbsConsole.tsx:127,149). Orbs run no model; they are fixed tools over the vault (crates/orbs-runtime/src/lib.rs:291-451), so their tool list and "no review" are their design.
**Fix.** Only if the product wants one list of standing work: give both one trigger type. Medium; `Orbs/` files are user data and must be kept.
**Confidence.** Confirmed.
**Verdict: holds in part** because scheduling is done twice, but the two do different work and live in different stores on purpose.

## W11. Agents are identified by name, template string or convention
**Concept.** A catalog role needs a stable id and declared abilities. The lead should be a named relation of a member.
**Model fault.** `template` stores the catalog display name (crates/crew-core/src/agents.rs:174-176); `lead` is a boolean found by scanning (crates/crew-core/src/agents.rs:210).
**Workarounds.**
- crates/crew-core/src/invoices.rs:143: feature gate by template name (list at crates/crew-core/src/invoices.rs:19)
- crates/crew-core/src/statements.rs:46: same
- crates/crew-core/src/statements.rs:312: same
- crates/crew-core/src/agents.rs:478: existing hire found by template name
- crates/crew-core/src/discovery.rs:72-73: installed roles by template name
- crates/crew-core/src/first_run.rs:83: matches template or lowercased name
- crates/crew-core/src/jobs.rs:247-264: recipient by `@name`
- crates/crew-core/src/room_requests.rs:47: literal "Mercury"
- crates/crew-core/src/room_requests.rs:55-60: records by exact name
- crates/crew-core/src/room_requests.rs:95-97: agents by exact name
- crates/crew-core/src/runner.rs:287: behaviour by role string `task == "actions"`
- crates/crew-core/src/note_checks.rs:180: lead by scan
- crates/crew-core/src/agents.rs:235: lead special case
- crates/crew-core/src/agents.rs:321: lead special case
- crates/crew-core/src/rooms.rs:116: lead special case
- crates/crew-core/src/settings.rs:403: lead special case
- apps/desktop/src/shell/state.js:15: lead by scan
- apps/desktop/src/shell/conversation.js:107-108: greeting by template name
- apps/desktop/src/shell/composer-options.js:11: commands by template name
- apps/desktop/src/shell/composer-options.js:13-14: same
- apps/desktop/src/shell/first-job.js:28: first job matched by template name
- apps/desktop/src/shell/first-job.js:79: card chosen by template name
- apps/desktop/src/shell/teams.js:10: existing agent by template name
- apps/desktop/src/shell/discovery-view.js:6-8: catalog and installed rows by name
- apps/desktop/src/shell/first-run.js:174: matches template or lowercased name
**Harm so far.** None seen. Renaming a catalog role would leave existing agents pointing at the old name.
**Fix.** A stable role id on the catalog and agent, and `members.lead`. Small to medium; map existing names once.
**Confidence.** Confirmed.
**Verdict: holds** because the features would test an id or a declared ability; only `@name` and typed room names are real user input and stay.

## W12. Names that mean several things
- apps/desktop/src/shell/session-drafts.js:30-31: "draft" is unsent composer text
- crates/local-brain-server/src/agent.rs:66-78: "Draft" is a note or task Ask proposes
- crates/crew-core/src/mail.rs:103: `wait="draft"` is an unsent email
- crates/crew-core/src/runner.rs:395: "draft" is an artifact of kind "Drafts"
- Tool: model tool, agent ability (`tools`), step source label, proposal operation (`proposal.tool`), MCP server tool, orb tool
- crates/crew-core/src/folders.rs:91: folder `status` is UI text "Syncing"
- crates/crew-core/src/folders.rs:118: "Paused" beside a `paused` flag
- crates/crew-core/src/folder_sync.rs:102: "Needs attention"
- crates/crew-core/src/folder_output.rs:173: "Syncing" set from another module
**Fix.** Rename as the earlier fixes land. Small. **Confidence.** Confirmed.
**Verdict: holds in part** because the folder status strings are a real modelling fault and the rest is only wording.

## Looked like one, is not
- `pin`, `configVersion`, `senderVersion`: deliberate "consent to exactly this" checks.
- `sendBoot` and the worker's claim token itself: crash safety (only the "model-" prefix is in cause 7).
- Hover's in-memory approval (crates/local-brain-server/src/crew/hover/gate.rs): separate by design, outside every workspace.
- crates/crew-core/src/outside.rs remote agents: a real boundary to someone else's agent.
- Sentence patterns in room_requests, page_edits, note_requests: parsing what a person typed.
- Room, thread and side chat: the relations are explicit.
- Queueing "place" (room or thread): a deliberate scheduling rule.
- Old automation tool id rewrite (crates/orbs-runtime/src/lib.rs:110): reading an old format.
- The reserved tool name `ask_user` (crates/agent-engine/src/types.rs:269-270): the engine's contract with a model.
- apps/desktop/src/shell/mail.js:6 accepting `draft` and `email`: the Drafts rail shows both kinds on purpose.

## Not read, or only searched
- crates/agent-engine: searched and read in the parts cited; the provider adapters were not read line by line.
- crates/crew-core/src/office.rs: not read. Money/revenue, notifications and hook_tests: searched only.
- Mostly unread: actions.rs, apps.rs, computer/look.rs and process.rs, brain.rs, library.rs, sites, site_reader, imports, discovery, folders, folder_sync, most of plans, note_checks.
- docs/rebuild: only searched.
- React section and shell beyond the cited lines: only searched.
- No tests run; of the tests cited, only history.rs:115 and computer.rs:669 were opened.
