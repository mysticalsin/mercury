# Security review of the server

Seventeen areas of `b4fcd38` were attacked on 24 December 2026, each by one agent with a server of its own and two or three people signed in; a second agent then tried to refute every finding. 102 findings, 102 closed.
The reviewers and the checkers are agents of the same maker as the builders. A review by an independent person is still worth doing before company data of many people lies on a server.

## Getting in

| | What was found | Weight | Second agent | What became of it |
| --- | --- | --- | --- | --- |
| 1 | A restore started with the first-owner link still finishes and wipes a server even after the real owner has already claimed it | critical | confirmed | Repaired (s-keep). server::prepare_if runs the step that writes the READY mark through Accounts::use_for_restore. That is one write transaction that requires no owner and a living first-owner link, deletes the link, then marks. A restore that lost changes nothing and says why. The restart request now sits inside the same blocking step, so it … |
| 2 | Repeatedly connecting a new device with a device code lets a session stay "fresh" forever without the password ever being typed again | high | confirmed | Repaired (s-trust). It carries the proof time of the session that made the code. |
| 3 | A dangerous workspace write started by a member still completes after that member is switched off or signed out, if its request body arrives slowly | high | confirmed | Repaired (s-trust). They are checked again while and after the body is read (door/held.rs, checks.rs, accounts.rs, keys.rs). |
| 4 | One address can keep any named account, including the owner, permanently unable to sign in or do anything fresh-gated, for free | medium | partly | Repaired (s-trust). Confirming counts by session, and an IPv6 /64 counts as one source. |
| 5 | The plan's stated defense against guessing ("sign-ins are in the record") doesn't actually let anyone notice a guessing campaign | medium | confirmed | Repaired (s-trust). One row per account and hour with a count, never the word, shown under Devices and under People. |
| 6 | Changing your password doesn't say that AI-tool keys made earlier keep working | low | confirmed | Repaired (s-trust). The dialog after a new password says so and leads to where keys are ended. |
| also | Signing yourself out everywhere also ends the very session making the request and wipes your own password, with no warning, including for the owner | low | found by it | Repaired (s-step). sign_in.rs end_sessions_from keeps the asking session and the password; other devices, unused links and AI-tool keys end. The owner's row has the button and the dialog says so first. Guides and plan updated. |

## Backup and restore

| | What was found | Weight | Second agent | What became of it |
| --- | --- | --- | --- | --- |
| 1 | Any member can make every backup of the whole company impossible to restore by creating one very deep folder. | high | confirmed | Repaired (s-keep). Paths over 600 bytes inside a notes folder are refused by Folder::write and Folder::make (422 from /api/step/folder), and trash no longer recreates such a folder. A server backup leaves out and names what is already too long. Unpacking (check and restore alike) skips the same entries in older backups, names whose they are, and … |
| 2 | On a server, 'restore a database copy' (/api/backups/restore) brings back removed and switched-off people, their old sessions, passwords and AI keys. | medium | confirmed | Repaired (s-keep). /api/backups, /restore and /cancel are never() on a server. No server page offered them. In tests/rules.rs I changed an old expectation on purpose: /api/backups/restore moved from the owner-only list to the never list. |
| 3 | A server restore re-applies 'switched off' and 'removed' by a shortcut, so the person's schedules run again, their private things are never purged, and colleagues lose shared rooms. | medium | confirmed | Repaired (s-keep). 'member' now goes through handover::remove and keeps the recorded removal time for the 30 days. 'off' goes through sign_in::switch_off, the function Accounts::disable now also uses (which calls handover::switched_off). |
| 4 | Deleting an account leaves the person's whole notes folder on the server, and every later backup still contains it. | medium | confirmed | Repaired (s-keep). On a server, the person's deletion now removes the folder, its index in the state folder and copies of it under before-restore/, going by the database's own list of deletions. A start of the server retries it. Backups skip folders with no account. Removed or switched-off people keep theirs. The deletion dialog and two guide … |
| 5 | A restore brings back passwords that were revoked by 'Sign out everywhere'. | medium | confirmed | Repaired (s-keep). The current method, rounds, salt and hash (also empty ones) are carried over for accounts present in both databases. When the server knows nothing of somebody, as a new server does, the restore page and the console say old passwords work again and what to do. |
| 6 | A backup, check or restore that is cut off leaves unsealed work folders with the database and all notes, and nothing ever removes them. | low | confirmed | Repaired (s-keep). server::tidy runs at server start, under the backup lock. It removes work-*, check-* and restore-* folders, *.partial files and .upload, and nothing else. |
| 7 | Restoring onto a new server brings back people deleted or switched off after the backup, because the list of deletions lives only on the old disk. | note | ? | Left as it is (s-keep). None, as decided. The guide text for it is not written here. |
| also | A server restore brings back connected apps of a deleted account, and apps a person had disconnected, with their sealed sign-ins. | medium | found by it | Repaired (s-keep). Sign-ins of apps follow the server's present state: what was disconnected or belongs to a deleted account does not come back. |

## Every address of the server

| | What was found | Weight | Second agent | What became of it |
| --- | --- | --- | --- | --- |
| 1 | Any signed-in person, even one from another workspace, can push the server to gigabytes of memory with one request. | high | confirmed | Repaired (s-keys). Large limit only for the exact upload addresses; over 100,000 values is refused before parsing (also multipart details); membership is asked before the body of /sent is read. The multipart details check has no test of its own. |
| 2 | Every member's /api/overview gives the absolute folder of their notes on the server. | note | ? | Repaired (s-keys). On a server workspace_path is the vault's stable id and device_name is empty. The Mac app is unchanged. |
| also | A read-only AI-tool key can make the server use about 230 MB with one 6 MB call to /mcp. | medium | found by it | Repaired (s-keys). Same element bound in handle_http_while. |
| also | Any member can make the server hold a body of up to 210 MB in memory on the notes-archive import. | medium | found by it | Repaired (s-keys). One import at a time; the next waits up to 120 s before its body is read; an unfinished body ends after 600 s. |

## What the server may reach

| | What was found | Weight | Second agent | What became of it |
| --- | --- | --- | --- | --- |
| 1 | A normal member, from any workspace, can point a member-level connection at the one internal address the operator named for the server's own model — the exact capability S4's floor and SERVER.md promise members never get. | medium | partly | Repaired (s-keys). Only the model client and model settings trust it (validate_model_url, model_client_builder, model_setup). Door tests that used allow_inside as a stand-in public server now use a debug-build-only stand_in_for_test. The guard floor test pinned the old behaviour and was rewritten on purpose. --inside help, DOOR-CONTRACT.md and … |
| also | A member can also make the server GET any path on a named inside address through the outside-agent lookup, by saying yes to it in their own request. | low | found by it | Repaired (s-keys). Covered by the network #1 change. |

## Keys for AI tools

| | What was found | Weight | Second agent | What became of it |
| --- | --- | --- | --- | --- |
| 1 | One /mcp message made of a long list of non-requests makes the server use gigabytes of memory, and the pace limit counts none of it. | high | confirmed | Repaired (s-keys). Every list element counts; a list over 120 is refused as one error; a body over 100,000 values is refused before parsing (mcp-server/src/lib.rs, crew-core/src/fields.rs). |
| 2 | A read-only key can send a very long search text that costs tens of seconds of CPU per call, and the server keeps working after the caller has left. | high | confirmed | Repaired (s-keys). Per-argument limits (body 2,000,000, query and prompt 4,000, others 1,000, lists 100 texts); search looks for the first 200 distinct words; a list stops when the caller is gone. |
| 3 | A key given only one room can get its person's private Brain notes, by writing instructions into the room that the person's own agent then follows. | medium | confirmed | Repaired (s-keys). A run that reads posts gets the same outsideWords mark as public links ("Just do it" becomes "Ask me first"). Its answer and handed-on prompt are not passed to room_read when it used a reading tool, notes, websites or a private item. People still see it in Mercury. |
| 4 | A message that is already being answered goes on reading after the key is removed, its person is signed out everywhere, or (by the code) switched off or the key narrowed. | low | confirmed | Repaired (s-keys). The key is looked up again before each message of a list; on a server it is also checked every second and before the answer is handed out. |
| 5 | Removing a person from a workspace only pauses their keys: when invited back, the old keys reach the company Brain and rooms again, including what was said while they were out. | low | confirmed | Repaired (s-keys). New Homes::left, called on removal, takes that workspace's Brain and rooms out of every key for good. |
| 6 | A member can name a key after a colleague, and the room shows the message under that name only. | low | confirmed | Repaired (s-keys). One seam shows the person with the key ("Sam, with Claude") for room posts and Brain items; names with control characters are refused. |
| 7 | Every /mcp request, also with a wrong key and no account, reads and parses every person's key file, and wrong keys are not slowed down. | low | confirmed | Repaired (s-keys). In-memory index of key hashes, rebuilt when a key is made, with the person and the key checked on each hit; unknown keys wait per source address as wrong passwords do, counted apart. |
| 8 | The 'program' field of a new key has no length limit, so one member can grow the key file that every /mcp request has to parse. | low | confirmed | Repaired (s-keys). Only the six known programs are kept; any other word is stored as "other". |
| 9 | A room key reads every message of the room since it joined, not only the ones that mention it, which the plan's test sentence says. | note | ? | Left as it is (s-keys). None. |
| also | A member's room key reads everything colleagues write in a shared room, without being mentioned, and nobody there is told the tool is connected; the plan says it sees only where it was mentioned. | low | found by it | Left as it is (s-keys). None. |
| also | The person's record says a key was added or changed when the request was refused, and an over-long key name is stored whole in that record. | note | found by it | Repaired (s-keys). clients::may_issue and may_set run first; the record is still written before the effect. |

## Roles and limits

| | What was found | Weight | Second agent | What became of it |
| --- | --- | --- | --- | --- |
| 1 | A revoked or removed person keeps a working server account that spends the company's models | medium | confirmed | Repaired (s-people). crates/crew-core/src/company_limits.rs refuses a person with no members row who is not the server's owner: 'You are in no workspace on this server, so Mercury asks no model for you. Ask an admin of a workspace to invite you.' Sign-in, notes and export stay. Making a workspace on a server was already owner-only at the door; I … |
| 2 | The monthly token limit is passed by sending requests at the same time | medium | confirmed | Repaired (s-people). Meter::allow now sets aside an estimate (what is sent plus the longest answer allowed) under one lock, gives it back after the real number is counted, and refuses with a 'still under way' sentence when used plus set aside reaches the limit. Trait changed in crates/agent-engine/src/meter.rs. |
| 3 | Run limits (per day and at once) do not apply to direct questions | note | partly | Left as it is (s-people). No change to the limits. The limits page now says 'A question asked directly counts toward tokens, not runs.' |
| 4 | A join or password link accepts invitations it did not name, and a password reset forces pending ones | low | partly | Repaired (s-people). A link stores the workspaces invited when it was made (new migration sign_in_joins) and accepts only those; a link for somebody who already has a password accepts none. The link page lists the same set. |
| 5 | Saving limits from a stale window or with a partial body restarts stopped agents and clears limits | low | confirmed | Repaired (s-people). Limits have a version. The route takes only the named fields, refuses unknown ones, and refuses a stale or missing version with 409; only {stopped:true} needs none. server-limits.js sends the version it showed and reloads after a refusal. |
| 6 | A demoted admin's pending invitations stay valid | low | confirmed | Repaired (s-people). In workspaces.rs an invitation is worth what its maker may do now: an owner's as written, an admin's as member, anybody else's (or a switched-off account's) nothing. Used for the person's list, the workspace's list and accepting. The door reads the same list. |
| 7 | The server owner loses restore and cancel-restore after handing over any workspace | low | confirmed | Repaired (s-people). restore and cancel let the server's owner through (visit.owner); everybody else is judged as before. |
| 8 | Owner settings accept fields they should refuse | note | ? | Repaired (s-people). Unknown fields and unknown words are refused with a sentence (422), missing fields stay, and a model setting with no provider changes nothing. cloud-again.js sends only the answer. The test in src/tests.rs that posted model_mode (ignored before) now posts modelMode. |
| also | A model sorting a person's inbox is not counted against that person and ignores their token limit | low | found by it | Repaired (s-people). The call is wrapped for the person. Over a limit no model is chosen and what arrived is listed unsorted. |

## What people must not see of each other

| | What was found | Weight | Second agent | What became of it |
| --- | --- | --- | --- | --- |
| 1 | Any member can read lines the author removed from a private Brain item before sharing it, by asking Records for an earlier day. | high | confirmed | Repaired (s-people). Past lines are returned only to whoever wrote them (AND owner=?2). apps/desktop/src/shell/known-records.js now says so under 'As known on'. |
| 2 | Whoever a decision rule names reads the owner's private chat prompt and the files made in that chat, although the plan says an admin cannot read private chats. | medium | confirmed | Repaired (s-people). A decider who cannot see the run gets no request text, no chat words and no pieces; the proposal stays. Each piece is also checked with ctx.visible. A run in a shared room is unchanged. |
| 3 | A workspace admin can find, test the wording of, and permanently destroy deleted knowledge of a room they are not in. | medium | confirmed | Repaired (s-people). A deleted room item is reached only by its author while in that room, a workspace one by author or admin, anything else by its owner. Record lines whose source cannot be opened are skipped. The answer says how many rooms were not looked into, counted whatever they hold. |
| 4 | A schedule listing can name a file's current title after the person lost access to it. | low | confirmed | Repaired (s-people). It uses the checked ctx.find and says 'Unavailable'. |
| also | A schedule that looks at a file keeps telling its owner when the file changes after their access was taken back. | low | found by it | Repaired (s-people). An unreadable file gives no fingerprint, and the schedule stops with 'This watched a file that you can no longer open, so it stopped. Choose what it looks at, then switch it on again.' |

## Agents and words from outside

| | What was found | Weight | Second agent | What became of it |
| --- | --- | --- | --- | --- |
| 1 | A thread task written by the model counts as an address the person typed, so a talked-into agent sends private note text to a stranger's server with no yes. | high | confirmed | Repaired (s-trust). jobs::typed() gives only the person's own words. Address checks, waking a sleeping run and browser risk use it. |
| 2 | The mark 'this run has read outside words' is dropped on the next turn, so a stranger's words then write or start a schedule with no card. | medium | confirmed | Repaired (s-trust). history::marks() copies them on every way a later turn is made. A written part of a hand-over is refused when the receiver may not read what the request used. |
| 3 | A task the model wrote counts as the person asking to run a schedule, so it starts with no card. | medium | confirmed | Repaired (s-trust). asked_to_run reads jobs::typed(). Room briefs, plans and inbox tasks written by a model carry empty typed words. |
| 4 | After a note is locked, its words still reach the model from a memory and from a page made from it. | medium | confirmed | Repaired (s-trust). readers::kept_back() follows the writers of an item and of its source to closed and locked notes. Search, pages, workflows and briefings all use it. |
| 5 | A copy of a page written from a closed note is given to agents again. | medium | confirmed | Repaired (s-trust). Covered by readers::kept_back(). |
| 6 | Helpers, which are described as able to change nothing, can start threads, also for a 'Read only' agent. | low | confirmed | Repaired (s-trust). delegation::reading() leaves it out. |
| 7 | The plan says a colleague's words count as outside words, but nothing marks another person's room messages. | note | ? | Repaired (s-trust). It sets readOutside when the writer is not the job's owner. |
| also | The 'stop all agents' switch does not stop sleeping runs from fetching the pages they watch. | low | found by it | Repaired (s-trust). watch.rs selects nothing while agents are stopped. |

## A Mac and a hostile server

| | What was found | Weight | Second agent | What became of it |
| --- | --- | --- | --- | --- |
| 1 | A hostile 'Notes in step' server can plant files anywhere in the vault, including a working auto-scheduled automation inside the protected Orbs folder | high | confirmed | Repaired (s-trust). sync.rs keeps only files of the chosen folder and attachments of its notes. places.rs and sync/folder.rs compare names with full case folding and without invisible characters, and never carry Mercury's own folders or hidden names. |
| 2 | Moving a workspace to the server marks the local copy read-only based only on the server's own self-reported receipt counts | note | partly | Repaired (s-trust). Words only, as decided: company-send.js says nothing is removed and the workspace here can be used again at any time. The counts are unchanged. |
| 3 | No size cap when a 'notes in step' server answers a file read, so a hostile server can force the Mac to buffer an unbounded response into memory | medium | confirmed | Repaired (s-trust). company_link/step.rs reads lists and files with the limit running. |
| also | A hostile server can destroy every note in a kept folder for good in one round by sending text that only claims to be locked | high | found by it | Left as it is (s-trust). Nothing. Refusing a locked note that arrives under an open note's own name would not close it: a real lock renames the file, and a server that knows the note's id can fake that too. The Mac cannot check a lock without the passphrase. Both possible repairs change what a lock promises, so the owner should choose: (a) wait for the … |
| also | Two rounds are enough to push a note's original text out of its version history for good | medium | found by it | Repaired (s-trust). A form replaced by another computer's text is marked and kept 30 days past both limits (versions.rs, sync/folder.rs). docs/rebuild/FOLDERS.md says so. |
| also | The 'ask before many deletions' guard counts one round at a time, so a server can empty a kept folder without ever being asked | low | found by it | Repaired (s-trust). Files deleted on this Mac without a question in the last 24 hours count with the round (sync.rs, company_link/step.rs). The count starts again when the person answers. |
| also | A server can make the Mac upload an attachment from outside the kept folder by planting a note that names it | low | found by it | Repaired (s-trust). sync/folder.rs lists only files in the note's own attachment folder that no note outside the chosen folder uses. Others stay on the Mac and are shown as left as they are. |

## The page in the browser

| | What was found | Weight | Second agent | What became of it |
| --- | --- | --- | --- | --- |
| 1 | The CSV export leaves a formula live when it follows a semicolon, which spreadsheets in French, Portuguese or German settings treat as a column break. | low | confirmed | Repaired (48ee5b8). Every part a spreadsheet would run is marked, also behind a semicolon, a tab or a line. |
| 2 | A note line with thousands of '>' characters crashes the note preview and blanks the Notes view. | low | confirmed | Repaired (48ee5b8). A note that nests without end is shown flat below twenty steps. |
| 3 | Mercury sends no Cross-Origin-Opener-Policy, so a website that opens it keeps a handle on that tab. | note | ? | Repaired (48ee5b8). The header is sent. |

## The delivery

| | What was found | Weight | Second agent | What became of it |
| --- | --- | --- | --- | --- |
| 1 | deploy/fly.sh silently mints and installs a brand-new MERCURY_SECRET_KEY whenever `fly secrets list` merely fails or errors, even on a server that already has one and already has sealed data under the old key. | low | partly | Repaired (48ee5b8). The script stops when Fly's lists cannot be read. |
| 2 | The per-address brute-force throttle for sign-in relies entirely on a hosting platform correctly stripping and overwriting one named header (`--visitor-header` / `MERCURY_VISITOR_HEADER`, e.g. `cf-connecting-ip` on Render, `fly-client-ip` on Fly), with no … | note | refuted | Nothing to do |
| 3 | Cargo.lock carries two different major/minor versions of several internet-facing or parsing crates at once (reqwest 0.12.28 and 0.13.5; tokio-tungstenite/tungstenite 0.26.2 and 0.29.0; quick-xml 0.41.0 and 0.42.0; nom 7.1.3 and 8.0.0; miniz_oxide 0.8.9 and … | note | partly | Left as it is. The second versions come from other libraries; nothing old and known to be faulty among them but SQLite, see below. |
| also | The sign-in wait counts each full IPv6 address as its own visitor, so one machine with an ordinary /64 never meets the per-address limits. | low | found by it | Repaired (48ee5b8). The addresses of one IPv6 network count as one visitor. |
| also | The Fly guide has the operator put the secret key on the command line, after the step where they have already signed in, while saying to do it before anybody signs in. | low | found by it | Repaired (48ee5b8). The guide no longer puts the key on a command line. |
| also | The bundled SQLite (3.50.2) predates the fix for SQLite's published WAL-reset bug, which can corrupt a database in rare cases. | low | found by it | Waits for the owner's yes to a download: rusqlite 0.39.0 with a SQLite from 3.51.3 on. |
| also | On a machine of your own, the guide's command writes deploy/.env with the secret key readable by every local account. | note | found by it | Repaired (48ee5b8). The file is written for its owner alone. |

## Connected apps

| | What was found | Weight | Second agent | What became of it |
| --- | --- | --- | --- | --- |
| 1 | The extra 'fresh sign-in' re-check inside two OAuth handlers can never fire, so it gives no real protection of its own | note | refuted | Nothing to do |

## Words of colleagues

| | What was found | Weight | Second agent | What became of it |
| --- | --- | --- | --- | --- |
| 1 | A teammate can put words into your private chat with a Brain item shared to a team, with no review and no mark, and on 'Just do it' your agent then sends your private Brain text out with no card. | high | confirmed | Repaired (s-words). New crew-core/src/others.rs: any job save marks a run given such a knowledge item or file (outside words, so Just do it becomes Ask me first). The writer is named in search hits, read_file, list_files, attachments, reference pages and room lessons. Turns taken over carry the mark. Admin-accepted workspace items stay unmarked. |
| 2 | A send goes out with no card on 'Just do it' even after the run has read a colleague's words and is marked as having read outside words, against the plan's sentence 'a send shows the exact message'. | low | confirmed | Repaired (s-words). Every send through a connection is High at every level. The level chooser, the agent form, the hiring note, the connection page and the guides now say that sending always asks. |
| 3 | A teammate's team-shared agent runs their instructions as your own agent's instructions, they can rewrite them after you start using it, and it reads your private Brain items with no card. | note | partly | Repaired (s-words). A run of another person's agent keeps a digest of what the agent is told. The agent's page and the line above the message box say when it changed since your last use. No new gate, per the second agent. |
| 4 | What a removed colleague shared with your team stays in your agent's prompt and is still acted on. | low | confirmed | Repaired (s-words). in_team requires the owner to be an active member; running work that used their items stops; it returns when they return. |
| 5 | In a shared room a colleague's messages reach your agent as your own words, and their room notes are added to your message unreviewed; neither is marked, and threads start with no card. | low | confirmed | Repaired (s-words). Another person's turn and room note carry their name and mark the run. A card sent back by somebody other than its maker stores '<name> wrote: <note>', which the maker's next run reads. |

## Runs a model wrote

| | What was found | Weight | Second agent | What became of it |
| --- | --- | --- | --- | --- |
| 1 | A sleeping run accepts an address a model or a colleague wrote as one 'the person wrote', so the server calls that address with no card | high | confirmed | Repaired (s-words). Already repaired by the agents lane in this branch (jobs::typed, the one helper). This lane added nothing; attention.hand keeps only the note as typed. |
| 2 | A schedule starts with no card from words the person never wrote: a thread task made from an attached file, or a colleague's room-task title | medium | confirmed | Repaired (s-words). The other lane's jobs::typed check covers the card-free path. attention.hand now also marks the run as having read elsewhere, ends the yes given for the chat, and treats a colleague's task title as outside words. |
| 3 | Retrying an inbox reply run drops its 'read outside' mark, so the mail's own subject line can start a schedule with no card | medium | confirmed | Repaired (s-words). The marks are carried (history::marks, already in the branch). Another try of such a run now also ends the yes given for the chat, and a retry of composed words is never addressed to an outside agent. |
| 4 | A switched-off person still gets new model runs under their account from their board cards | medium | confirmed | Repaired (s-words). workspaces::at_work is asked in jobs::submit, queueing::start and card 'send again'; the board tick and errand skip switched-off owners. It does not depend on the 30-day departure record. |
| 5 | Room hand-over drops the run's marks, and the model's task text is run as the person's own slash command | low | confirmed | Repaired (s-words). Marks are carried (other lane); handedBy and planJob runs now skip shortcuts too. |
| 6 | A run sleeping until 'your next message' is woken by model-written prompts and told 'The person wrote: ...' | note | ? | Repaired (s-words). Already repaired by the agents lane (reply() skips composed runs). Nothing added. |
| also | 'Stop all agents' does not stop the server from reading the pages that sleeping runs watch | low | found by it | Repaired (s-trust). A run that sleeps on a page looks at nothing while all agents are stopped. |

## Prepared files

| | What was found | Weight | Second agent | What became of it |
| --- | --- | --- | --- | --- |
| 1 | A small PDF with a Form XObject that invokes itself stack-overflows pdf-extract and kills the whole Mercury process for every workspace, and the crash survives restarts when the file reaches disk through the raw attachment route. | critical | confirmed | Repaired (s-read). New workspace-core/src/reading/: PDF, Office, Pages and ZIP files are parsed only by the program itself started with a hidden first argument. local-brain and the Mac app answer it first thing in main. 30 s limit, 512 MB Mac / 256 MB server, at most two at once. No start means not readable, never parsed in the main process. A … |
| 2 | lopdf decompresses a PDF stream's declared bytes with no cap on the decompressed output size, so a small, highly-compressible stream can force an allocation many times the file's own size and OOM-kill the shared server process. | critical | confirmed | Repaired (s-read). A counting allocator (reading/memory.rs), armed only in the reading process, ends it at the memory limit. The file is marked too large to read. |
| also | The same unguarded recursion is reachable by a second route not named in the two findings: the local-folder/Obsidian connector's own PDF reader (pdf_text), not only pdf_start. | note | found by it | Repaired (s-read). pdf_text is gone. Connected folders, search words, uploads and capture all go through one pdf_start, which asks the reading process. The folder report gives the reason at each file. |

## A full disk

| | What was found | Weight | Second agent | What became of it |
| --- | --- | --- | --- | --- |
| 1 | Any member can fill the server's disk: uploads have no free-space check and no quota, and 'copy file' adds a whole new file for a request of about 75 bytes. | high | confirmed | Repaired (s-disk). New crates/crew-core/src/headroom.rs holds the question. It refuses with 507 unless free >= 2 x new + reserve (next backup + 500 MB; 1 GB on a person's own computer), and refuses over the per-person limit (limits field personRoom, empty = none, notes folder counted). It is asked in store_upload (upload, copy and the other file … |
| 2 | When the database can no longer grow, everybody is signed out within a minute, nobody can sign in, the owner cannot open the status page, /healthz still says ok, and a restart is refused. | high | confirmed | Repaired (s-disk). Noting the last use is best effort. A failed lookup answers 503 with the reason, and open windows are not ended. SQLITE_FULL answers 507 with the plain sentence. /healthz stays 200 and says 'ok, disk low'. A start on a full disk now says the disk is full. The pages show one banner. |
| 3 | Once the data is bigger than about a third of the free disk, the next Mercury update refuses to start. | medium | confirmed | Repaired (s-disk). The update rule is kept. The need is now twice what is kept (see 4). admin/status carries room {short, update}, and This server says before Deploy that the next update would not start. |
| 4 | Backups stop long before the disk is full while uploads go on, old backups are never cleared while they fail, and deleting files does not bring backups back. | high | confirmed | Repaired (s-disk). needed() counts used pages plus files, times two, plus the spare. The database copy and the zip are removed as soon as the next step has them. Good backups are not removed to make room. |
| 5 | The promised alert web address does not exist, and nothing warns that the disk is filling before backups have already failed. | medium | confirmed | Repaired (s-disk). door/alert.rs: MERCURY_ALERT_URL, from the environment only, gets one short line through guard::net on a failed backup or check, on short room, and on a start refused for room, at most once a day for each reason (remembered in data/alerts.json). The guide says how to use it. |
| 6 | Each upload is held whole in memory with no limit on how many arrive at once, so one member can likely get a small server killed. | medium | confirmed | Repaired (s-disk). The door lets two bodies over 5 MB in at once, takes the turn before reading, waits 30 s and then answers 503. Any changing request whose body brings less than 256 KB in 30 s is dropped. |
| 7 | Every member can read the server's exact free disk space. | note | ? | Repaired (s-disk). On a server only its owner gets free; the Devices page leaves the line out for others. |
| also | The server also keeps up to five full, unsealed daily copies of the database on the same disk, made with no free-space check and not counted in the backup's need. | medium | found by it | Repaired (s-disk). Daily copies are made on a person's own computer only. On a server, old ones (and all but the newest pre-update copy) go after a backup passes its check. |
| also | One upload that fails for lack of room takes all the free space that was left, and keeps it. | medium | found by it | Repaired (s-disk). journal_size_limit is 16 MB, and a failed write with a larger WAL is checkpointed and truncated. |

## What leaves the Mac

| | What was found | Weight | Second agent | What became of it |
| --- | --- | --- | --- | --- |
| 1 | A file that goes whole (such as a Word file) is sent with a locked note's title in it while the preview shows the title as removed, and a key in a part the preview does not read goes too. | medium | confirmed | Repaired (s-out). New crew-core/src/outbound.rs unpacks zip parts (nested too, with size limits), comments and properties, and joins words split into runs. A file with a key or a locked or closed title anywhere it can be read is refused with what to do. The page no longer says 'exactly what leaves' for a whole file and says what was not checked. |
| 2 | Moving a workspace uploads the saved model conversation of paused runs, including the full text of notes they read, although the dialog says notes stay on the Mac. | medium | confirmed | Repaired (s-out). tame() removes run and claim from every job (covers pack and take_in). Earlier revisions of jobs lose them too. |
| 3 | Words and titles of a locked note still leave the Mac through pages and Brain records that an agent wrote from it, and a move also carries locked titles typed in chats and schedules. | low | partly | Repaired (s-out). public_links::used_locked counts a confirmed locked read only, not a missing run. Send says so and wants its own tick (required in the page, enforced in deliver). Move leaves artifacts, Brain records and their sources on the Mac and names them under 'Stays on this Mac'. The person's own chats and schedules are not rewritten, as … |
| 4 | Several common kinds of keys and passwords are not cut before sending. | low | confirmed | Repaired (s-out). scrub_secrets also cuts mongodb+srv, amqp, amqps and rediss addresses, npm_ and SG. keys and Slack webhook addresses. 'Bearer <token>' and one-token assignments are not rewritten: in the send preview the line starts unticked with the reason. 'password = see the vault' stays as typed. |
| 5 | A locked title is only recognised in nearly the exact spelling, so ordinary variants are sent. | low | confirmed | Repaired (s-out). New workspace-core/src/fold.rs: composed accents, Unicode lowercase, and any run of spaces, breaks, _ - * ~ dashes or %20 counts as one space, with positions mapped back. Titles are matched both the old and the new way, and new marks use the folded form. |
| 6 | Moving the same workspace a second time fails on the server when it has more than one agent. | low | confirmed | Repaired (s-out). take_in updates first and inserts only when no row exists. No upsert, no migration. |

## What the checkers of the repairs found

Each repair was attacked again by an agent that had not built it.

- s-disk, must: Every action that answers with nothing threw in the interface (delete a file, remove or invite a person, rename a workspace and more) Now result?.full. Test server-window.test.ts 'takes an action that answers with nothing' was seen failing and now passes.
- s-disk, must: A request sent in pieces, with no size, skipped the room check, the per-person limit and the two-upload turns A signed-in change with Transfer-Encoding now answers 413, as the workspace routes already did. The test was already in the worktree without a repair; seen failing, now passes.
- s-disk, must: Capture (file, words, link, page) took bytes in without asking for room /api/capture, /api/capture/link and /api/capture/page added. Test seen failing, now passes.
- s-disk, must: A large upload that waited for its turn longer than the stall time was dropped when its turn came Only time the server spends waiting for the body is counted now. Test seen failing, now passes; the standing-still test still passes.
- s-disk, should: Under 200 MB free, pages that only read by POST were refused (tasks, records, links, forget search, meeting looks) Those read actions are on the exception list. Test seen failing, now passes.
- s-disk, should: Room check for outside tools: a JSON list of calls skipped it, reading tools of the company were refused, and it parsed oversized bodies before the value limit writes() checks few_enough first, looks at each call of a list, and treats a company tool with a use label as reading. Unit test seen failing, now passes.
- s-disk, should: After a restore a removed outside agent was still listed as a guest in its rooms The restore takes the removed agent out of room guest lists. Test seen failing, now passes.
- s-disk, should: A start refused for room sent the alert at every restart, and told the owner to open a page that was not running The refused start uses the kept once-a-day memory and has its own sentence. Test seen failing, now passes.
- s-keep, must: A restore connects a disconnected account again when another one was signed in since, for online accounts and for the company server
- s-keep, should: An invitation in the backup lets a person who was removed since join the workspace again
- s-keep, should: A model provider key the owner removed after the backup comes back with a restore
- s-keep, note: The 600-byte refusal also applies to the Mac's own folder, and a rename that crosses it trashes the old file on the other side without the new one arriving
- s-keep, note: A server start now waits for as long as a console backup or restore holds the backup lock
- s-keep, settled: A restore connects a disconnected account again when another one was signed in since (online accounts, company server, connected apps in .rain/connections) Repaired. crates/crew-core/src/keep/server.rs, keep_disconnected: an online account with a different connectedAt takes the current entry, with its watermark cleared so it reads from the start into the restored notes. The same connection keeps the backup's copy. enterprise.json takes the current file when signed out or when serverUrl or …
- s-keep, settled: An invitation in the backup lets a removed person join again, and a cancelled one comes back Repaired. Same file. New invitations() and keep_invitations(): for every workspace this server knows, a restored invitation that is not open now is deleted, and the others take the current role. A new server keeps them. The 'member' arm of delete_again also deletes invitations older than the removal, which covers a damaged database …
- s-keep, settled: A model provider key the owner removed after the backup comes back with a restore Repaired. Same function: providers.json and oauth_apps.json are taken from the current server when it has a readable one. This covers a removed key and a replaced one.
- s-keys, must: A run made by hand_over carries no outside-words or private mark, so a key reads the private Brain through room_read
- s-keys, must: Pressing Hand off on a kept answer gives it to the key
- s-keys, should: One AI tool with an old key locks out every good key from the same address
- s-keys, should: One failed read of a person's key list leaves their keys refused until somebody makes another key or the server restarts
- s-keys, should: Any signed-in member can block everybody's archive import
- s-keys, should: A question typed under a long pasted text is no longer searched for
- s-keys, note: A server window can now say "Nothing is sent from This Mac"
- s-keys, note: Browser drafts stored under the old server folder path are not found after the upgrade
- s-keys, note: On a received card a long person name pushes the program's name out
- s-keys, settled: 1 (must). A run made by hand_over carries no outside-words or private mark, so a key reads the private Brain through room_read. Repaired. New history::carry_marks (notes, readPrivate including private items used, readOutside, outsideWords through public_links::outside_words, sitesRead), called in hand_over. history::carry is carry_marks plus evidence. It is not used whole in hand_over, because a member that may not read a copied source would fail its run. …
- s-keys, settled: 2 (must). Pressing Hand off on a kept answer gives it to the key. Repaired. take_over calls public_links::outside_words when the earlier run has outsideWords. This also makes the new run "Ask me first", which follows the decision that the mark carries everything with it.
- s-keys, settled: 3 (should). One AI tool with an old key locks out every good key from the same address. Repaired. The key is looked up first. key_turn and wrong_key apply only to a key that nobody holds.
- s-keys, settled: 4 (should). One failed read of a person's key list leaves their keys refused until another key is made or a restart. Repaired. door/layout.rs keeps who could not be read, logs how many, and reads only those again when a key is not found.
- s-keys, settled: 5 (should). Any signed-in member can block everybody's archive import. Repaired. The body is streamed to an unnamed file in the state folder (60 s without data, 600 s in all, same size limit) before the one-at-a-time unpack turn. One upload per person at a time, a second one gets 409. Both turns are held until the unpack work ends. AppState has one new field, arriving. I replaced the builder's uncommitted …
- s-keys, settled: 6 (should). A question typed under a long pasted text is no longer searched for. Repaired. The bound stays. When there are more than 200 different words, half are taken from the end of the text and the rest from the start, in order. The end of a long message is searched again. A short question under a long unrelated paste still finds nothing; that would need a ranking change, which I did not make. I removed the …
- s-out, must: A key in a UTF-16 part, or in a UTF-16 file sent whole, still went to the company Repaired: UTF-16 with a byte order mark is decoded. Test door to_company::a_whole_file_is_looked_into_however_its_parts_are_written, seen failing, now passes.
- s-out, must: An XML part that starts with a byte order mark was not joined into words, so a key or title split over runs passed Repaired: the mark is skipped before looking for '<'. Same test.
- s-out, must: A locked title written as R&amp;D inside a tag (a sheet name) was sent Repaired: XML is searched with its entities read, tags included. Same test.
- s-out, should: The page claimed to have looked inside a file with an embedded object, and said nothing for a PDF that reads as text Repaired: a part that is not text, a picture, a font or printer settings, and any PDF, now gets a 'go too, and were not checked' sentence. Same test.
- s-out, must: A Brain record made from a page written from a note that is locked now still moved and sent without a tick Repaired: the runs of the page or file behind a record or source count too. moving::what_an_agent_wrote_from_a_note_that_is_locked_now_stays_and_is_named now passes. Send uses the same function.
- s-out, must: The new SG. key rule rewrote ordinary text, which is also what gets stored in notes Repaired: only the SendGrid shape is cut (22 characters, a dot, 40 or more). removes_every_known_key_and_leaves_words_alone now builds its SG. sample in that shape; I changed that test on purpose, since it had started expecting any SG.+28 characters to be cut.
- s-out, should: Sent list called a file 'Locked or deleted here' when it was only refused by the new whole-file check, and could show a title naming a locked note Repaired: the list no longer looks inside files (also less work per page load) and cleans the kept title. to_company::a_file_sent_before_a_note_was_locked_is_still_listed_as_a_file_that_is_here passes.
- s-out, should: Kept versions got the same title again on the third send Repaired: later ones are numbered. sent::versions_kept_one_after_another_keep_names_of_their_own passes.
- s-out, note: An updated Mac cannot send to a server built before 'area' and 'slot' (unknown fields are refused) Left. If such a server runs anywhere, update it with the Mac or raise CONNECT.
- s-out, note: Locking a note between preview and Send asks for a tick the open dialog does not show Left.
- s-out, note: Checking a very large whole file with locked notes may be slow and memory hungry Left.
- s-out, note: A title that loses characters when folded also hides the bare word (such as _draft hiding draft) Left.
- s-people, must: A line taken out of its source is still shown to a colleague who had a model read it
- s-people, must: Pictures waiting behind work under way write a 'send started' record on every worker turn for sends that never happen
- s-people, should: The People screen still makes a link for somebody who already has a password, and that link now joins nothing
- s-people, note: An admin cannot cancel or renew an invitation that their own list shows as a member's
- s-people, note: A link still takes every invitation open when it was made, at whatever role the invitation has when Join is pressed
- s-people, note: A manager's 'Forget for everybody' still strips later changes in rooms the manager is not in
- s-people, note: A refused inbox sort leaves a 'send' record and the items are never sorted
- s-people, note: Model settings without a provider answer ok and save nothing
- s-people, note: The version check against old pages exists for limits only
- s-people, note: A comment in the route table is no longer true
- s-people, settled: A line taken out of its source is still shown to a colleague who had a model read it Repaired. The past query in crates/crew-core/src/records.rs now also requires, for a shared record (store='knowledge'), that the reader owns the record. It is applied on reading, so rows already in claim_past are covered too. Nothing is reassigned to the record's owner. Notes and meetings are unchanged.
- s-people, settled: Pictures waiting behind work under way write a 'send started' record on every worker turn for sends that never happen Repaired. The reservation map is now part of Config (company_limits::UnderWay), read by both the meter and holds(). A held picture is skipped and the next person's is picked. holds() lets go of the lock before it reads the database. The inbox check uses the same holds(). One line each added in store.rs and crew/launch.rs.
- s-people, settled: The People screen still makes a link for somebody who already has a password, and that link now joins nothing Repaired. Invite and Renew in people.js first read door/people. For somebody who has a password they make no link and say the invitation waits in their app. The invite dialog says so beforehand. New link stays for a lost password. join.js says 'Set password' instead of 'Join' on a link that joins nothing. docs/admin.md has one added …
- s-read, should: Each update of Mercury re-read every attached file, and could drop the words Apple's reader had found in scanned PDFs Repaired. Only an entry for a file that could not be read carries the version; words that were read keep the plain file stamp. The test above now passes and also checks that the failed file is tried again.
- s-read, should: Attaching a PDF that the Mac can still read said it was damaged and its words could not be read Repaired. For a PDF the first reader calls damaged, problem() now asks the same path the index uses. The test passes.
- s-read, should: Any member could make the server hold 1 GB in memory with a ZIP of a few megabytes through the vault import Repaired. One file is at most 200 MB (the most a ZIP itself may be); a larger one is left out and named. The test passes. This import is still parsed in the main process, with that limit.
- s-read, note: A note attachment's reason for not being read is shown only once, when it is added Left. The brief asks for it at the file; that needs a stored field on the attachment and a change to the list.
- s-read, note: Waiting for one of the two reading places has no time limit, and some callers wait inside a database write transaction Left.
- s-read, note: The Health app export ZIP is still opened in the main process Left. It departs from the decision that every packed format is read in the second process.
- s-read, note: A file that was once too slow stays refused until a restart, also when the person presses try again Left.
- s-read, note: Two edge cases of the limits: a large image-heavy PDF on a server, and a very slow first hand-over Left.
- s-read, note: A file that crashes the reader leaves a macOS crash report Left.
- s-step, must: A yes for one note's lock destroyed the deleted copy of another note Repaired: the trash is cleaned for the open note's own id only. The test passes, and so does a_lock_that_gives_a_note_a_new_id_leaves_nothing_open_in_a_trash_either. The close() half is fixed by the same rule but has no test of its own.
- s-step, must: A server could move words to another id, then lock that id and destroy them Repaired: when the arriving note has another id, the old file also goes to the trash. Test passes.
- s-step, must: A rename by the server took away the protection of words written on this Mac Repaired: versions.rs note_moved carries 'written here' to the new name. Test passes.
- s-step, must: Lines that look like a password were lost for good when the server replaced or renamed a note Repaired: text replaced by another computer is kept whole in the history. The person's own saves are still blanked as before. Test passes. Trade-off for the lead: such a line now stays readable in that note's history until the note is locked or the history is forgotten.
- s-step, should: A server could make its own words count as written here by changing the id and back Repaired: the arrival mark is looked up under the old id and the new one. Test passes.
- s-trust, must: A server can still destroy notes for good by claiming they were locked
- s-trust, must: A locked note's words still reach the model through a memory made from an attached or reference page
- s-trust, should: A page made from a note that is locked now can still be attached and goes to the model
- s-trust, must: A run asleep until the person writes can now stay asleep although they write
- s-trust, must: After a folder is renamed elsewhere, one ordinary deletion waits for a yes for a day
- s-trust, should: An address in a schedule task the model wrote still counts as typed by the person
- s-trust, should: A server can still write files into another note's attachments, outside the chosen folder
- s-trust, should: One message from outside keeps every later run of that schedule at 'Ask me first', for good
- s-trust, note: Asking for something different does not carry the outside-words marks
- s-trust, note: The sign-in timing test failed once in the full run
- s-trust, settled: 1. [must] A server can still destroy notes for good by claiming they were locked (both roads) Repaired. Both roads now wait for the person's yes on this Mac (new Deletions.locked). The arriving content is read to see whether it says it is locked, and attachments of a held note are held with it. 'Keep them' leaves them on this Mac and sends nothing. The in-step page lists them and the confirm dialog says they are removed for good. …
- s-trust, settled: 2. [must] A locked note's words still reach the model through a memory made from an attached or reference page Repaired. readers::given() follows evidence, fileVersions, citations, pageTarget, attachments and a new readFrom list. model_run records the reference pages in readFrom. Hand-overs, carried runs and mail copy it on, take_over refuses a run that is behind a locked note, and public pages follow the same list. Each run and item is looked at …
- s-trust, settled: 3. [should] A page made from a note that is locked now can still be attached and goes to the model Repaired. A file for which readers::kept_back is true is refused: 'A note behind that file is locked or closed, so agents cannot read it.'
- s-trust, settled: 4. [must] A run asleep until the person writes can stay asleep although they write Repaired. Model-written jobs are left out in the SQL, so the first row found is the person's own message.
- s-trust, settled: 5. [must] After a folder is renamed elsewhere, one ordinary deletion waits for a yes for a day Repaired. hold() returns the deletions it counted as going without a question (Plan.unasked) and only those are recorded.
- s-trust, settled: 6. [should] An address in a schedule task the model wrote still counts as typed by the person Repaired. A schedule whose task the lead's card set or changed, or that came from an imported file, is marked 'written', and its runs get typed="". Saving the schedule in the form clears the mark. I changed the checker's assertion: a refused sleep is also stored as wait=sleep with sleep.failed and wakes at once, so it now asserts that no …
- s-trust, settled: 7. [should] A server can still write files into another note's attachments, outside the chosen folder Repaired. An attachment is accepted only when 'of' is a listed note of the folder and the path is in that note's own attachment directory. The Mac also leaves out directories that belong to its notes outside the folder, as the server side already did.
- s-trust, settled: 8. [should] One message from outside keeps every later run of that schedule at 'Ask me first', for good Repaired. A run of a schedule that no outside message started is not given turns marked outsideWords, so it reads none of those words and stays unasked. A run that a message from outside started is as before, and so is a person's chat. The second point of the finding (typed 'Run X' after a file read) is not changed.
- s-words, must: Switching off the owner of a team room stopped colleagues' running work in that room Repaired: ended_with skips rooms, as regroup already does. Test others::a_switched_off_owner_of_a_team_room_stops_nobody_elses_work_in_it, seen to fail, passes.
- s-words, should: A shared agent's stop points and job title could change with no notice Repaired: the digest holds name, title, purpose, instructions, rules, the stop points as told, and skills (name and skills not tested on their own). Test others::a_colleagues_agent_says_so_for_everything_it_is_told.
- s-words, should: A scheduled run used up the 'changed since you last used it' notice before the person saw it Repaired: a scheduled run counts only while the person never sent one. All agents are now read in one pass over the person's runs, instead of one query per colleague's agent. Test others::a_schedule_that_ran_by_itself_does_not_use_up_the_notice.
- s-words, should: Second line of a colleague's room note read as the person's own words Repaired: a colleague's note is put on one line. Test others::every_line_of_a_colleagues_room_note_stays_theirs, seen to fail, passes.
- s-words, note: The join with the newer tony/join-all will conflict in board.rs Left for the lead. Upstream changed the CASE in the tick query. Keep upstream's CASE and add this branch's NOT EXISTS condition for switched-off owners.
- s-words, note: A send that its tool name does not show can still run with no card on Just do it Left: detection by name cannot be complete, and widening it changes card wording for other tools.
- s-words, note: 'Show again' on a screen card sends a model-written title as the person's typed message Left: job.send has no way to say that words were composed. The person sees the message in the chat.
