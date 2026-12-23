# Lane mail

Not started when this was written. Base it on the newest `tony/integration`.

LANE: mail an agent writes. Goal: the person reads the message as it will arrive, changes a word, presses Send, and knows for certain whether it went.
Files: crates/crew-core/src/mail.rs and a new module for the state of a sending, crates/app-directory (only what sending and looking up need), apps/desktop/src/shell/mail.js, docs/{user,security}.md.
DECISIONS
- An agent's mail is a card with account, to, copy, blind copy, subject and text, all of which can be edited. Send goes only from the person's own connected Gmail or Outlook account, through the app directory, after their press on that card, with exactly what is shown. "Save as draft there" puts it into that account's drafts, with a link. Without an account: Copy, and save as a file, as today. Nothing is ever sent by a schedule or by an agent alone, and there is no "send all".
- States that survive a restart: Sending, Sent (with a link where the service gives one), Not sent (why, Try again), Not certain (look in Sent first, then "It was sent" or "Send again"). One card can never be sent twice by pressing twice, by a restart or by a lost answer. Mercury sets its own message id, and "Check again" looks it up in Sent.
- A new version starts from the person's edits and closes the older card as replaced. What the person typed on a waiting card is what the agent sees next.
- Replies stay in the thread when the account gives its ids; reply to all lists everybody on the card.
- A connection that can only send says so.
- The row in the record is written before sending. The text of a mail is never written to a log.
- Tests use a small server on this Mac in place of Google and Microsoft; nothing real is contacted.

## Behaviours

### work-44 (partly, size M)
Behaviour: When an agent writes an email during a chat, it is held as a card showing addressees, subject and message.
Mercury today: Email cards come from the compose form, invoices or follow-ups. An agent's own draft tool saves a text file; a connected mail send shows only as a raw request card.

### work-45 (partly, size L)
Behaviour: Approving an email card sends it from the person’s own Gmail or Outlook account.
Mercury today: With Gmail or Outlook connected, an agent can send through a general request tool after a yes on a raw request card. The email draft card itself only saves a local file.

### work-46 (partly, size S)
Behaviour: A sending state shows while delivery runs, and pressing twice sends only once.
Mercury today: A connected-app send shows a short approved-and-waiting line with Undo and cannot be approved twice; no sending state on an email card.

### work-47 (partly, size M)
Behaviour: A failed send says why, sends nothing, and offers retry and send.
Mercury today: A failed app call gives its reason to the agent and the run, and a failed run has Retry; no card that states the failure and offers to send again.

### work-48 (partly, size M)
Behaviour: An unconfirmed send warns to check Sent, and holds until the person marks it sent or sends again.
Mercury today: A lost reply yields an unknown-outcome warning to check the app; nothing holds the item or offers marking it sent or sending again.

### work-49 (missing, size M, needs outside service)
Behaviour: With Outlook, Sent Items are checked automatically and by a check-again button, avoiding duplicate sends.
Mercury today: No mailbox lookup.

### work-50 (partly, size S)
Behaviour: Every field of a waiting email, including Bcc, can be edited on the card before it goes.
Mercury today: To, Cc, subject and body are editable; there is no Bcc.

### work-52 (partly, size M)
Behaviour: A rewritten draft starts from the person’s edits and closes the older one as replaced.
Mercury today: Only via manual Replace; asking the agent in chat or by voice does not replace the earlier card.

### work-54 (missing, size M, needs owner decision)
Behaviour: Send all sends every ready draft at once, leaving out ones that still need reading.
Mercury today: No bulk send.

### work-55 (partly, size L)
Behaviour: Agents can save an email into the Outlook or Gmail drafts folder, with a link to open it.
Mercury today: With Gmail or Outlook connected, draft creation is a listed write tool; no saved-draft row or link to open it, and local email cards cannot go there.

### work-x3 (missing, size S)
Behaviour: Changes typed on a waiting card are what the agent sees on its next turn.
Mercury today: Earlier turns are passed as the request and its result only; the edited draft text is not included.

### company-96 (partly, size M)
Behaviour: An agent email in chat appears as an editable card with recipients, subject and body, and sends on press.
Mercury today: Connected-app sends show raw arguments that cannot be edited before approval.

### changelog-22 (partly, size M, needs outside service)
Behaviour: Agents answer an email inside its own thread.
Mercury today: With its own connected mail app an agent can create a draft in a thread through the general request tools. There is no built-in thread view or quoting.

### changelog-24 (missing, size S)
Behaviour: A connection that can only send is labelled so, with Reconnect to grant reading and drafting.
Mercury today: No per-permission label or upgrade prompt.

### changelog-309 (partly, size L, needs outside service)
Behaviour: Drafts a reply where someone asked the person something; nothing sends until approved.
Mercury today: A mail draft can be made on request with approval before sending; nothing detects that someone asked the person something.
