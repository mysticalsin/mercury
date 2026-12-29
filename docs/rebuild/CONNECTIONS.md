# Connections: apps and MCP servers

Code: `crates/app-directory` (vendors, sign-in, calls), `crates/crew-core/src/apps.rs` (who may use what), `local-brain-server/src/crew/apps.rs` (HTTP), `apps/desktop/src/shell/directory.js` (screens).

## Screens (Settings, Connections)

| Screen | Shows |
|---|---|
| Apps list | On-device only notice, my connections, add my own server or program, the directory with search |
| App page | Each way to connect, what it needs, the fields, where to get them |
| Connection page | State, tool switches, which agents may use it, check, sign in again, disconnect |

States: **Waiting for sign-in** (open the page again, or cancel), **Connected**, **Needs sign in**, **Can’t reach** (retry), and a plain error beside the action that failed.

## Who may use a connection

- It belongs to the person who made it. Every route and call names that owner. Anyone else gets "not found".
- An agent gets its tools only when the owner switched the app on for that agent. Nothing is on by default.
- Only the owner’s own agent, in the owner’s own private chat or schedule. Never in a room, never for another member.
- On-device only: nothing outside this computer is contacted, and local programs do not run, because a program can reach the internet.

## Approval

The table in CONTRACTS.md. A tool is treated as **high** (asks, even with Just do it; refused when Read only) when it is new or changed since the owner reviewed the list, or has no description. Only apps from the directory are believed when they call a tool read-only. A tool of a server or program the person added themselves counts as **write** at least, because any server could call a deleting tool read-only. An approval names app, tool and arguments, and is bound to the tool’s definition: if it changes, or the connection is replaced, moved or signed in again, Mercury asks again. Right before every call Mercury checks the connection, the owner, the agent switch and tool switch, and reads the tool list again.

## Where things live

| What | Where |
|---|---|
| Tokens and keys | `guard::secrets` (Keychain, else encrypted with this computer’s key) |
| Connections | `<state folder>/.rain/connections/`, mode 0600, no secrets |
| Agent and tool switches, reviewed definitions | `<state folder>/.rain/connection-access.json` |

Each program runs in a process group of its own, which ends on disconnect, on exit and when On-device only is turned on. Disconnect cancels calls in progress, asks the vendor to revoke, then deletes all three. Removing the account disconnects everything.

## Routes

`Body` fields are exact. Errors are `{"detail"}`. All need the launch token; writes need `X-Mercury: local`.

| Route | Body | Answer |
|---|---|---|
| `GET /api/apps?q=` | | `{apps, onDeviceOnly}` |
| `GET /api/connections` | | `{connections, pending, damaged, onDeviceOnly}` |
| `POST /api/connections` | `app, method, values` | `{connection}` or `{signIn: {id, url}}` |
| `POST /api/connections/server` | `name, url, token?` | the same |
| `POST /api/connections/program` | `name, program, args?, env?` | `{connection}` |
| `POST /api/sign-ins/{id}/finish` | `{}` | waits for the browser, `{connection}` |
| `POST /api/sign-ins/{id}/cancel` | `{}` | `{}` |
| `GET /api/connections/{id}` | | `{connection, tools, agents, problem}` (reads the tool list) |
| `POST /api/connections/{id}/reconnect` | `values?` | as connect |
| `POST /api/connections/{id}/check` | `{}` | `{connection}` |
| `POST /api/connections/{id}/tools` | `name, on, pin?` | as detail; `on: true` needs the `pin` shown and accepts that definition, else 409 |
| `POST /api/connections/{id}/agents` | `workspace, agent, allowed` | as detail |
| `POST /api/connections/{id}/disconnect` | `{}` | `{revoked, manage}` |
