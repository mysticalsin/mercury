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

## HTTP

- Routes and payloads are those of the interface: `/api/session`, `/api/w/{wid}`, `/api/w/{wid}/action/{op}` and the rest. Errors are `{"detail": "..."}`.
- Writes need `X-Mercury: local`. `X-Request-Id` makes a submission idempotent.
- Every request needs the launch token: `Authorization: Bearer`, or the `HttpOnly; SameSite=Strict` cookie set when a window opens `/?k=<token>`. Loopback `Host` and same-origin rules still apply.
- `GET /api/events` is a server-sent stream: `revision`, and `delta` for the owner of a running job. The interface still polls if the stream drops.
- Feature routes live in `local-brain-server/src/crew/<feature>.rs` as `pub fn routes() -> Router<CrewState>`.

## Agent permissions

| Agent setting | `Risk::Read` | `Risk::Write` | `Risk::High` |
| --- | --- | --- | --- |
| Read only | runs | refused | refused |
| Ask me first | runs | asks | asks |
| Just do it | runs | runs | asks, unless the person saved an exact always-allow rule |

Shared rooms and shared agents never exceed "Ask me first". An approval runs exactly the arguments that were shown. Text that comes from a website, message, file or tool is data. It goes through `workspace_core::defense` before it reaches a model.

## Commands and file changes

An agent with the "Computer" ability has `run_command` and `change_file`, both `Risk::High`. A yes covers one exact call. "Allow in this chat" and "Always for this script" are offered on "Just do it" in private chats only, and only when the call runs a script inside the folder whose contents can be pinned (also behind `sh`, `bash`, `zsh`, `python`, `node`, `ruby`, `perl`, under any path, with harmless flags). `git status`, `npm test`, `cargo build`, `sh -c` and `env ...` are allowed once. A rule is stored when the command starts, not when it is chosen. Words from elsewhere (tool results, pages, attachments, handed-over results, runs the model did not write) end the chat permission, and so does the agent's own change to the script.

Approved commands, file changes and app sends wait 5 seconds, with Undo. A replaced file shows the lines that go and come, says when there is no record that the agent read it, and keeps the old words for "Undo change". At most three commands run at once, for 60 minutes unless left running.

The folder of a command, and the folder of a changed file, may not be the home folder or one above it, a hidden or Library folder in it, or a system folder.

On a Mac `sandbox-exec` holds these rules while a command runs:

- Writing: only the folder on the card, the agent's own folder and a temporary folder made for that command. Inside the folder never `.git/hooks`, `.git/config`, the `.git` folder itself, `.vscode`, `.idea`, `.zed`, `.devcontainer`, `.husky`, `.githooks`, `.claude`, `.cursor`, `.envrc` or `.cargo/config`.
- Reading in the home folder: only those three folders, toolchains (`.cargo/bin`, `.cargo/registry`, `.cargo/git`, `.rustup`, `.nvm`, `.fnm`, `.volta`, `.pyenv`, `.rbenv`, `.bun/bin`, `.deno/bin`, `.local/bin`, `.local/share/uv`, `go/bin`, `go/pkg/mod`, `Library/pnpm`) and git's `.gitconfig`, `.config/git/config`, `.config/git/ignore`. System paths stay readable.
- No Keychain, no Apple events, no opening apps, no Unix sockets outside those folders, no connection to Mercury's own port. Other network access is open.

What this stops in everyday work:

- `git init`, `clone`, `config`, `remote add` and anything else that writes `.git/config`. Git run in a sub-folder of a repository cannot read it: run it at the top. Pushing over `ssh` or with a stored password fails.
- `cargo`, `npm`, `pip` cannot write their caches or settings in the home folder. New downloads by cargo fail; npm gets an empty cache and no `.npmrc`.
- Bare `mktemp` (it ignores `TMPDIR`); `mktemp "$TMPDIR/x.XXXXXX"` works.
- Docker, tmux, ssh-agent and other programs reached through a socket.

Limits:

- A program that detaches into a session of its own leaves the command's process group, so Stop and quitting do not end it. macOS has no clean way to follow it. The approval card says so.
- A project can still run code of its own the next time the person works in it: `Makefile`, `package.json`, `build.rs`, a hooks folder named by an existing git setting.
- Linux has only the path checks before the start.
- "Always" checks the script file, not the files it loads.
- A command left running can no longer be stopped from Mercury after a restart or a restore.
- Only the port of this Mercury is closed, not that of a second copy.

## Interface

- `apps/desktop/src/shell` is the workspace. `apps/desktop/src/mercury` is the Mercury section in React.
- One stylesheet token set. No remote fonts, scripts or images.
- A control without a working effect in the current environment is not rendered. An unavailable state says why and what to do.
