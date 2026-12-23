# Lane cards

Branch `tony/x-cards`, worktree `target/swarm/vault`.

LANE: approval cards and what a reply says. Goal: the person always knows exactly what will happen, what happened and what did not, with as few presses as possible and none that surprise.
Files: crates/crew-core/src/{agent_run.rs,module.rs,jobs.rs,apps.rs,attention.rs}, apps/desktop/src/shell/{decisions,conversation,activity,attention}.js with new small files for the tray and the app-call card.
DECISIONS
- The yes button is named for the action (Send, Post, Save draft, Create issue, Pay 120 EUR). The name comes from the tool's own kind, never from the model's words. Anything that moves money is a class of its own: it always asks, never gets a standing yes, and the button carries the amount and currency from the arguments that will be sent, or says that the amount is unknown.
- A connected-app call is shown the way it will arrive: an email with to, copy, subject and text, a post with its channel and text, an issue with its fields; the raw arguments stay one press away. What is shown is what is sent, byte for byte.
- Several waiting requests stack in one tray above the message box, with Decline all and Allow all (never for sending, paying or deleting). Identical requests from one agent become one row with a count, and one answer covers them.
- A message written while a request waits is held visibly, with "Decline and send now".
- After the answer the card folds into one line: what was done, where, when, with "Show what was sent"; a refusal or a stop says what was not done. Under a reply that left something undone the app adds its own line, written by code, not by the model.
- Values that look like secrets are masked on the card, and such a request can only be declined.
- "Allow in this chat" for connected apps is offered only for changes inside the app that are not sending, paying or deleting. It is listed in the chat's menu with a switch, ends when the agent has read outside content after it was given, and is never used by schedules or handed-over work. An approval card may also offer to stop asking for that one kind of change for this agent; it is listed in Privacy with the date and can be removed.
- Steps show how long they took and, when refused, why (the agent's level, a fixed limit, the person's no, nobody to ask), with a link to the permission. Before its first step on a longer request the agent's work shows one short line of what it is about to do, taken from its first plan step or tool, not invented.
- Status lines change at a readable pace. When a model may still be finishing after Stop, say so.
- Retry never repeats an outside action that already went out: it shows which ones did and leaves them out.

## Behaviours

### work-4 (partly, size M)
Behaviour: Money moves always ask, never gain a standing yes, and the yes names the action and amount.
Mercury today: Always asks (high risk), but no payment class; the button reads Allow once with no amount.

### work-5 (partly, size S)
Behaviour: The yes button is named for the action, such as send, post, save draft or create issue.
Mercury today: Tool calls show Allow once; only local saves and drafts get specific wording.

### work-6 (partly, size M)
Behaviour: Before a yes, an outgoing email or post is laid out the way its readers will get it: who receives it, the subject and the body.
Mercury today: Connected-app calls show raw tool arguments, not a formatted email or channel post.

### work-11 (partly, size S)
Behaviour: From a waiting card the person can type what they want done differently, and that replaces the proposal.
Mercury today: Offered for proposals and agent calls, not for local-tool calls; matches otherwise.

### work-15 (partly, size S)
Behaviour: When part of a request was held or skipped, the app itself writes a standard note below the answer saying which part.
Mercury today: The app adds its own line for declines and for a run that stopped after changing something; nothing for actions still held or apps not connected under a model reply.

### work-16 (partly, size S)
Behaviour: Once answered, a card shrinks to a short outcome with a control to view exactly what went out.
Mercury today: Turn shows result and receipt; no Sent line naming the recipient and account with a show-what-was-sent control.

### work-18 (missing, size M)
Behaviour: Several pending commands stack in one tray above the composer with decline all and allow all.
Mercury today: A run pauses on one call at a time and cards sit in the transcript; no tray or bulk answer.

### work-19 (partly, size S)
Behaviour: Identical repeated asks merge into one row marked with a count, and one answer covers all copies.
Mercury today: A newer identical request from the same schedule replaces the older card; there is no repeat count, and identical asks from other sources stay separate.

### work-20 (missing, size S)
Behaviour: A message sent while a command waits is held, with a button to decline everything and send it now.
Mercury today: No held-message notice or decline-and-send control; the new message queues independently of the waiting card.

### work-21 (partly, size M)
Behaviour: Changes to notes, memory or rooms from one request arrive as a single card listing every change.
Mercury today: Room changes are grouped; several memory or note saves from one turn are separate items.

### work-23 (partly, size S)
Behaviour: Outside-app actions are all logged, and a retry can never repeat one that already went out.
Mercury today: Actions are recorded and a lost call is not resent by itself, but Retry replays the whole request and can repeat an action already done; the person only gets a warning line.

### work-30 (missing, size S)
Behaviour: Chat-level command allowances are listed from the card and can be turned off.
Mercury today: Dialog shows permission and tools only; chat allowances cannot be listed or removed.

### work-32 (partly, size S)
Behaviour: Settings, Privacy lists every standing approval with where it holds and when given, each removable.
Mercury today: Lists allowed scripts and Just do it agents; no chat or room entries and no date given.

### work-41 (missing, size S)
Behaviour: A command containing something secret is shown with it hidden and can only be declined.
Mercury today: Secret files and stores are refused, but token-like text in arguments is shown and can be approved.

### work-42 (partly, size S)
Behaviour: Each request leaves a small marker in the conversation that later records whether it was approved or refused.
Mercury today: Card disappears after the decision; the outcome is in steps and receipt, not a dedicated line.

### agents-x1 (partly, size M)
Behaviour: An approval prompt offers to drop that particular kind of check for this agent from then on, while payments and unfamiliar recipients keep asking.
Mercury today: Only computer commands can be allowed for the chat or for one script; other kinds of request can be answered once only.

### agents-x2 (partly, size S)
Behaviour: The step list under a reply reports the duration of every step.
Mercury today: Steps show the clock time they happened, not how long each lasted.

### company-96 (partly, size M)
Behaviour: An agent email in chat appears as an editable card with recipients, subject and body, and sends on press.
Mercury today: Connected-app sends show raw arguments that cannot be edited before approval.

### changelog-10 (missing, size S)
Behaviour: Approving once is enough for exact repeats while the agent is still on that answer.
Mercury today: Each identical call asks again unless Allow in this chat applies.

### changelog-11 (missing, size S)
Behaviour: Several simultaneous requests for the same project script in one folder wait on a single card.
Mercury today: No merging of duplicate pending requests.

### changelog-17 (missing, size S)
Behaviour: Before its first step on a request, the lead agent writes one short acknowledging line in the person's own terms.
Mercury today: No instruction or event produces an early acknowledgement.

### changelog-48 (partly, size M)
Behaviour: A step the app refused opens to the reason: agent mode, fixed limit, the person's no, or nobody to ask.
Mercury today: Refusal reasons go to the model; steps do not reliably show why.

### changelog-49 (missing, size S)
Behaviour: If the agent stops after a mode refusal, the chat says so with a button to open Permission.
Mercury today: No Open Permission link.

### changelog-60 (partly, size S)
Behaviour: When a model vendor asks for account verification, the chat shows the vendor's steps as a notice, not as an agent reply.
Mercury today: Vendor errors show as errors, with no verification steps.

### changelog-109 (partly, size S)
Behaviour: An agent's status line changes at a readable pace even during fast work.
Mercury today: No throttle on status updates was found.

### changelog-116 (partly, size S)
Behaviour: Permissions already granted for the current chat are listed in that menu.
Mercury today: Shows mode and tools with a general note, not the actual allowed commands.

### changelog-126 (partly, size S)
Behaviour: Allow in this chat ends after reading company memory, a connected app, a web page or a download.
Mercury today: Ends on outside content, but coverage of memory reads and downloads not confirmed.

### changelog-130 (missing, size S)
Behaviour: When a model ignores a halt request, a notice warns that the subscription may still be working on it.
Mercury today: No such notice for model runs.

### changelog-150 (partly, size S)
Behaviour: When a background command ends, one chat note says finished, failed, stopped or timed out.
Mercury today: The command card updates; no separate note or notification.

### changelog-175 (partly, size M)
Behaviour: Videos, pictures, pages and files made by a reply show inline under it: video plays, picture shows, page previews.
Mercury today: Reply shows a named chip that opens a preview, not inline media.

### changelog-203 (partly, size S)
Behaviour: If a local reply fails to complete, the lead agent explains the reason.
Mercury today: The failure text shows in the failed turn; the lead agent does not explain it.

### changelog-274 (partly, size M)
Behaviour: As work proceeds, the conversation gains cards for checking mail and for linking services.
Mercury today: Email cards appear; no connect button offered mid-reply.
