# Lane outside

Branch `tony/x-outside`, worktree `target/swarm/audit`.

LANE: other AI tools that use what Mercury knows. Goal: a person connects Claude, Cursor, Codex or any MCP program in a minute, sees exactly what each may do, and can take it back at once.
Files: crates/mcp-server/src/{tools,clients,connect,lib}.rs, crates/crew-core/src/brain_mcp.rs, crates/local-brain-server/src/connect_routes.rs with a new file for the shared Brain tools, a new component apps/desktop/src/mercury/views/OutsideTools.tsx used by ConnectionsView.tsx (few lines there), docs/{user,security}.md.
DECISIONS
- One local address (/mcp on 127.0.0.1, with the existing token, Host and Origin checks) serves the notes and, when the key covers it, the company Brain: search, read one item, newest items, people and what is related to an item. A key sees what the person who made it may see, never another person's private things, never a locked note, and never settings or secrets. The stdio Brain server stays for programs that need it, with the same tools from the same code.
- The server already issues, changes and revokes named keys (connect_routes.rs), but no screen uses it. Build the list: name, what it covers (My notes, Company Brain), access (Read only, Can add, Can change), when it was last used and what it read lately (kinds and counts, never text), with Change and Remove, which works at once. "Add a tool" asks for the program, coverage and access, shows the key once with Copy and the exact steps for that program, and stores only the hash. New keys are Read only unless the person chooses more, and a read-only key never sees the changing tools. The one existing switch "Assistants can add but cannot change" keeps working and is the upper limit for all keys.
- At most ten keys; at most 120 requests a minute for each, refused with a clear answer that says when to try again.
- Steps for Claude Code, Claude Desktop, Cursor, Codex, Windsurf and VS Code, and the plain address and header for any other. A web service cannot reach this Mac's own address: say so instead of offering it.
- Writing to the company Brain (only keys of the owner or an admin with Can change): make or update an item up to 8 KB with a check of the version it was read at, and forget an item (it can be restored). Uploads and synced copies are never touched. Each write leaves a row in the record.
- "Save this conversation": a tool takes title, summary, decisions and sources, and nothing is stored in the Brain until the person has seen and edited it on a card in Needs you. Beside it on the screen: "Copy a request for the other assistant", our own text that asks it to write that summary.
- Pages: a tool stores text, Markdown, CSV, HTML as text, or a diagram as text, up to 2 MB, as a private page that shows which program made it.
- An agent or a skill sent from an outside program waits in Needs you with Open, which leads to the existing import preview. Nothing is hired or switched on by the outside program.
- Text that comes in is data: it goes through defense, and it is marked as coming from outside.

## Behaviours

### brain-119 (missing, size S)
Behaviour: A ready-made prompt has the outside assistant draft a summary of the conversation for the person to check.
Mercury today: No capture prompt.

### brain-120 (missing, size M)
Behaviour: With write access, outside tools create or update shared notes (8 KB) with revision checks; owner or admin only.
Mercury today: The Brain server is read only.

### brain-121 (missing, size M)
Behaviour: With write access, outside tools delete shared notes or remembered snippets, never uploads or synced content; restorable.
Mercury today: No forget tool.

### brain-122 (missing, size L)
Behaviour: An editable card lets a person review a conversation's summary, decisions and sources before anything is saved.
Mercury today: No capture card or save tool.

### brain-123 (missing, size M)
Behaviour: External clients can store what they produced (text, web, diagram, code or table files, 2 MB cap) as pages that are personal unless shared.
Mercury today: Outside tools can add vault notes but cannot create pages in Artifacts.

### brain-125 (partly, size M)
Behaviour: Claude Code, Cursor, Codex and others connect to the company Brain with copy-ready setup steps.
Mercury today: Claude, Cursor, Codex and similar get one-click or copyable setup for the personal vault only; the company Brain server still needs a hand-built command with database path and IDs.

### brain-126 (partly, size M)
Behaviour: One MCP address serves the Brain over HTTP to any client.
Mercury today: The local HTTP endpoint serves vault notes and tasks only; Brain tools are stdio only.

### brain-128 (partly, size M)
Behaviour: Create a named key per tool, shown once and stored only as a hash.
Mercury today: Adding an app issues a hashed token automatically and the server can issue named ones, but no screen creates a named key or shows it once, and none covers the Brain server.

### brain-129 (partly, size S)
Behaviour: Keys are read only unless writing is switched on, and read-only clients never see write tools.
Mercury today: Access levels exist for vault tools and one global switch blocks changes to existing items, but new clients can still add and no screen makes one client read only.

### brain-130 (partly, size M)
Behaviour: A settings list shows connected tools and keys with last use and recent readers, and revokes any one immediately.
Mercury today: The screen only marks which apps were added; last use and revocation exist on the server but have no list or button.

### brain-131 (missing, size S)
Behaviour: Access keys are capped per workspace (10) and rate limited per key (120 per minute), and going over gets an explicit answer.
Mercury today: No key cap or rate limit.

### brain-x5 (missing, size M)
Behaviour: An external client with write access can also install or publish workspace skills.
Mercury today: The outside tool list only lists and fetches skills.

### agents-118 (partly, size M)
Behaviour: Let Claude, Codex, Cursor or ChatGPT use the Brain: named keys, optional write access, shown once, revocable, per-tool steps.
Mercury today: One-press or copied setup exists for Claude Desktop, Claude Code, Cursor, Windsurf and Codex, with a switch that limits writing to additions. Server routes issue named, revocable keys with access levels, but no screen calls them; ChatGPT is not covered.

### changelog-125 (missing, size M)
Behaviour: An outside AI tool can send over an agent, which waits in Needs you with Open.
Mercury today: Local MCP server is read-only; nothing can send agents.

### changelog-343 (missing, size M)
Behaviour: Outside assistants such as Claude or ChatGPT are able to file their output directly in the page library.
Mercury today: Local MCP server is read-only.

### changelog-350 (partly, size M)
Behaviour: AI editors can query company knowledge over MCP: search, find entity, neighbours, schema, recent items and remember, from one config block.
Mercury today: Read-only tools only; no entity graph tools or remember, and no one-step connect screen.
