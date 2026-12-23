# Lane apps

Not started when this was written. Base it on the newest `tony/integration`.

LANE: connected apps and own servers. Goal: one clear list of connections, each agent only as far as the person said, and nothing half connected.
Files: crates/app-directory/src/*.rs and data/apps.json, crates/crew-core/src/apps.rs, crates/local-brain-server/src/{custom_mcp.rs,routes_gateway.rs}, crates/workspace-core/src/connectors*, apps/desktop/src/shell/{connections,directory,apps}.js, a few lines in ConnectionsView.tsx, docs/{user,security}.md.
DECISIONS
- F34 of docs/rebuild/ontology/README.md first: MCP servers added under Mind, Connections cannot be used by any agent. Make them usable through the same list, the same cards and the same record as the others, without a second path.
- Several accounts of one app: one is the default (the oldest, until the person chooses), agents use it unless another is named, and the next oldest takes over when it is removed.
- Broken connections come first, with Reconnect. A connection that can only send says so and offers to add reading.
- For each agent and app the person sets: Not allowed, Read, Create and change, Send, Everything. It is enforced in Rust when tools are offered and again when one is called. Reading runs; creating, changing and sending follow the agent's permission as today; deleting and paying always ask. A tool whose kind is unknown counts as the highest kind. Agents that have an app switched on today keep exactly what they can do now.
- "Do not ask again for deleting" is left out on purpose: say so in your report.
- An own server can take a key under a header name the person gives, and an OAuth client ID; both live in the Keychain. Tools a server does not describe are left out of scheduled runs.
- Copies of outside documents: the ones that failed are listed with the reason and Retry for each. A first copy that is not complete after a day says so and starts again.
- A disconnected source stays in the list with the number of copies kept; its copies can be chosen and moved to the trash together.
- Directory entries: Grafana with address and service token, Recharge with a token, Expensify and Telegram with their reading requests marked as reading. Check each against what the entry already says; do not guess endpoints, and leave out what you cannot prove from the code or the entry's own documentation link.
- Canvas widgets for sources, newest files and the record of actions; none that needs an outside account.

## Behaviours

### brain-91 (partly, size S)
Behaviour: One account is the default agents use unless another is named, and the next oldest takes over if it is removed.
Mercury today: Accounts are told apart by label only; no default account.

### brain-93 (partly, size S)
Behaviour: Broken app connections rise to the top of the list with a way to sign in again.
Mercury today: Connections keep their order; broken ones are not raised to the top.

### brain-94 (partly, size M)
Behaviour: For each agent, set how far it may go in each app, from not allowed through read, create or send, to anything.
Mercury today: Access is one on/off switch per agent; level comes from the agent's overall permission and per-tool switches.

### brain-97 (missing, size M)
Behaviour: When approving a deletion, the person may stop further delete prompts for that app inside the same conversation or room.
Mercury today: High-risk calls ask every time; no per-chat remembered yes.

### brain-102 (partly, size S)
Behaviour: A custom server can be given a key as a request header; the key is kept encrypted and agents never see it.
Mercury today: Only a bearer token field; no choice of key header.

### brain-103 (missing, size S)
Behaviour: An advanced field takes an OAuth client ID issued by the server's team.
Mercury today: The add-server form has no client ID field.

### brain-109 (partly, size S)
Behaviour: Schedules skip tools the server does not describe.
Mercury today: Such tools require approval rather than being left out of scheduled runs.

### brain-60 (missing, size M)
Behaviour: A sync that finishes with some documents left out says how many and lets each be retried.
Mercury today: No per-document failed list or retry for account copies.

### brain-61 (partly, size S)
Behaviour: If the initial copy of an app is still incomplete a day later, it is shown as failed and tried again without help.
Mercury today: Failed syncs show their reason and are retried with growing waits, but nothing tracks a first copy that is still incomplete after a day.

### brain-63 (missing, size M)
Behaviour: A disconnected source stays listed with its kept count, and records can be selected and bulk deleted.
Mercury today: Disconnecting from the screen removes all copies, so no disconnected source stays listed with a count, and there is no bulk selection of its records.

### company-21 (partly, size S)
Behaviour: Expensify: API credentials, team; reads policies, approval modes, categories and cards without asking; no reports; not copied.
Mercury today: Form-based connection gets no read tool, so every read asks first as a high-risk change.

### company-34 (partly, size S)
Behaviour: Grafana: instance address and service token, team; reads dashboards, alerts, sources and notes, adds notes; not copied.
Mercury today: Only Grafana cloud browser sign-in; no address plus service token for a self-hosted instance.

### company-60 (partly, size S)
Behaviour: Recharge: API token, team; reads subscriptions and charges, adds or updates customers; not copied.
Mercury today: Only the early-adopter sign-in; no API token method for ordinary stores.

### company-70 (partly, size S)
Behaviour: Telegram: bot token, team; sends as the bot after asking, reads chat details and messages sent to the bot; not copied.
Mercury today: Reading the bot inbox is not on the read list, so it asks first as a high-risk change.

### company-90 (partly, size S)
Behaviour: Disconnecting leaves earlier synced documents in place until the person deletes them; the source is marked disconnected and shows how many records it has.
Mercury today: Copies from Mind, Connections are moved to the trash on disconnect (the server can keep them, the screen never asks it to), and no disconnected source with a count stays. Directory apps copy nothing.

### company-91 (missing, size L)
Behaviour: The member who connected a document app chooses whether its synced documents are for the workspace or only them.
Mercury today: Mind, Connections copies Notion and Drive documents into the local notes folder, but nobody can set who sees them; Confluence, Dropbox and Coda are not copied at all.

### changelog-24 (missing, size S)
Behaviour: A connection that can only send is labelled so, with Reconnect to grant reading and drafting.
Mercury today: No per-permission label or upgrade prompt.

### work-115 (missing, size L)
Behaviour: Extra widgets exist for sources, documents, the agent log and connected apps such as billing or issue trackers.
Mercury today: Only seven built-in widgets.
