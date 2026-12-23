# Lane inbox

Not started when this was written. Base it on the newest `tony/integration`.

LANE: things in connected apps that need the person. Goal: one honest list, nothing noisy, nothing read that was not agreed.
Files: a new module crates/crew-core/src/inbox.rs, few lines in attention.rs, apps/desktop/src/shell/{attention,mail}.js with a new file inbox.js, docs/{user,security,outbound}.md.
DECISIONS
- Off until the person switches on "Look for things that need me" for a connected account (mail, chat, issues, calendar), on a page that says what is read (sender, subject, first lines, dates), how often, and where it is judged.
- At most one look an hour while the app runs, none while the Mac sleeps, plus "Check now" (once in two minutes, 30 a day). A stale list says since when.
- Rules find what is addressed to the person and has no answer: a question in a mail, a mention, an unanswered invitation, an assigned issue, a requested review. Newsletters, notices and copies are left out. The model on this Mac may sort what is left; a cloud model only if the person allowed it for this. The same thing found twice is one entry.
- A sender can be muted. Two dismissals offer to mute the sender, three the company's domain (never a public mail domain). Everything can be undone in one list.
- "Draft a reply" makes an ordinary mail card or message card in the same thread; only the person's press sends it.
- Text from outside is data and goes through defense. Entries hold a short excerpt and the link, never the whole mail, and disappear with the connection.
- Tests use a small server on this Mac; nothing real is contacted.

## Behaviours

### work-56 (partly, size L, needs outside service)
Behaviour: Outlook replies stay in the thread with quoted history, and reply-all lists everyone on the card.
Mercury today: An agent can call a connected mail app's reply endpoints through the general request tool; the card shows the raw request, not quoted history or the recipient list.

### work-94 (missing, size L, needs outside service)
Behaviour: Unread mail, chat mentions, assigned issues, calendar invites and CRM items from connected apps feed the list.
Mercury today: The dialog states messages in other apps do not show.

### work-95 (missing, size L, needs outside service)
Behaviour: Connected apps are checked hourly at no cost, with a switch to turn that off.
Mercury today: No app checking.

### work-96 (partly, size M)
Behaviour: Check now polls the apps, limited to once per two minutes and 30 a day, warning when stale.
Mercury today: Button only refreshes the local workspace; no app poll, limits or out-of-date warning.

### work-97 (missing, size L)
Behaviour: The lead agent judges what really needs the person, filters automated noise and merges duplicates.
Mercury today: Ordering is rule-based; nothing is judged, filtered or merged.

### work-106 (missing, size M, needs outside service)
Behaviour: An email sender can be muted; two dismissals mute a sender and three a company domain, undoably.
Mercury today: No mail is read, so no muting.

### work-107 (missing, size L, needs outside service)
Behaviour: Email and chat items offer a drafted reply to edit, redraft and send into the same thread.
Mercury today: No incoming messages or reply sending.

### changelog-21 (partly, size M, needs outside service)
Behaviour: Agents can read and search Gmail as well as prepare drafts, for example finding what someone wrote or what awaits a reply.
Mercury today: Works only after the person creates their own Google client; meetings and mail are not searchable from plain chat without that.

### changelog-23 (missing, size L, needs outside service)
Behaviour: Mail that needs the person appears in Needs you.
Mercury today: No inbox is read into Needs you.

### changelog-308 (partly, size L, needs outside service)
Behaviour: A ranked to-do list gathers decisions, cards, failed routines, mail, chat mentions and assigned tracker issues.
Mercury today: Decisions and local tasks only; no mail, mentions or issues from connected apps.

### changelog-333 (missing, size L, needs outside service)
Behaviour: A reply drafting button on mail and mentions composes in place from memory and tools, revises on comments, and only the Send press dispatches it.
Mercury today: No incoming items to draft replies for.

### changelog-339 (missing, size L, needs outside service)
Behaviour: Review requests, unanswered invites and open CRM, task and helpdesk items from connected apps appear in Needs you.
Mercury today: Connected apps do not feed Needs you.
