# Ontology audit

Where Mercury has code that makes up for something the design has no name for, such as a note without an identity of its own. Read at commit `2690177` on 23 December 2026.

## The short answer

**45 root causes**, found in about 1,200 cited places (the gap itself, the code that works around it, and where it does harm). They come down to four habits:

1. **Things have no identity of their own.** Notes, vaults, people, models and settings are known by a title, a path, an address, a label or a position.
2. **Links are kept as text.** A task points to a note by its title, a run says where it came from through loose fields, a copy does not say what it was copied from.
3. **State is read back from words.** Whether a file is sealed, a model is local or an invoice is eligible is worked out from the wording.
4. **There are two of many things.** Two halves were joined, so there are two assistants, two clients, two ways to ask for a yes and nine kinds of connection.

They have already caused **34 faults** that can be followed in the code; they are listed below. Three suspected causes turned out not to be any (N11, N12, I11 in the detail pages say why).

## How it was done

Six readers each took one part of the code, and three others then tried to prove them wrong: about 100 line numbers or claims were corrected and about 60 removed. Every cited file and line was checked to exist. Nothing was run, so "fault" here means that the code was followed from both ends. Each detail page ends with what looked like a cause but is not, and what was not read.

## The root causes

Size of the fix: S is hours, M is days, L is weeks. "Places" counts cited places in the code.

### High

| # | What is missing | What it has caused | Fix | Places | Details |
| --- | --- | --- | --- | --- | --- |
| 1 | A note has no stored identity. The id is worked out from the file name, and can change on a lock, a move or a copy | Replies that read a note can stay readable after it is locked; copies change id | M to L | 35 | [N1](notes.md#n1-a-notes-identity-is-not-stored) |
| 2 | A title is used as the link between a note, a task and a meeting | Tasks lose their note after a rename; doubles; two notes with one title lead to different places | M | 17 | [N2](notes.md#n2-a-title-is-used-as-the-reference-between-items) |
| 3 | Text made from a note does not say which note it came from | The title of a locked note stays readable in some tasks | M | 32 | [N3](notes.md#n3-derived-text-does-not-record-which-notes-it-came-from), [W8](agent-work.md#w8-what-a-run-has-read-is-modelled-several-ways) |
| 4 | A copy of an outside item is stored as an ordinary note | A deleted copy comes back; a Finder copy can be updated or removed instead of the real one | M | 20 | [N4](notes.md#n4-a-synced-copy-is-not-modelled-apart-from-a-note) |
| 5 | A person is known by their email address, and the person at this Mac by an invented one | Folder and tool permissions survive deleting the account | L | 80 | [P1](people-and-folders.md#p1-an-account-is-identified-by-its-email-address), [P4](people-and-folders.md#p4-the-person-at-this-computer-is-a-fake-address-and-a-repeated-comparison) |
| 6 | A run does not say where it came from, so each rule keeps its own list of field names | The lists disagree: an "always allow" rule also covers handed-over work | M | 35 | [W1](agent-work.md#w1-where-a-run-came-from-is-not-modelled) |
| 7 | A request for a yes is not a thing of its own, only loose fields on a run | Rooms count refusals but not approvals | L | 41 | [W3](agent-work.md#w3-an-approval-is-not-a-thing), [I10](interface.md#i10-something-that-needs-you-is-not-one-concept) |
| 8 | A chat does not record that it has read words from outside | None found; every way in must remember to cancel the chat's allowance | S to M | 15 | [W2](agent-work.md#w2-a-chats-exposure-to-outside-words-is-not-a-fact-about-the-chat) |
| 9 | A model is a piece of text ("Provider · model"), and "no model" is a made-up model | Cloud models are shown as being on this computer | S for the words, M to L for the rest | 116 | [W6](agent-work.md#w6-a-model-choice-is-one-label-string-and-no-model-is-a-fake-label), [S1](outside-services.md#s1-a-model-is-a-string-not-a-thing-with-a-provider-a-name-and-a-place-where-it-runs), [S2](outside-services.md#s2-a-providers-identity-is-its-editable-name-and-elsewhere-its-kind), [S7](outside-services.md#s7-no-model-is-a-fake-model-called-local-tools) |
| 10 | Text that is typed but not saved has no owner | Text typed in one vault shows up in the next one opened | S for the fault, L for the rest | 38 | [I1](interface.md#i1-unsent-text-has-no-owner) |
| 11 | A window's number is lost before its content is read, so windows are matched by size and place | Not shown; a wrong window could be read when two have the same frame | M | 15 | [M1](mac.md#m1-a-windows-number-does-not-reach-accessibility-reads) |
| 12 | A meeting action and its task are two records without a link, and a due date is any phrase | Making tasks stops at "by friday"; a finished task never ticks the action; doubles | M | 21 | [M2](mac.md#m2-a-meeting-action-and-its-task-have-no-link-and-due-is-any-phrase), [N8](notes.md#n8-meeting-actions-and-summary-exist-twice) |
| 13 | There are two assistants: Ask, and the lead agent | None; locking, review and safety checks are written twice | L, a product decision | 12 | [W4](agent-work.md#w4-there-are-two-assistants) |

### Medium

| # | What is missing | What it has caused | Fix | Places | Details |
| --- | --- | --- | --- | --- | --- |
| 14 | That a file is sealed is read from its name | None | M | 23 | [N5](notes.md#n5-sealed-has-no-field-it-is-inferred-from-names) |
| 15 | One attachment can belong to several notes | None | M | 15 | [N6](notes.md#n6-several-notes-can-own-one-attachment) |
| 16 | A locked note is an ordinary note with stand-in text, and its opened form is a second note | Unsaved text of a locked note stays in memory; locked notes lower the health score | M | 75 | [N7](notes.md#n7-a-locked-note-is-a-normal-note-with-fake-fields), [I2](interface.md#i2-the-opened-form-of-a-locked-note-is-a-second-note-held-beside-the-note) |
| 17 | "Sent" is a word on the note, beside a separate receipt | None | S to M | 12 | [N9](notes.md#n9-sent-is-a-free-text-label-on-the-item) |
| 18 | A vault is known by its path | Moving the folder loses connectors, assistant sign-ins and approved addresses (it fails safe) | M | 16 | [P2](people-and-folders.md#p2-a-vault-has-no-stable-identity) |
| 19 | Nothing says which vault goes with which database | None confirmed | L, after the one above | 52 | [P3](people-and-folders.md#p3-nothing-says-which-vault-goes-with-which-workspace-database) |
| 20 | A run is also every other record of work: mail drafts, reports, direct calls | None confirmed | L | 16 | [W5](agent-work.md#w5-a-job-is-also-every-other-kind-of-record-of-work) |
| 21 | The state of a run is spread over eleven fields | None | M to L | 22 | [W7](agent-work.md#w7-a-runs-lifecycle-is-several-fields-that-must-agree) |
| 22 | Every record is free-form data: 32 kinds, about 100 keys on a run alone | None by itself; it lets the faults above happen | L, in steps | 22 | [W9](agent-work.md#w9-everything-is-an-entry-with-a-free-kind-and-untyped-data-the-cost) |
| 23 | There are two ways to run work on a schedule | None; they do different work | M, a product decision | 12 | [W10](agent-work.md#w10-two-automation-systems) |
| 24 | Agents, permissions, skills and templates are recognised by their English names | "Synced from this Mac" also lists online accounts | S for the fault, L for the rest | 67 | [W11](agent-work.md#w11-agents-are-identified-by-name-template-string-or-convention), [I6](interface.md#i6-display-labels-are-the-identity-of-kinds) |
| 25 | There is no single record of a connection to an outside service: nine kinds exist | MCP servers added under Connections cannot be used by any agent | L; first decide which list stays | 28 | [S3](outside-services.md#s3-there-is-no-one-connection-to-an-outside-service) |
| 26 | Sending something out and recording it are separate steps | A message to an outside agent was not recorded | S for the fault, M for the rest | 32 | [S4](outside-services.md#s4-leaving-this-computer-and-the-record-of-it-are-not-one-operation) |
| 27 | Whether something is allowed is worked out again in each place | None confirmed | M | 26 | [S5](outside-services.md#s5-permission-is-not-one-computed-answer) |
| 28 | A yes about an address does not say what was asked | A yes to sending a token also overrides On-device only | S to M | 14 | [S6](outside-services.md#s6-the-person-approved-this-address-is-not-modelled) |
| 29 | Why something was refused exists only as a sentence | None | M | 17 | [I3](interface.md#i3-why-something-happened-exists-only-as-a-sentence) |
| 30 | Facts from the server are copied into each screen | The assistants switch can save made-up privacy settings | S for privacy, M for the rest | 15 | [I4](interface.md#i4-server-facts-are-copied-into-each-screen-and-kept-in-step-by-hand) |
| 31 | Kinds of window are a set of flags | None | M | 35 | [I5](interface.md#i5-kinds-of-window-are-flags-and-a-floating-window-pretends-to-be-a-companion) |
| 32 | What is open is kept in several places | A meeting link does nothing after another meeting was chosen | S for meetings, M for the rest | 28 | [I7](interface.md#i7-what-is-open-is-not-one-thing) |
| 33 | The shell and the notes section are two clients and two styles | None now | M | 16 | [I8](interface.md#i8-the-shell-and-the-react-section-are-two-clients-and-two-design-systems) |
| 34 | A setting is known by its position on the page | None | M | 11 | [I9](interface.md#i9-a-setting-has-no-identity-it-is-its-position-in-rendered-html) |
| 35 | Mac control and Mercury each ask for a yes, and match the two by text | Closing a Chrome tab asks twice | M | 19 | [M3](mac.md#m3-consent-to-an-action-is-modelled-twice-and-rejoined-by-matching-strings) |
| 36 | Mac control came in as a whole app, with its own memory, history and permissions | What it remembers is in no Mercury list or export | L | 18 | [M4](mac.md#m4-hover-came-in-as-a-whole-app-not-as-mac-control) |
| 37 | Nothing decides once what an app, window or page is | Reading a page refuses Chromium and Firefox Nightly | M | 30 | [M5](mac.md#m5-nothing-owns-what-this-app-window-or-page-is) |
| 38 | A recording and its meeting note have no link | A leftover recording can make a second note | M | 11 | [M6](mac.md#m6-recording-and-meeting-note-are-two-records-with-no-link) |
| 39 | What kind of file something is gets decided again by each caller | None | M | 12 | [M7](mac.md#m7-what-kind-of-file-is-this-is-decided-again-by-each-caller) |
| 40 | The person's time zone has no single owner | "Today" and "overdue" differ between to-dos and tasks near midnight | S | 14 | [M8](mac.md#m8-the-persons-time-zone-has-no-single-owner) |

### Low

| # | What is missing | What it has caused | Fix | Places | Details |
| --- | --- | --- | --- | --- | --- |
| 41 | An imported skill is known by its path | A second department with the same skill name leaves a double | S | 5 | [N10](notes.md#n10-an-imported-skills-identity-is-its-path) |
| 42 | "Note", "memory", "brain", "workspace", "draft" and "tool" each name several things | None | S for names | 26 | [P5](people-and-folders.md#p5-note-memory-brain-workspace-each-name-different-things), [W12](agent-work.md#w12-names-that-mean-several-things) |
| 43 | A Mac control run gets its handle late | None | M | 10 | [M9](mac.md#m9-a-hover-run-has-no-cancel-handle-of-its-own) |
| 44 | A focused control is one string that is split again | None | S to M | 9 | [M10](mac.md#m10-a-focused-control-is-a-string-and-actions-without-a-control-get-a-stand-in) |
| 45 | An invoice's standing is read back from report text | None | S | 9 | [M11](mac.md#m11-an-invoices-standing-is-its-report-wording) |

## The faults it has already caused

### Privacy and permissions

| # | Fault | Where | Cause |
| --- | --- | --- | --- |
| F1 | A reply that read a note can stay readable after the note is locked, when the lock gives the note a new id | `crates/crew-core/src/agent_tools.rs:267-345` | [N1](notes.md#n1-a-notes-identity-is-not-stored) |
| F2 | The title of a locked note stays readable in tasks made by an assistant, an agent or Ask | `crates/workspace-core/src/vault.rs:1067-1076` | [N3](notes.md#n3-derived-text-does-not-record-which-notes-it-came-from) |
| F3 | Folder and tool permissions survive deleting the account | `crates/local-brain-server/src/crew/computer.rs:46-69,155` | [P1](people-and-folders.md#p1-an-account-is-identified-by-its-email-address) |
| F4 | An "always allow" rule also covers work handed over by another agent | `crates/crew-core/src/computer/allow.rs:16` | [W1](agent-work.md#w1-where-a-run-came-from-is-not-modelled) |
| F5 | Text typed but not saved in one vault appears in the next vault opened | `apps/desktop/src/mercury/kept.ts:3`, `apps/desktop/src/mercury/views/NotesStudio.tsx:77-80` | [I1](interface.md#i1-unsent-text-has-no-owner) |
| F6 | The assistants switch can save made-up privacy settings when it is pressed before the page has loaded | `apps/desktop/src/mercury/views/ConnectionsView.tsx:706-711` | [I4](interface.md#i4-server-facts-are-copied-into-each-screen-and-kept-in-step-by-hand) |
| F7 | A yes to sending a token also overrides On-device only, without saying so | `crates/local-brain-server/src/enterprise.rs:335-336` | [S6](outside-services.md#s6-the-person-approved-this-address-is-not-modelled) |
| F8 | A message to an outside agent is not in the record of actions | `crates/local-brain-server/src/crew/people.rs:384-398` | [S4](outside-services.md#s4-leaving-this-computer-and-the-record-of-it-are-not-one-operation) |
| F9 | Unsaved text of a locked note stays in memory after the page is left | `apps/desktop/src/mercury/views/NotesStudio.tsx:433` | [I2](interface.md#i2-the-opened-form-of-a-locked-note-is-a-second-note-held-beside-the-note) |
| F10 | A deleted account's address stays in old room proposals (only with several accounts) | `crates/crew-core/src/account_removal.rs:211-235` | [P1](people-and-folders.md#p1-an-account-is-identified-by-its-email-address) |

### Wrong or lost data

| # | Fault | Where | Cause |
| --- | --- | --- | --- |
| F11 | Turning meeting actions into tasks stops at a phrase such as "by friday", after saving some of them | `crates/local-brain-server/src/vault_routes.rs:404-413` | [M2](mac.md#m2-a-meeting-action-and-its-task-have-no-link-and-due-is-any-phrase) |
| F12 | A finished task never ticks its meeting action, and editing the task makes a double next time | `crates/workspace-core/src/alerts.rs:396`, `crates/workspace-core/src/insights.rs:106` | [N8](notes.md#n8-meeting-actions-and-summary-exist-twice) |
| F13 | Renaming a meeting makes its open tasks a second time | `crates/local-brain-server/src/vault_routes.rs:397-399` | [N2](notes.md#n2-a-title-is-used-as-the-reference-between-items) |
| F14 | A copy of an outside item that the person deleted comes back when the item changes | `crates/workspace-core/src/connectors.rs:567-594,705-723` | [N4](notes.md#n4-a-synced-copy-is-not-modelled-apart-from-a-note) |
| F15 | With a Finder copy of such a note, chance decides which of the two is updated or removed | `crates/workspace-core/src/connectors.rs:368-370` | [N4](notes.md#n4-a-synced-copy-is-not-modelled-apart-from-a-note) |
| F16 | A task loses the link to its note when the note is renamed | `crates/workspace-core/src/vault/notes.rs:142-146` | [N2](notes.md#n2-a-title-is-used-as-the-reference-between-items) |
| F17 | Two notes with one title lead to different notes in different screens | `crates/workspace-core/src/graph.rs:150-158,448-453` | [N2](notes.md#n2-a-title-is-used-as-the-reference-between-items) |
| F18 | A copy that was never saved changes id when it is moved or its original is renamed | `crates/workspace-core/src/vault.rs:1094-1096` | [N1](notes.md#n1-a-notes-identity-is-not-stored) |
| F19 | A note without an id changes id when a move has to rename it | `crates/workspace-core/src/vault/notes.rs:47-53` | [N1](notes.md#n1-a-notes-identity-is-not-stored) |
| F20 | A second department with the same skill name leaves a double skill | `crates/local-brain-server/src/enterprise.rs:662-673` | [N10](notes.md#n10-an-imported-skills-identity-is-its-path) |
| F21 | A leftover recording makes a second meeting note | `apps/desktop/src/mercury/recorder.ts:216` | [M6](mac.md#m6-recording-and-meeting-note-are-two-records-with-no-link) |
| F22 | "Today" and "overdue" ignore the chosen time zone in the notes half | `crates/workspace-core/src/alerts.rs:241`, `crates/workspace-core/src/insights.rs:70` | [M8](mac.md#m8-the-persons-time-zone-has-no-single-owner) |

### Wrong words, counts or refusals

| # | Fault | Where | Cause |
| --- | --- | --- | --- |
| F23 | Cloud models are listed under "On this computer", and "Local tools" is counted as a model | `apps/desktop/src/shell/model-picker.js:21,41` | [S1](outside-services.md#s1-a-model-is-a-string-not-a-thing-with-a-provider-a-name-and-a-place-where-it-runs) |
| F24 | Setup calls an Ollama cloud model or a remote server "on this computer" | `apps/desktop/src/shell/first-run.js:75-79` | [S1](outside-services.md#s1-a-model-is-a-string-not-a-thing-with-a-provider-a-name-and-a-place-where-it-runs) |
| F25 | A run on such a model is recorded as "Local model" | `crates/crew-core/src/model_run.rs:45` | [S1](outside-services.md#s1-a-model-is-a-string-not-a-thing-with-a-provider-a-name-and-a-place-where-it-runs) |
| F26 | The usage list puts cloud runs under "Your local model" | `apps/desktop/src/shell/rail.js:238` | [S1](outside-services.md#s1-a-model-is-a-string-not-a-thing-with-a-provider-a-name-and-a-place-where-it-runs) |
| F27 | A remote Ollama or LM Studio server is contacted by a check meant only for this computer | `crates/local-brain-server/src/llm.rs:54` | [S1](outside-services.md#s1-a-model-is-a-string-not-a-thing-with-a-provider-a-name-and-a-place-where-it-runs) |
| F28 | Rooms leave approved tool calls out of the decision count and keep refused ones | `apps/desktop/src/shell/rooms.js:17` | [W3](agent-work.md#w3-an-approval-is-not-a-thing) |
| F29 | "Synced from this Mac" also lists web links and online accounts | `apps/desktop/src/mercury/smart.ts:12` | [I6](interface.md#i6-display-labels-are-the-identity-of-kinds) |
| F30 | After choosing another meeting, the link to the first one does nothing | `apps/desktop/src/mercury/views/MeetingsView.tsx:276` | [I7](interface.md#i7-what-is-open-is-not-one-thing) |
| F31 | Locked notes lower the health score | `crates/workspace-core/src/graph.rs:446-464` | [N7](notes.md#n7-a-locked-note-is-a-normal-note-with-fake-fields) |
| F32 | Closing a Chrome tab asks twice | `crates/hover/src-rust/src/engine/chrome.rs:118` | [M3](mac.md#m3-consent-to-an-action-is-modelled-twice-and-rejoined-by-matching-strings) |
| F33 | Reading a page refuses Chromium and Firefox Nightly | `crates/hover/src-rust/native/desktop.m:478-483` | [M5](mac.md#m5-nothing-owns-what-this-app-window-or-page-is) |
| F34 | MCP servers added under Connections cannot be used by any agent | `crates/local-brain-server/src/routes_gateway.rs:71` | [S3](outside-services.md#s3-there-is-no-one-connection-to-an-outside-service) |

One more is a decision and not a fault: renaming or moving the vault folder makes Mercury forget its connectors, assistant sign-ins, approved addresses and the list of locked notes (`crates/workspace-core/src/state.rs:156-162`). It fails safe, because trust is tied to the place that was approved.

## In what order to fix the causes

The faults can each be fixed on their own, with a test that fails first. The causes are larger, change stored data, and are the owner's decision. A sensible order:

1. **A stored id for every note, and a record of what each text was made from** (1 to 4). It ends most of the privacy faults. It changes the notes folder, so every Mac that shares it must be updated first.
2. **One origin on each run, and a request for a yes as its own record** (6, 7, 8). It makes the safety rules easier to check.
3. **A model as provider, model and place** (9). Small steps, no data to move at first.
4. **One record per connection** (24, 25, 26, 27). Decide first which of the three "add an MCP server" lists stays.
5. **A permanent id for a person** (5). It matters once more than one person uses one database.
