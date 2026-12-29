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
3. The server can never touch the machine it runs on for a member: no programs, no commands, no folders, no screen, no microphone, no addresses inside its own network. The one exception is the model that whoever starts the server names with `--inside`, and only the models are reached there.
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

The same program is inside the Mac app: Settings, Workspace, "Try a server on this Mac" starts it as a process of its own, on this Mac only, with Start, Stop and the one-time link. Nobody needs Terminal for that.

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

1. The host name must be the public one. Only `/healthz` answers any name, because hosts check it their own way, and it says nothing but "ok".
2. The route must be in the list of rules. Not in the list: 404. This makes a new feature closed until somebody decides about it.
3. The rule says who may ask: `Anyone`, `Member`, `Admin`, `Owner` or `Never`.
4. The person is found from the session: a cookie for browsers, a key for the Mac app and AI tools. No person: 401.
5. A change also needs the right `Origin` and the existing `X-Mercury` header. A page may be opened from another site (a link in a mail), because it holds no private data: it asks the server itself, and then the cookie is there. Everything under `/api` from another site stays refused.
6. Dangerous steps (invite, role, remove a person, export, delete, keys, restore, a new device, a new password, a key for an AI tool, fetching a backup) need a sign-in that is less than ten minutes old.
7. The request goes to this person's inner app: the same two routers as today, built once per person and kept.

The rules are one table in one file. The door registers exactly those paths, so the web framework does the matching. A test reads every `.route("` in the sources and fails when one is missing from the table. Every answer carries the security headers of today and, on https, `Strict-Transport-Security`.

### People and sessions

- **First owner:** the server prints a one-time link in its log. It works for one hour. Without it nobody can claim the server. There is no default password. As long as there is no owner, every start prints a new link and ends the old one.
- **Others:** an admin presses Invite, copies a one-time link (7 days) and sends it in any way they like. The person opens it, presses Join and chooses a password of 12 characters or more. No mail server is needed. The secret stands after `#` in the link, so it is never in a log, and only the Join button uses it up: a mail scanner that opens the link does no harm.
- **Another device:** sign in with the password, or confirm a short code on a device that is signed in.
- **Passwords:** PBKDF2 with SHA-256, 600,000 rounds, own salt, with `ring`, which is already there. The way of hashing is stored with it, so it can be replaced later.
- **Sessions:** 256 random bits, only the hash is stored. Browser cookie `__Host-mercury`, `Secure`, `HttpOnly`, `SameSite=Strict`. On `http://localhost` the name has no prefix and no `Secure`, because Safari refuses it there. Ends after 14 days without use and after 90 days in any case.
- **Guessing:** growing waits per account and per address, the same answer for an unknown person and a wrong password. The address a proxy reports is believed only when a proxy is configured.
- **A lost device:** "Sign out everywhere" (the owner, on Settings, This server, or `local-brain admin sign-out-all`) ends all sessions, keys for AI tools and unused links of that person and asks for a new password. The owner doing it for their own address on the page keeps that window and the password.
- **Open pages:** every open stream belongs to one session. When that ends, the stream ends at once, also in the middle of an answer.
- **Lost password:** an admin makes a new link. **Lost owner:** `local-brain admin link <e-mail>` on the server's console.
- **Company sign-in** (Microsoft, Google) is ticket S14.

### Agents on the server

- One worker runs the jobs of everybody. A job acts only for the person who asked, with that person's notes and that person's connected apps. This is how `Ctx` already works for a job's owner.
- Schedules run at their time with every Mac off. A step that needs a yes waits for its owner, on any device.
- After a restart nothing repeats by itself: running work is marked for review, a send with an unknown end stays "Not certain". This is how it works on the Mac.
- Words written by another person that no admin approved for the workspace count as outside words, and the model is told who wrote them. A run that has read them asks before everything above reading, also with "Just do it", and gets no "always allow". Its memories wait for review.
- A send shows the exact message at every level.
- What a person shared with a team ends with that person: removed or switched off, nobody's search, chat or agent finds it, and running work that used it stops. It is back when they come back. A person who is removed or switched off gets no new run in any way.
- The company's model keys are used, set by an admin, with a limit per person and for the company, and one switch that stops all agents.

### What is on the Mac only

The screen, the pointer, the notch, the dock, quick ask, talking, recording, speech recognition, Apple Notes, Messages and Reminders, folders of this Mac, own programs, plans of Claude Code or Codex, the agents' browser. On the server these controls are not shown, and their routes answer 404.

### Backups

- Every night one encrypted archive: the database, all notes folders, settings. The key is shown once at setup.
- The archive also carries what is needed to open the sealed keys, itself closed with the backup key. So a new server can take everything over.
- These take the place of the daily open copies of the database, which only a person's own Mac makes. Old ones on a server go after the next backup that passed its check.
- Kept: 7 days, 4 weeks. The owner's Mac can fetch the newest one each night (ticket C3), so there is a copy in a second place without another account.
- Every week the server restores its newest archive into an empty folder, opens it and counts. The result is on the status page. A backup counts as good only after that.
- A person who was deleted stays deleted after a restore: a small list of deletions is applied before the server opens. A restore on the same server also keeps what was taken away since: invitations, lowered roles, removed or replaced keys and secrets, removed outside agents.

### What could go wrong, and the answer

| Danger | Answer |
| --- | --- |
| A stranger claims a new server | Only the one-time link from the log makes the first owner |
| A colleague sends you a link that connects their attempt with your mail account | Each attempt to connect an app has its own short-lived cookie. The answer counts only in the browser where it was started |
| A member uploads a file built to crash or fill the reader of documents | Only the second process that reads it ends. The file says why it was not read |
| A hostile page is open beside Mercury | It can open pages of Mercury, but call nothing and read nothing |
| Somebody guesses passwords | Long passwords, growing waits, sign-ins are in the record |
| A stolen laptop | List of devices with Sign out. It ends the session at once, also an open page |
| A member reads another person's items | Every read goes through one check. A test calls every route with the ids of somebody else |
| A member makes the server run something | No route, no setting and no tool for it. A test checks that the server never starts a program |
| A member makes the server call its own network | Addresses inside a network are refused for everything a member can type |
| Hidden instructions in a shared page steer an agent | Outside words are marked, never get an "always allow", and a send still asks. The text check can miss things, so the question stays |
| The disk is stolen or the hosting company looks | The key for secrets is not on the disk, locked notes stay locked, the host's disk encryption is on. The rest can be read, and the guide says so |
| Costs run away | Limits per person and company, runs at the same time, one stop switch |
| The disk is full, the certificate ends, a loop of crashes | A status page in plain words; what brings bytes in stops while the next backup and 500 MB still fit, and under 200 MB only what frees room or signs in goes on; the owner can limit each person; `MERCURY_ALERT_URL` gets a line when a backup or its check fails or room runs short, at most once a day each |

### Not in this version

No second database system, no queue service, no several companies on one server, no mail server, no public sign-up, no billing, no sound or speech recognition on the server, no way for an admin to read somebody's private chats in the app.

## Tickets

Size: S about half a day of one person, M one to two days, L three to five. An agent needs less time, see the table in [README.md](README.md). Every ticket starts with tests that fail, and ends with the old Mac tests still green.

### S1 Tell "at this computer" apart from "this person" (M)
- **Do:** `Host` with `at_desk`, `notes_of`, `settings_root` as above. Every call of `guard::policy` that passes `config.root()` passes `config.settings_root()`. The Mac behaves exactly as before.
- **Files:** `crew-core/src/{store,approval,agent_tools,apps,local_tools,folder_io,folder_sync,browsing,browser_tools,model_run,jobs,web,outside,todos,attention}.rs`, `crew-core/src/computer/*`, `local-brain-server/src/crew/{mod,launch}.rs`.
- **Tests:** all present tests keep what they check; only the way they build `Config` may change. New: with `Shared` and two people nobody gets a tool that touches the machine; each finds only their own notes; a job reads the notes of its owner; `git grep "config.user" -- "crates/*/src"` finds nothing outside `store.rs`.
- **Needs:** nothing. **Lane:** `host`.

### S2 Accounts, passwords, sessions, one-time links (M)
- **Do:** a module `crew-core/src/sign_in.rs` with its own named migration: `credentials`, `sessions`, `join_codes`, `server_settings`. Command line: `local-brain admin owner|link|people|disable|sign-out-all --data DIR`.
- **Links:** `https://.../join#CODE`. Opening it any number of times leaves it usable; only the POST from the button uses it; no line of any log holds a code. Codes for connecting a Mac: made on a signed-in device, once, ten minutes, five tries.
- **Tests:** right and wrong password take about the same time; a code works once and ends in time; ended and removed sessions are refused; growing waits with a clock the test controls; nothing readable is stored; a database from today opens without loss; an account that was removed and made again inherits nothing.
- **Needs:** nothing. **Lane:** `accounts`.

### S3 The door, with two people in two browsers (L)
- **Do:** `local-brain server`, a new folder `local-brain-server/src/door/` with `mod.rs`, `accounts.rs`, `members.rs`, `rules.rs`, `checks.rs`; pages for first owner, join, sign in; one inner app per person with a limit on how many are kept open; `/api/server` (version, features, no private data), `/healthz`. The present check in `crew/guard.rs` refuses pages opened from another site; the door allows exactly those as described above.
- **One store, many people:** `CrewState::open` in `crew/mod.rs` does everything for one person today (binds the store, starts a local session, daily backup, clears interrupted work, starts the worker). Split it: opening the store, backup, clearing interrupted work, the guard for the command port and the one worker happen once for the server; each person gets only a light state (who, which session, which models) on the same store. The door uses neither `Store::bind` nor local sessions. Live events are a channel of the store, so with one store everybody in a room sees them.
- **Written rules first:** `AGENTS.md` (rules 1 and 2 in section 3) and the HTTP part of `docs/rebuild/CONTRACTS.md` say that only this computer may call. They get one more sentence: that holds for the Mac's door; the server's door allows exactly the public host and its https address, with a session in place of the launch token. The inner parts are then built without the checks in `crew/guard.rs` and `security::local_security_middleware`, because the door makes them. The Mac's door and its tests stay as they are.
- **Files:** new `local-brain-server/src/door/`, `crew/{mod,guard,events}.rs`, `lib.rs`, `security.rs`, `main.rs` (the program `local-brain`), `AGENTS.md`, `docs/rebuild/CONTRACTS.md`, `apps/desktop/src/shell/{sign-in,devices,settings}.js`.
- **On the Mac:** the button "Try a server on this Mac" (see Start) belongs to this ticket.
- **Shell:** `apps/desktop/src/shell/sign-in.js`, sign out, Devices. Mac-only controls are left out by what `/api/session` says is possible, not by guessing.
- **Try it:** owner in one window, a second person in a private window: invite, join, one shared room, two private chats that stay private.
- **Tests:** over HTTP with two cookies: nothing without sign-in, wrong host and wrong origin refused, a join link and a link to a note opened from another site load, and somebody who is signed in lands signed in; a device signed out while an answer is streaming to it gets nothing more (today the check in `crew/events.rs` starts again with every event, so a busy stream is never checked); a message of one person reaches the open stream of the other; signing in a second person interrupts no running work; private items of the other person never appear in any answer.
- **Needs:** S1, S2. **Lane:** `door`.

### S4 Every route has a rule, and the attack tests (M)
- **Do:** the table of rules for all of today's routes (227 paths in the server's sources on 23 December 2026, some of them only in tests). A process-wide floor in `guard/src/policy.rs` set once at start: no programs, no commands, no folders, no Hover, no speech, no addresses inside a network, no plan programs. Company settings only for admins.
- **Tests:** a route without a rule fails the build; one refusal test per line of the floor; `tests/isolation.rs` calls every member route as a stranger, as a member with somebody else's ids, as admin and as owner, and prints who may do what.
- **Needs:** S3. **Lane:** `door`.

### S5 A second brain for each person on the server (L)
- **Do:** one notes folder, index and clock per person, opened when needed; the agents of a person read that person's notes; meetings, tasks, search, graph and Ask work the same as on the Mac. The company Brain stays what it is: shared items with review. A team can be chosen as who may see an agent, a room, a Brain item or a page; leaving the team ends that at once.
- **Files:** `door/{layout,members}.rs`, `local-brain-server/src/{lib,background,vault_routes,note_routes,agent}.rs`, `crew-core/src/{agent_tools,actions}.rs`.
- **Tests:** another person's note, picture, search result and citation answer 404, also for somebody outside the chosen team, and no number gives them away; a locked note stays locked; all browsers closed, a schedule runs and names a note as its source; a restart keeps it going.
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
- **Do:** one return address `https://.../api/oauth/return` for app sign-ins, tied to the person and to one attempt, ten minutes; pasted keys as today; apps that insist on an address of this computer are shown as "on a Mac only". An attempt sets a second cookie of its own (`SameSite=Lax`, ten minutes), and the answer is accepted only when it, the one-time value and the person belong together. Copies of connected apps and the list "needs you" run on the server's clock, each for its own person, with every Mac off.
- **Tests:** against a small server of our own that plays the vendor: repeated answer, wrong person, late answer, wrong issuer refused; an attempt started by one person and finished in the browser of another stores nothing for either; all windows closed, a new item of the pretend vendor is found and shown; one person never sees the other's connection. Real vendors stay on the list "not tried" until Tony has registered Mercury.
- **Needs:** S5, lanes `apps` and `inbox`. **Lane:** `server-apps`.

### S9 Container and start checks (M)
- **On the Mac:** "Try a server on this Mac" as described under Start. The app's own program runs as the server in a process of its own (`mercury-desktop server ...`, like it already does for MCP), so nothing else has to be installed. This is built with S3; here it only gets the words of the guide.
- **Do:** `deploy/Dockerfile`, `deploy/compose.yaml` with Caddy for an own machine, `deploy/render.yaml`, `deploy/fly.toml`; a build without speech, Hover and Mac parts (a Cargo feature, so the image is small and builds without CMake); runs as a normal user with a read-only system (a small start step gives `/data` to that user first, because new disks belong to root on some hosts, and then gives up its rights); the public address comes from the option, else `MERCURY_PUBLIC_URL`, else the address the host names; each file for a host says which header carries the visitor's address, and only what that host adds is believed; new code goes live only when somebody presses Deploy; the image keeps a shell with `local-brain admin` for a lost owner; the interface is inside the image; built for the processors that hosts use (amd64) and for this Mac (arm64), with the measured time and size written down; `/healthz` for the host, `/api/admin/status` for the admin.
- **Tests:** each bad setting stops the start with its sentence; an empty disk that belongs to root works; a health check with another host name gets 200; twenty wrong passwords of one visitor do not slow another one behind the same proxy, and an invented address header changes nothing; the image starts, keeps its data after a restart and answers through Caddy on this Mac; CI builds the image and runs the two-person test inside it.
- **Needs:** S5. **Lane:** `server-ship`.

### S10 Backup, restore, update (M)
- **Do:** `local-brain backup now|list|verify`, `restore <file>`; the nightly archive and the weekly check; the list of deletions; an update makes an archive first, changes a copy of the database and takes it into use only when the new version is ready, so that the old version still starts when something fails; an older program refuses a newer database; a new, empty server offers "Restore from a backup" on its first page (file and backup key).
- **Tests:** archive, delete everything, restore, same content, sign in again; an archive from one server opens on another one with a different secret key, with the model keys; a change of the database that fails halfway leaves the old one untouched; a wrong key and a cut-off file are refused; restore while somebody writes; a deleted person stays deleted.
- **Needs:** S5. **Lane:** `server-ship`.

### S11 Claude, Cursor and other agents on the server (M)
- **Do:** each person makes keys for AI tools (read, or read and add) and connects them to `https://.../mcp`; a key can be limited to rooms, so an outside agent takes part in a room without seeing anything else; keys are listed, show their last use and can be removed. This also gives "Your AI apps" and "Access code" in Settings a real function.
- **Tests:** a key reaches only what its person may see; locked notes never appear; a room key sees messages after it joined and only where it was mentioned; removal works at once.
- **Needs:** S5. **Lane:** `server-apps`.

### S12 Links from outside: webhooks and public pages (M)
- **Do:** a schedule can start from a signed web address (once per message, small bodies, at most 60 an hour); a page can be published under a long random link with an end date, without scripts and without anything around it. Both are off until an admin allows them, and both are listed with Stop. A public page is sent closed in itself: no scripts, no forms, nothing from elsewhere.
- **Tests:** wrong signature, repeated message, too large, too often refused; a stopped page answers 404; nothing of the workspace can be reached from a public page.
- **Needs:** S4, S6. **Lane:** `server-apps`.

### S13 Proof before real company data (M)
- **Do:** a load run with 25 invented people; a restore done by a person who only has the guide; an independent security review of S2 to S12 with every finding closed; `docs/hosting/` with the guide from [RUN-YOUR-OWN.md](RUN-YOUR-OWN.md), a one-page "what to do when" and a list of questions for a lawyer or data protection officer.
- **Needs:** S1 to S12. **Lane:** `server-ship`, review by others than the builders.

### S14 Company sign-in (M, after the first version)
- **Do:** sign in with Microsoft or Google by OpenID Connect; only invited people or an allowed company domain; signature, issuer, audience, time and one-time value checked with `ring`; somebody switched off at the company is out at the next refresh.
- **Tests:** against a small server of our own that plays the company's sign-in: each wrong value refused.
- **Needs:** S3, and Tony's IT for the registration.

### S15 Ask Mercury from Slack (M, later)
- **Do:** a Slack app sends signed events to the server; each Slack person is tied to one account; answers hold only what that person may see; a yes or no can be given on a card there.
- **Needs:** S5, S12, and the registration by Tony (D6).
