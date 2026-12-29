# Contracts

## Layers

```
apps/desktop (UI)  ->  local-brain-server (HTTP, SSE, MCP)  ->  crew-core  ->  agent-engine, app-directory, workspace-core  ->  guard
apps/desktop/src-tauri  ->  local-brain-server, macos-bridge, voice
```

A lower crate never depends on a higher one. Every outbound request uses `guard::net`. Every secret uses `guard::secrets`.

## Store (`crew-core`)

- `Store::view` and `Store::edit` open one transaction for one member. Any error rolls everything back.
- `Entry` is one record. Read it through `text`, `int`, `has`, `strings`. JSON field names match the interface exactly.
- `Ctx::get/own/at/own_at/all/create/save/save_with_history/delete` are the only way to touch `entries`. A stale version is 409, a hidden item 404, a forbidden one 403, an impossible request 422.
- Long work never runs inside a transaction. Return `Next::Spawn`.
- Tables from migrations 001 to 014 never change shape. New tables use `Module::migrations` with a unique name.

## Modules

Each feature is one Rust module with a `pub static MODULE: Module` listed in `module::MODULES`. Names follow the behaviour's reference module, so cross-module calls are predictable:

```rust
// agents
pub fn available(ctx: &Ctx, id: &str) -> Result<Entry>;
pub fn lead(ctx: &Ctx) -> Result<Entry>;
pub fn stop_dependent(ctx: &Ctx, id: &str, reason: &str, room: bool, except_job: &str) -> Result<()>;
// skills
pub fn select(ctx: &Ctx, agent: &Entry, prompt: &str, skill: &str, model: &str) -> Result<(String, Value)>;
pub fn resolve(ctx: &Ctx, id: &str) -> Result<Value>;
pub fn validate(ctx: &Ctx, job: &Entry) -> Result<()>;
pub fn directed(text: &str, agent: &Entry) -> String;
// settings
pub fn personal(ctx: &Ctx) -> Result<Map<String, Value>>;
// jobs
pub fn step(job: &mut Entry, text: &str, tool: &str);
pub fn waiting(ctx: &Ctx, job: &mut Entry, kind: &str, title: &str) -> Result<()>;
pub fn finish(ctx: &Ctx, job: &mut Entry, status: &str, text: &str) -> Result<()>;
pub fn interrupt(ctx: &Ctx, job: &mut Entry, why: &str) -> Result<()>;
pub fn submit(ctx: &Ctx, send: Send, options: Submit) -> Result<Entry>;   // Submit { retry, schedule, child_of }
pub fn validate_job(ctx: &Ctx, job: &mut Entry) -> Result<Scope>;         // Scope { thread, room: Option<Entry>, agent, files }
// brain
pub fn permitted(ctx: &Ctx, item: &Entry, agent: &str, room: Option<&Entry>) -> Result<bool>;
pub fn search(ctx: &Ctx, query: &str, agent: &str, room: Option<&Entry>, limit: usize, folders: bool) -> Result<Vec<Value>>;
// worker
pub struct Worker;  impl Worker { pub fn new(store: Arc<Store>, models: Arc<dyn Models>) -> Arc<Self>; pub fn tick(&self, now: i64) -> Result<bool>; pub fn start(self: &Arc<Self>); pub fn stop(&self); }
```

## One search (`crew_core::retrieval`)

Every question about what a person knows goes through this module: Ask, the search field, `/search`, the agents' `search_brain` and `search_notes`, and the MCP tools. Do not build a second ranking.

```rust
/// Records of one workspace of theirs (`None`: all of them) and the files of their own notebook.
pub fn find(store: &Store, person: &str, workspace: Option<&str>, query: &str, limit: usize) -> Result<Answered>; // Answered { hits, meaning }
pub struct Hit { store, id, version, title, passage, start, end, stated_on, audience, origin, path, score }
```

- No hit means `NOT_FOUND` ("I did not find this."). `start` and `end` count characters of the source's text.
- To add a store or to search inside a run, make `Source`s and call `rank(sources, model, query, weights, typing, limit)`. `knowledge(ctx, agent, room, folders)` and `notes(vault, query)` make them. Drop what the reader may not use before `rank`: it ranks and counts all it is given. `notes` never reads a locked note, and reads files, so call it outside a transaction where you can.
- A run that quotes notes records their ids on the job, so that a later lock hides it.
- A run that reads a record of the Brain keeps it in the job's citations, whichever tool found it. Who may get the answer later is decided by them.
- A question of common words alone is good enough only in a heading, or in a search field.
- `Weights` are the person's settings `searchWords`, `searchMeaning`, `searchAge`, `searchOrigin`.
- `mark_unsourced(answer, count)` marks each sentence of a model that names none of the passages.

## HTTP

- Routes and payloads are those of the interface: `/api/session`, `/api/w/{wid}`, `/api/w/{wid}/action/{op}` and the rest. Errors are `{"detail": "..."}`.
- Writes need `X-Mercury: local`. `X-Request-Id` makes a submission idempotent.
- Every request needs the launch token: `Authorization: Bearer`, or the `HttpOnly; SameSite=Strict` cookie set when a window opens `/?k=<token>`. Loopback `Host` and same-origin rules still apply.
- All of that is the Mac's door, which only this computer may call. That holds for the Mac's door; the server's door (`local-brain server`, `local-brain-server/src/door/`) allows exactly the public host and its https address (`http` on `localhost` only), with a session in place of the launch token. Plain `serve` and `crew` still listen for this computer alone. On a server only its owner makes a link that sets a password, and only the owner changes where models run: that setting lives in `company/`. Behind an `https` proxy, `--visitor-header` names the header with the visitor's address; without it wrong sign-ins are counted for each account only.
- On a server a request passes, in this order: the host name, the table of rules (`door/rules.rs`; a path that is not in it does not exist), the session (cookie `__Host-mercury`, or `Authorization: Bearer` for programs), `Origin` and `X-Mercury` for a change, and a sign-in of the last ten minutes for a dangerous step. Then it goes to the inner app of its person: the same two routers as on the Mac, without the Mac's checks.
- One database, one worker. Opening it, the daily backup, clearing interrupted work and the guard for the command port happen once for the server; each person gets only a light state on the same store, and notes in `people/<accounts.instance>/notes`. Signing somebody in clears nothing.
- Every open stream of a server belongs to one session and ends with it.
- `GET /api/events` is a server-sent stream: `revision`, and `delta` for the owner of a running job. The interface still polls if the stream drops.
- Feature routes live in `local-brain-server/src/crew/<feature>.rs` as `pub fn routes() -> Router<CrewState>`.

## Agent permissions

| Agent setting | `Risk::Read` | `Risk::Write` | `Risk::High` |
| --- | --- | --- | --- |
| Read only | runs | refused | refused |
| Ask me first | runs | asks | asks |
| Just do it | runs | runs | asks, unless the person saved an exact always-allow rule |

Shared rooms and shared agents never exceed "Ask me first". An approval runs exactly the arguments that were shown. Text that comes from a website, message, file or tool is data. It goes through `workspace_core::defense` before it reaches a model.

## File changes

An agent with the "Computer" ability (shown as "Change files on this Mac") has `change_file`, `Risk::High`, off by default. It asks before every change, waits 5 seconds with Undo, shows the lines that go and come, says when there is no record that the agent read the file, and keeps the old words for "Undo change". The row about a change is saved as `writing` before the file is touched and settled at the next tick if it was cut off. If the change cannot be recorded, the file is put back. Old copies are mode 0600 and swept once an hour when no change needs them or the change is older than the record is kept.

- The parent folder is opened once, one part at a time, without following a link. The file is created, written and renamed relative to that open folder. A replaced file is swapped by name, never written into, so a hard link keeps the old words.
- Refused: links and files with a second name; hidden files and folders (except `.gitignore`, `.dockerignore`, `.editorconfig`, `.env.example`), so all of `.git`; `commondir`; `LaunchAgents` and `LaunchDaemons`; editor project files; `bunfig.toml`, `lefthook.yml`, `sitecustomize.py`, `usercustomize.py`, `*.pth`; password stores, Mercury's data and the notes folder; files directly in the home folder, in its hidden or Library folders, or in system folders.
- Not refused: files that run when the person runs them (`Makefile`, `package.json`, a script). Read the card.

## Commands (built, switched off)

`run_command` is not in this version. `Config::commands` is false in everything that ships, and only tests set it: no setting, request, import, policy or environment variable reaches it. With it off, no agent is offered the tool, a stored approval, chat permission, "always" rule or waiting run for it is refused in plain words, and no process starts.

With the switch on (tests only): a yes covers one exact call; "Allow in this chat" and "Always for this script" need a pinned script inside the folder, on "Just do it" in private chats; approvals wait 5 seconds; at most three commands run, for 60 minutes unless left running; `sandbox-exec` limits writes to the card's folder, the agent's folder and a temporary folder, limits reads in the home folder to those and the toolchains, and closes the Keychain, Apple events, outside Unix sockets and Mercury's own port.

Before it may be switched on, all of this must be true:

1. Commands run in a separate helper that has none of Mercury's Mac permissions (Accessibility, Screen Recording, Full Disk Access, automation), so a command cannot click Mercury's own cards.
2. The helper's sandbox denies by default, `mach-lookup` included, so system services (cfprefsd, pasteboard, launchd, Shortcuts) are unreachable unless named.
3. No writing preferences, no reading or writing the pasteboard, no creating jobs, no HID events.
4. No way to leave code that runs later: `.git/commondir`, a folder built elsewhere and moved into the project, and hooks folders named by an existing setting are covered.
5. No writing through a hard link into a file outside the allowed folders.
6. An interpreter flag written with `+` never hides which file runs (`given` in `look.rs`: refused now, keep the test).
7. A program that detaches is ended by Stop and by quitting, or cannot detach.
8. An independent review of the helper, on a Mac, passes.

## Interface

- `apps/desktop/src/shell` is the workspace. `apps/desktop/src/mercury` is the Mercury section in React.
- One stylesheet token set. No remote fonts, scripts or images.
- A control without a working effect in the current environment is not rendered. An unavailable state says why and what to do.
