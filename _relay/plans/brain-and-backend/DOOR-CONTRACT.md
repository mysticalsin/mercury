# The door: one contract for the server, the rules and the screens

Tickets S3 and S4 of [SERVER.md](SERVER.md) are built by three builders at the same time: `door` (the server), `rules` (who may ask what) and `screens` (sign-in and the rest a person sees). This page is what they share. Whoever must leave it says so in the report.

## Words

- **Signed in:** the request carries a valid session. Browsers: the cookie `__Host-mercury` (`mercury_server` on `http://localhost`). Programs: `Authorization: Bearer <token>`.
- **Fresh:** this session proved who the person is less than ten minutes ago.
- **Owner:** the owner of the server, one person. What a person may do inside a workspace is checked by the workspace itself, as today. What belongs to the whole server (models, privacy, limits, app registrations, backups, people) is for the owner. More than one owner is not part of this version; `local-brain admin` on the server's console is the way back in.

## Pages

Files of the interface folder. They hold no private data, so another site may link to them.

| Address | File |
|---|---|
| `/` | `index.html`, the app |
| `/sign-in` | `sign-in.html` |
| `/join` | `join.html`. The secret stands after `#`. The page takes it out of the address bar at once and keeps it in memory only. The first owner's link is a join link too |
| `/signed-out.html`, `/closed.html` | as today |

## Refusals

Always `{"detail": "<one sentence for the person>"}`. Two of them carry more:

- **401 with `"signIn": true`:** nobody is signed in. The app remembers where the person was (in `sessionStorage`) and goes to `/sign-in`.
- **403 with `"proof": "<what is about to happen>"`:** the step needs a fresh sign-in. This is the same shape the Mac uses for Touch ID. On a server the app asks for the password, calls `POST /api/door/confirm` and repeats the request once.

A request with an `X-Session-Epoch` that is not the one of its session gets 410 with `X-Session-Ended: signed-out`, as today.

## Calls

Every call that changes something also needs `X-Mercury: local` and, from a browser, the server's own `Origin`.

| Call | Who | Body | Answer |
|---|---|---|---|
| `GET /healthz` | anyone, under any host name | | `ok` |
| `GET /api/server` | anyone | | `{"name","version","features":[],"owned":true}`. `owned` is false until the first owner has joined |
| `POST /api/door/link` | anyone | `{"code"}` | what a link is for, without using it up: `{"for":"owner"}` or `{"for":"person","address","name","workspaces":["Acme"]}` |
| `POST /api/door/join` | anyone | `{"code","address","name","password","device"}` (`address` only for the owner's link) | `{"person":{"address","name","owner"}}` and the cookie. Joining accepts the invitations the page has just named |
| `POST /api/door/sign-in` | anyone | `{"address","password","device"}` | the same |
| `POST /api/door/device` | anyone | `{"code","device","program"}` | the same. With `"program": true` there is no cookie and the answer holds `"token"` |
| `POST /api/door/sign-out` | signed in | `{}` | `{}`, the cookie is cleared |
| `POST /api/door/confirm` | signed in | `{"password"}` | `{}`. The session is fresh again. Wrong tries wait like a sign-in |
| `POST /api/door/password` | signed in, fresh | `{"password"}` | `{}`. New password. Every other session, unused link and code of this person ends, this session stays |
| `GET /api/door/devices` | signed in | | `[{"id","name","since","used","here"}]` |
| `POST /api/door/devices/{id}/end` | signed in | `{}` | `{}` |
| `POST /api/door/device-code` | signed in, fresh | `{}` | `{"code","until"}` |
| `POST /api/door/people/link` | the owner of the server; fresh. Whoever holds a link can sign in as that person, so no admin of a workspace makes one | `{"address","workspace"}` | `{"link","until"}` |
| `GET /api/door/people` | owner | | `[{"address","name","owner","joined","disabled","sessions"}]` |
| `POST /api/door/people/{off,on,sign-out}` | owner, fresh | `{"address"}` | `{}`. `sign-out` for the owner's own address ends every other session, unused link and key, and keeps this session and the password |

Times are milliseconds since 1970, as everywhere in Mercury.

## What the app learns

`GET /api/session` stays as it is and gets on a server:

- `"server": {"name", "owner": bool}`: this window talks to a server. `owner` is true for the owner of the server.
- `"local": {"id", "epoch", "port": null}`: `id` and `epoch` are the id of the session.
- `"capabilities"."desk": false`: nothing that needs this person's own computer is there. On a Mac `desk` is true. The screens leave out what needs the desk; they never guess from the address.

## Starting it

- Rust: `local_brain_server::door::run(flags: door::Flags)`, with `door::Flags` as `clap::Args`: `--data DIR`, `--public-url URL`, `--port N` (default: the port of the address, else 47300), `--host IP` (default 127.0.0.1; a container uses 0.0.0.0), `--ui-dir DIR`, `--inside URL` (can be repeated): where the company's own model runs inside the server's own network. Only the client of the models goes there: a connection, app, page or outside agent at that address is refused like any other inside address. Only the start of the server can name one; nothing typed in the app can. Both `local-brain server` and `mercury-desktop server` call it.
- When it listens it prints exactly one line on standard output: `{"address": "http://localhost:47300", "link": "http://localhost:47300/join#..."}`. `link` is `null` once there is an owner. The log goes to standard error and never holds a code, except the first owner's link on a real server, where the log is the only place to give it out.
- When it refuses to start it prints `{"refused": "<one sentence>"}` and ends with status 2.
- It ends on SIGTERM, and when standard input closes if it was started with `--with-parent` (so that the Mac app never leaves one behind).

## The rules

`local-brain-server/src/door/rules.rs`: one table, `RULES`, one line per path exactly as the routers write it. `read` is for GET and HEAD, `write` for everything else, `fresh` says that a write needs a fresh sign-in, `fresh_read` that a read does. Paths that are not in the table do not exist on a server. Operations under `/api/w/{wid}/action/{op}` that need a fresh sign-in are named in `FRESH_ACTIONS`.

The three downloads of a person's own things (`/api/exports/{key}`, `/api/w/{wid}/export`, `/api/export/noura`) are marked `fresh_read`. Without a fresh sign-in they answer 403 with `"proof": "export your data"`. A download is a link, which can't ask anybody anything, so a window first calls `POST /api/identity/check` (members, fresh, changes nothing): it gets the same refusal, asks for the password and only then follows the link.
