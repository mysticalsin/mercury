# The backend you can host

Goal: the same Mercury that runs on one Mac also runs on a server, so that several people, a phone and other computers can use one company workspace, and agents keep working while every Mac is off.

Three independent designs were made for this and compared. They agree on almost everything. This page is the result. Line numbers in the research were taken at commit `cc1bae3`; check them before you edit.

## In one picture

```
        your Mac (as today)                              the server (new)
  +--------------------------------+            +--------------------------------------+
  | Mercury.app                    |            | local-brain server --data /data      |
  |  window -> 127.0.0.1           |            |  the door: address, sign-in, rules   |
  |  the program, one person       |   HTTPS    |  one inner app per signed-in person  |
  |  notes, meetings, agents       +----------->+  one worker: agents, schedules       |
  |  company window, "Send to"     |            |  one database file, notes folders    |
  +--------------------------------+            +--------------------------------------+
                                                     ^               ^            ^
                                              a colleague's     your phone's   Claude, Cursor
                                              browser           browser        with a personal key
```

It is **one program with two doors**, not a second backend. The Mac door lets in the one person at this computer. The server door asks who you are, looks up what you may do, and then hands the request to the same code.

## What stays true

1. Nobody needs a server. The Mac app keeps working alone, with no account.
2. A workspace has exactly one home: this Mac or the server. Two copies are never mixed.
3. The server can never touch the machine it runs on for a member: no programs, no commands, no folders, no screen, no microphone, no addresses inside its own network.
4. One company, one server. No shared server for several companies.
5. Whoever runs the machine can read what is on it, except locked notes. The product says so.
6. No telemetry. Nothing leaves the server except calls to the chosen AI model, to apps that people connected, and backups the owner asked for.
7. The code goes to GitHub `mysticalsin/mercury` and nowhere else.

## Why it is not a rewrite

- Workspaces, members, roles, invitations, private items, shared rooms and approvals already exist and are checked in Rust (`crew-core/src/workspaces.rs`, `store.rs`, `allow.rs`).
- Tried on this Mac: two running copies with different people on one database already behave as two people. One invited the other, and each saw only their own private chat.
- The server part already builds on Linux in the project's own checks (`.github/workflows/ci.yml`).

What is missing: the door, telling "the person at this computer" apart from "the person who asks", one notes folder per person, and switching off everything that touches the machine.

## The design

### Start

`local-brain server --data /data --public-url https://mercury.example.com`

It refuses to start, with one plain sentence each, when:
- the address is not `https` (plain `http` is allowed only for `localhost`, for trying it out),
- `/data` is missing, not writable, on a network share, or on the container's own throw-away disk,
- `MERCURY_SECRET_KEY` is missing or too short,
- it runs as root in a container, or agent commands are switched on,
- another copy already holds the data folder.

`serve` and `crew` refuse any host that is not this computer. Today `serve --host 0.0.0.0` listens for everybody (`main.rs`, near line 791).

### Folders

```
/data
  workspace.sqlite     accounts, workspaces, chats, jobs, company knowledge, files, sessions
  company/             model providers, privacy setting, limits, company secrets (sealed)
  people/<id>/notes/   one notes folder per person, plain Markdown, same shape as on the Mac
  state/               search indexes, can be rebuilt
  backups/             encrypted archives
```

`<id>` is the stable `accounts.instance`, never the e-mail address. SQLite stays: one writer is enough for a company of tens of people. What would change this: more than one running copy is needed, or the measured wait for a write goes over a quarter of a second in normal use (measured in S13).

### Two questions replace one name

Today `Config.user` means both "the owner of this Mac" and "the only person". It becomes:

```rust
pub enum Host {
    /// A person's own computer. That person may touch this machine.
    Desk { person: String, notebook: Option<Notebook> },
    /// A server for one company. Nobody may touch the machine.
    Shared { homes: Homes },
}
config.at_desk(actor)      // may this person touch the machine Mercury runs on?
config.notes_of(actor)     // which notes folder belongs to this person?
config.settings_root()     // where model providers and the privacy setting live
```

Every place that compares with `config.user` gets the question it really means: `agent_tools.rs`, `apps.rs`, `local_tools.rs`, `folder_io.rs`, `folder_sync.rs`, `browsing.rs`, `browser_tools`, `model_run.rs`, `jobs.rs`, `web.rs`, `outside.rs`, `computer/{mod,allow,look}.rs`.

### The door

For each request, in this order:

1. The host name must be the public one.
2. The route must be in the list of rules. Not in the list: 404. This makes a new feature closed until somebody decides about it.
3. The rule says who may ask: `Anyone`, `Member`, `Admin`, `Owner` or `Never`.
4. The person is found from the session: a cookie for browsers, a key for the Mac app and AI tools. No person: 401.
5. A change also needs the right `Origin` and the existing `X-Mercury` header.
6. Dangerous changes (invite, role, remove a person, export, delete, keys, restore) need a sign-in that is less than ten minutes old.
7. The request goes to this person's inner app: the same two routers as today, built once per person and kept.

The rules are one table in one file. The door registers exactly those paths, so the web framework does the matching. A test reads every `.route("` in the sources and fails when one is missing from the table.

### People and sessions

- **First owner:** the server prints a one-time link in its log. It works for one hour. Without it nobody can claim the server. There is no default password.
- **Others:** an admin presses Invite, copies a one-time link (7 days) and sends it in any way they like. The person opens it, presses Join and chooses a password of 12 characters or more. No mail server is needed.
- **Another device:** sign in with the password, or confirm a short code on a device that is signed in.
- **Passwords:** PBKDF2 with SHA-256, 600,000 rounds, own salt, with `ring`, which is already there. The way of hashing is stored with it, so it can be replaced later.
- **Sessions:** 256 random bits, only the hash is stored. Browser cookie `__Host-mercury`, `Secure`, `HttpOnly`, `SameSite=Strict`. On `http://localhost` the name has no prefix and no `Secure`, because Safari refuses it there. Ends after 14 days without use and after 90 days in any case.
- **Guessing:** growing waits per account and per address, the same answer for an unknown person and a wrong password. The address a proxy reports is believed only when a proxy is configured.
- **Lost password:** an admin makes a new link. **Lost owner:** `local-brain admin link <e-mail>` on the server's console.
- **Company sign-in** (Microsoft, Google) is ticket S14.

### Agents on the server

- One worker runs the jobs of everybody. A job acts only for the person who asked, with that person's notes and that person's connected apps. This is how `Ctx` already works for a job's owner.
- Schedules run at their time with every Mac off. A step that needs a yes waits for its owner, on any device.
- After a restart nothing repeats by itself: running work is marked for review, a send with an unknown end stays "Not certain". This is how it works on the Mac.
- Words written by another person count as outside words. A run that has read them gets no "always allow", its memories wait for review, and a send shows the exact message.
- The company's model keys are used, set by an admin, with a limit per person and for the company, and one switch that stops all agents.

### What is on the Mac only

The screen, the pointer, the notch, the dock, quick ask, talking, recording, speech recognition, Apple Notes, Messages and Reminders, folders of this Mac, own programs, plans of Claude Code or Codex, the agents' browser. On the server these controls are not shown, and their routes answer 404.

### Backups

- Every night one encrypted archive: the database, all notes folders, settings. The key is shown once at setup.
- Kept: 7 days, 4 weeks. The owner's Mac can fetch the newest one each night (ticket C3), so there is a copy in a second place without another account.
- Every week the server restores its newest archive into an empty folder, opens it and counts. The result is on the status page. A backup counts as good only after that.
- A person who was deleted stays deleted after a restore: a small list of deletions is applied before the server opens.

### What could go wrong, and the answer

| Danger | Answer |
| --- | --- |
| A stranger claims a new server | Only the one-time link from the log makes the first owner |
| Somebody guesses passwords | Long passwords, growing waits, sign-ins are in the record |
| A stolen laptop | List of devices with Sign out. It ends the session at once, also an open page |
| A member reads another person's items | Every read goes through one check. A test calls every route with the ids of somebody else |
| A member makes the server run something | No route, no setting and no tool for it. A test checks that the server never starts a program |
| A member makes the server call its own network | Addresses inside a network are refused for everything a member can type |
| Hidden instructions in a shared page steer an agent | Outside words are marked, never get an "always allow", and a send still asks. The text check can miss things, so the question stays |
| The disk is stolen | The key for secrets is not on the disk, locked notes stay locked, the host's disk encryption is on. The rest can be read, and the guide says so |
| Costs run away | Limits per person and company, runs at the same time, one stop switch |
| The disk is full, the certificate ends, a loop of crashes | A status page in plain words, uploads stop before the disk is full, one optional web address that gets a line when a check fails |

### Not in this version

No second database system, no queue service, no several companies on one server, no mail server, no public sign-up, no billing, no sound or speech recognition on the server, no way for an admin to read somebody's private chats in the app.

## Tickets

Size: S about half a day of one person, M one to two days, L three to five. An agent needs less time, see the table in [README.md](README.md). Every ticket starts with tests that fail, and ends with the old Mac tests still green.

### S1 Tell "at this computer" apart from "this person" (M)
- **Do:** `Host` with `at_desk`, `notes_of`, `settings_root` as above. The Mac behaves exactly as before.
- **Files:** `crew-core/src/{store,agent_tools,apps,local_tools,folder_io,folder_sync,browsing,browser_tools,model_run,jobs,web,outside,todos,attention}.rs`, `crew-core/src/computer/*`, `local-brain-server/src/crew/{mod,launch}.rs`.
- **Tests:** all present tests unchanged. New: with `Shared` and two people nobody gets a tool that touches the machine; each finds only their own notes; a job reads the notes of its owner; `git grep "config.user"` finds nothing outside `store.rs`.
- **Needs:** nothing. **Lane:** `host`.

### S2 Accounts, passwords, sessions, one-time links (M)
- **Do:** a module `crew-core/src/sign_in.rs` with its own named migration: `credentials`, `sessions`, `join_codes`, `server_settings`. Command line: `local-brain admin owner|link|people|disable|sign-out-all --data DIR`.
- **Tests:** right and wrong password take about the same time; a code works once and ends in time; ended and removed sessions are refused; growing waits with a clock the test controls; nothing readable is stored; a database from today opens without loss; an account that was removed and made again inherits nothing.
- **Needs:** nothing. **Lane:** `accounts`.

### S3 The door, with two people in two browsers (L)
- **Do:** `local-brain server`, a new folder `local-brain-server/src/door/` with `mod.rs`, `accounts.rs`, `members.rs`, `rules.rs`, `checks.rs`; pages for first owner, join, sign in; one inner app per person with a limit on how many are kept open; `/api/server` (version, features, no private data), `/healthz`.
- **Shell:** `apps/desktop/src/shell/sign-in.js`, sign out, Devices. Mac-only controls are left out by what `/api/session` says is possible, not by guessing.
- **Try it:** owner in one window, a second person in a private window: invite, join, one shared room, two private chats that stay private.
- **Tests:** over HTTP with two cookies: nothing without sign-in, wrong host and wrong origin refused, a removed session ends an open event stream within 15 seconds, private items of the other person never appear in any answer.
- **Needs:** S1, S2. **Lane:** `door`.

### S4 Every route has a rule, and the attack tests (M)
- **Do:** the table of rules for all of today's routes (227 paths in the server's sources on 23 December 2026, some of them only in tests). A process-wide floor in `guard/src/policy.rs` set once at start: no programs, no commands, no folders, no Hover, no speech, no addresses inside a network, no plan programs. Company settings only for admins.
- **Tests:** a route without a rule fails the build; one refusal test per line of the floor; `tests/isolation.rs` calls every member route as a stranger, as a member with somebody else's ids, as admin and as owner, and prints who may do what.
- **Needs:** S3. **Lane:** `door`.

### S5 A second brain for each person on the server (L)
- **Do:** one notes folder, index and clock per person, opened when needed; the agents of a person read that person's notes; meetings, tasks, search, graph and Ask work the same as on the Mac. The company Brain stays what it is: shared items with review.
- **Files:** `door/{layout,members}.rs`, `local-brain-server/src/{lib,background,vault_routes,note_routes,agent}.rs`, `crew-core/src/{agent_tools,actions}.rs`.
- **Tests:** another person's note, picture, search result and citation answer 404; a locked note stays locked; all browsers closed, a schedule runs and names a note as its source; a restart keeps it going.
- **Needs:** S3, S4, B2 of [BRAIN.md](BRAIN.md). **Lane:** `server-brain`.

### S6 Company models, privacy, limits and work with every Mac off (M)
- **Do:** admins add model keys once, choose whether text may leave the server, and set limits: runs at once, runs per day, tokens per month, for each person and all together. A page shows what was used. Schedules use the person's own time zone. One switch stops all agents.
- **Tests:** a member cannot open or change it; with "nothing leaves the server" a cloud model is refused for everybody; a limit stops a run with its reason; no silent change of model; no client connected and a schedule still runs.
- **Needs:** S4. **Lane:** `server-brain`.

### S7 Quiet events, devices, leaving (M)
- **Do:** `store.rs` says which workspace a write touched; a window reloads only when something it shows has changed; the list of devices; disabling a person ends sessions, stops work and schedules, disconnects their apps, and starts the time after which private items are deleted.
- **Tests:** a change in one workspace does not wake the other; events reach members only; disabling stops a running job; 20 people and a few thousand records with measured times.
- **Needs:** S3. **Lane:** `server-brain`.

### S8 Connected apps on the server (M)
- **Do:** one return address `https://.../api/oauth/return` for app sign-ins, tied to the person and to one attempt, ten minutes; pasted keys as today; apps that insist on an address of this computer are shown as "on a Mac only".
- **Tests:** against a small server of our own that plays the vendor: repeated answer, wrong person, late answer, wrong issuer refused; one person never sees the other's connection. Real vendors stay on the list "not tried" until Tony has registered Mercury.
- **Needs:** S4, lane `apps`. **Lane:** `server-apps`.

### S9 Container and start checks (M)
- **Do:** `deploy/Dockerfile`, `deploy/compose.yaml` with Caddy for an own machine, `deploy/render.yaml`, `deploy/fly.toml`; a build without speech, Hover and Mac parts (a Cargo feature, so the image is small and builds without CMake); runs as a normal user with a read-only system; the interface is inside the image; built for the processors that hosts use (amd64) and for this Mac (arm64), with the measured time and size written down; `/healthz` for the host, `/api/admin/status` for the admin.
- **Tests:** each bad setting stops the start with its sentence; the image starts, keeps its data after a restart and answers through Caddy on this Mac; CI builds the image and runs the two-person test inside it.
- **Needs:** S5. **Lane:** `server-ship`.

### S10 Backup, restore, update (M)
- **Do:** `local-brain backup now|list|verify`, `restore <file>`; the nightly archive and the weekly check; the list of deletions; an update makes an archive first and goes back when the new version does not get ready; an older program refuses a newer database.
- **Tests:** archive, delete everything, restore, same content, sign in again; a wrong key and a cut-off file are refused; restore while somebody writes; a deleted person stays deleted.
- **Needs:** S5. **Lane:** `server-ship`.

### S11 Claude, Cursor and other agents on the server (M)
- **Do:** each person makes keys for AI tools (read, or read and add) and connects them to `https://.../mcp`; a key can be limited to rooms, so an outside agent takes part in a room without seeing anything else; keys are listed, show their last use and can be removed. This also gives "Your AI apps" and "Access code" in Settings a real function.
- **Tests:** a key reaches only what its person may see; locked notes never appear; a room key sees messages after it joined and only where it was mentioned; removal works at once.
- **Needs:** S5. **Lane:** `server-apps`.

### S12 Links from outside: webhooks and public pages (M)
- **Do:** a schedule can start from a signed web address (once per message, small bodies, at most 60 an hour); a page can be published under a long random link with an end date, without scripts and without anything around it. Both are off until an admin allows them, and both are listed with Stop.
- **Tests:** wrong signature, repeated message, too large, too often refused; a stopped page answers 404; nothing of the workspace can be reached from a public page.
- **Needs:** S4, S6. **Lane:** `server-apps`.

### S13 Proof before real company data (M)
- **Do:** a load run with 25 invented people; a restore done by a person who only has the guide; an independent security review of S2 to S12 with every finding closed; `docs/hosting/` with the guide from [RUN-YOUR-OWN.md](RUN-YOUR-OWN.md), a one-page "what to do when" and a list of questions for a lawyer or data protection officer.
- **Needs:** S1 to S12. **Lane:** `server-ship`, review by others than the builders.

### S14 Company sign-in (M, after the first version)
- **Do:** sign in with Microsoft or Google by OpenID Connect; only invited people or an allowed company domain; signature, issuer, audience, time and one-time value checked with `ring`; somebody switched off at the company is out at the next refresh.
- **Tests:** against a small server of our own that plays the company's sign-in: each wrong value refused.
- **Needs:** S3, and Tony's IT for the registration.
