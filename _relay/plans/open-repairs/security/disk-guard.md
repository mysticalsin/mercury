# disk-guard

## 1. Any member can fill the server's disk: uploads have no free-space check and no quota, and 'copy file' adds a whole new file for a request of about 75 bytes.

Verdict: confirmed, severity high

Who: 3: a normal member with a browser session. A member of another workspace (2) can do the same from their own workspace.

Proof: Ben uploaded one 5,000,000-byte file (POST /api/w/<Studio>/upload, 200). Then 20 x POST /api/w/<Studio>/action/artifact.copy {"id":..,"version":1,"name":"c0.bin"}: all 200 in 0.76 s. workspace.sqlite went from 5.7 MB to 105.8 MB. GET /api/w/<Studio>/storage: uploads 105000000. Nothing was refused and no limit exists in the code. Upload also kept answering 200 while the server itself was refusing backups for lack of room (see the backup finding).

Where: crew-core/src/library.rs:54 (store_upload inserts with no check); library.rs:318-335 (copy re-inserts the content); brain_files.rs:608 (second insert, by reading)

Harm: At the rate measured on this Mac (about 130 MB/s) the 10 GB disk of render.yaml and fly.sh fills in under 2 minutes; a small host will be slower. With a 100 MB source file that is about 100 tiny requests. By plain upload at 100 Mbit/s it takes about 13 minutes. The files are private to the member, so the owner cannot see or delete them, and the storage page shows each person only their own use.

Repair (first agent): One reserve and one quota. Refuse new content with 507 when free space is under the reserve, at least what the next backup needs (3 x data + 100 MB, see keep/server.rs:244). Put the check where bytes enter: store_upload, the brain_files insert, and the notes writers (attachments, import, step file, /mcp). Add a per-person byte limit the owner can set. Test: with an injected free-space value below the reserve, upload and artifact.copy both answer 507, while delete and sign-in still work.

Second agent: Own box, port 48325. Ben uploaded 5,000,000 bytes (200). Then 20 x action artifact.copy with a 69-byte body: all 200 in 0.79 s (126 MB/s). workspace.sqlite reached 105,844,736 bytes. Ben's storage page shows uploads 105000000. Ana, the owner, sees 0. Cem in Lab: upload and 5 copies all 200, and Ana (owner of Lab) again sees 0. Ben's upload still answered 200 while backups were refused with 507. Note attachments have no check either: a 5 MB attachment (201) plus note duplicate (201) added 10,000,577 bytes to data/people, and Ben's storage page does not count them at all. On a real 48 MB test volume, uploads went on until free space was 0. By reading: the only free-space checks are for backups, restore upload and folder copying (folder_sync.rs:130), and nothing guards uploads.

Speed on the 10 GB disk of render.yaml and fly.sh: about 100 copies of a 100 MB file fill it, which takes 80 s at this Mac's rate and about 5 minutes at an assumed 35 MB/s. Plain upload at 100 Mbit/s takes about 13 minutes. The daily database copies (see alsoFound) roughly halve the bytes needed once they run. What then breaks: database writes, then sessions and sign-in, then restart (finding 2). Backups and updates break much earlier (findings 3 and 4).

Repair (second agent): One shared room check at every place where bytes enter (store_upload, the brain_files insert, note attachments and duplicate, import, step file, /mcp). Refuse with 507 unless free >= about 2 x new bytes + a fixed reserve (the existing KEEP_FREE of 2 GB, launch.rs:96, or a share of the disk). The factor 2 is needed because the database and its WAL both take the bytes. Do not set the reserve at 3 x data + 100 MB as proposed: on a 10 GB disk that stops all uploads at about 2.5 GB of data or less. A per-person limit is a fairness decision on top and is not needed to stop the outage; if added, it must also count the notes folder. Test: with injected low free space, upload, copy and attach answer 507, while delete and sign-in work. crates/crew-core/src/library.rs:54-73 and :318-335; crates/crew-core/src/brain_files.rs:608; POST /api/notes/{id}/attachments (local-brain-server/src/vault_routes.rs:324) and note duplicate

## 2. When the database can no longer grow, everybody is signed out within a minute, nobody can sign in, the owner cannot open the status page, /healthz still says ok, and a restart is refused.

Verdict: confirmed, severity high

Who: 3: any member who fills the disk. Also plain growth over time.

Proof: Simulated without filling the disk: a second server of mine whose files could not exceed 16 MB (RLIMIT_FSIZE, SIGXFSZ ignored). Ben uploaded until POST upload answered 500 'The local database could not complete this request.' Straight after: GET /api/session 200. 65 s later: GET /api/session for Ana and Cem 401 {"detail":"Sign in to continue.","signIn":true}; GET /api/admin/status as Ana 401; POST /api/door/sign-in (Cem, right password) 500; GET /healthz 200 'ok'. After stopping it and starting again with the same limit: it exited with {"refused":"The local database could not complete this request."}. The log said 'database: disk I/O error'; a real full disk reports SQLITE_FULL, which takes the same code path.

Where: local-brain-server/src/door/checks.rs:94 (`session(..).ok()?` turns any database error into 'signed out'); crew-core/src/sign_in.rs:594-599 (reading a session fails when the last-used time cannot be written); door/checks.rs:314 (healthz always ok); door/mod.rs:258 and 271 (start must write)

Harm: Total outage that looks like a sign-in problem. The host sees a healthy service and does nothing. The one page that would explain it is closed to the owner. A redeploy or restart leaves a server that does not come back until the disk is enlarged.

Repair (first agent): Make noting the last use best effort (log and carry on), and have visitor() answer 5xx, not 401, when the lookup itself fails. Keep disk back for the database (the reserve in the first finding, or a ballast file released in an emergency) so that start and sign-in can still write. Test: add a trigger that makes UPDATE on sessions fail, move the clock 2 minutes, and assert that GET /api/session and /api/admin/status still answer 200.

Second agent: Reproduced with a real full filesystem instead of a file-size limit: a 48 MB HFS+ image of my own (created and mounted outside the sandbox, detached afterwards), fresh company, data folder on it. Ben uploaded 9 x 5 MB, then 500; free 0. At once: sessions still 200. After 65 s: Ana and Cem 401 'Sign in to continue.', admin/status as Ana 401, new sign-in 500, /healthz 200 'ok'. Ben followed at his next last-used write. The log says 'database or disk is full'. Restart: exit 2 with {"refused":"The data folder can't be written to. Give it to the user Mercury runs as."}, which sends the host after the wrong cause.

Limit of the claim: when instead one oversized upload failed (20 MB stored, then 30 MB refused), free was also 0, but sessions, sign-in and a small page write kept working, because the failed transaction's 27 MB WAL was reused. Restart was still refused. So the sign-out depends on how the disk filled. The refused restart occurred both ways.

Repair (second agent): (1) Noting last use is best effort. (2) visitor() answers 5xx, not 401, when the lookup fails for any reason other than 401. (3) writable() says 'the disk is full' for no-space errors. These three keep people signed in and explain the refusal, but do not by themselves guarantee a start: set_address writes at every start (sign_in.rs:321-326). So also keep the room reserve of finding 1, or a ballast file that is released at start. Test: the proposed trigger test on UPDATE sessions, plus a writable() case that returns a no-space error. local-brain-server/src/door/checks.rs:94 (.ok()? turns any database error into signed out); crew-core/src/sign_in.rs:594-599 (last-used write fails the read); door/start.rs:83-90 (writable() probe, the actual source of the refused restart, with the misleading sentence), called at door/mod.rs:415; checks.rs:314 (healthz)

## 3. Once the data is bigger than about a third of the free disk, the next Mercury update refuses to start.

Verdict: confirmed, severity medium

Who: 3: any member who uploads enough. Also honest use.

Proof: On a copy of my box I put the database back to an older schema (dropped session_copies and its migration row). Control: it started and updated. Same database with one sparse file (a length, no blocks) of half the free space in data/company: start printed {"refused":"There is not enough free room on the disk for a backup: 33.7 GB are free and about 51.0 GB are needed. Make the disk larger."} and exited. A second try gave the same.

Where: local-brain-server/src/door/mod.rs:244-247 (backup before an update, error propagated with `?`); crew-core/src/keep/server.rs:242-260 (needs 3 x data + 100 MB)

Harm: The owner presses Deploy and the server stays down until the disk is enlarged or the old version is rolled back. On a 10 GB disk about 2.5 GB of data is enough, and less when older backups are already on it. Security fixes cannot be installed meanwhile.

Repair (first agent): Do not refuse the start only because the big archive does not fit. The update already works on a copy and keeps the old file (store.rs update), which needs about the database size. Start when that much is free and show the missed backup on the status page. Test: Door::start on an outdated database with make_with_room reporting less than 3 x data but more than 1 x still starts.

Second agent: On a copy of my data I removed session_copies, its trigger and the sign_in_copies migration row. Control: started and updated. With a sparse file of half the free room in data/company: exit 2, 'There is not enough free room on the disk for a backup: 32.0 GB are free and about 48.1 GB are needed.' The same on a second try, with the table still absent, so nothing was changed. After removing the file it started. SERVER.md S10 does write that an update makes an archive first and that the old version still starts when something fails; both hold. What the plan does not say is that one member's uploads can thereby block every update. Deleting files does not help, because the database file does not shrink. Medium rather than high: nothing is lost, the old version still runs, it needs an update to arrive, and a larger disk fixes it.

Repair (second agent): Starting without the archive, as proposed, contradicts the written S10 rule, so that needs the owner's decision. It is defensible because store.rs:604 already keeps the old database file, but that copy does not cover notes or company files. Without changing the rule: stop uploads early enough (finding 1) and show on the status page, before anyone presses Deploy, that the next update cannot make its backup. If the rule is changed, use an explicit one-time owner setting rather than a silent skip. local-brain-server/src/door/mod.rs:243-248; crew-core/src/keep/server.rs:242-260

## 4. Backups stop long before the disk is full while uploads go on, old backups are never cleared while they fail, and deleting files does not bring backups back.

Verdict: confirmed, severity high

Who: 3: any member. Also honest use, because kept backups multiply the data.

Proof: With a sparse file of half the free space in data/company: POST /api/admin/backup and /backup/check answered 507 'not enough free room ... 33.9 GB are free and about 51.2 GB are needed', while Ben's upload right after answered 200. Then, with real files: after Ben deleted all 21 files, storage showed uploads 0 and the new backup was 19 KB, but workspace.sqlite stayed 105,844,736 bytes, the figure room() multiplies by 3. By reading: prune runs only after a successful backup (keep/server.rs:447), and I found no command or button that removes backups.

Where: crew-core/src/keep/server.rs:242-260 and 439-452; no VACUUM of the live database anywhere on the server

Harm: Nights pass without a backup while the server otherwise looks normal; a later crash loses everything since. Up to 7 daily and 4 weekly archives are kept beside the data, so on a 10 GB disk backups fail at about 2.5 GB of files with no older archives, 0.9 GB with seven of that size and 0.66 GB with eleven. A member who uploads and then deletes leaves it broken; only a larger disk or hand-deleting files helps.

Repair (first agent): Stop uploads at the same number the backup needs, so the promise holds. Size the need from used pages (page_count minus freelist_count) instead of file length, and prune surplus old archives (never the last checked one) before refusing. Test: fill, delete, then make_with_room with room for the live data succeeds; with free space under the need, upload answers 507.

Second agent: Sparse file sized so the backup would fit only if the database were small: POST /api/admin/backup and /backup/check answered 507 (34.4 GB free, 34.5 GB needed), and Ben's upload right after answered 200. Ben then deleted all 22 files (all 200): storage shows 0, workspace.sqlite stays 105,844,736 bytes, backup still 507. By reading, prune runs only after a successful backup (keep/server.rs:439-449), and neither the routes nor the CLI (now, list, verify) removes backups. The thresholds are worse than reported because the daily database copies also take room. On 10 GB the limit is about 9.9/(4 + daily copies + archives) GB of data: about 1.6 GB on day two and 0.5 to 0.6 GB with 5 copies and 7 to 11 archives, assuming files that do not compress. An update would compact the database, but it is refused by the same check.

Repair (second agent): Size the need from used pages (page_count minus freelist_count), count the workspace.sqlite.backups folder as used room, and stop uploads before the disk reaches the point of no backup. Do not prune archives below the 7 daily and 4 weekly to make room: a member who fills the disk could then push out the good backups. Test: fill, delete, then make_with_room with room for the live data succeeds. crew-core/src/keep/server.rs:242-260 and :435-452; crew-core/src/keep/mod.rs:426-446

## 5. The promised alert web address does not exist, and nothing warns that the disk is filling before backups have already failed.

Verdict: confirmed, severity medium

Who: Nobody has to attack; it makes findings 1 to 4 go unnoticed (3).

Proof: GET /api/admin/alert, /alerts and /warnings as Ana answer 404. The server's flags (door/mod.rs, struct Flags) and environment settings have no alert address, and the door makes no outbound call of that kind (by search). The status answer carries a bare 'free' number with no threshold, and the screen prints it as 'Free room on this server'. The only red line seen is the backup's own error after a backup has failed. /healthz answers 'ok' in every state above. docs/hosting/what-to-do.md:6 says Mercury says so 'before it is too late'.

Where: _relay/plans/brain-and-backend/SERVER.md:153; local-brain-server/src/door/backup.rs:61-67; apps/desktop/src/shell/server-backup.js:46; door/checks.rs:314

Harm: An owner who does not open Settings, This server, learns of a full disk, a failed backup or a failed check only when people are locked out. The plan and the hosting guide tell them otherwise.

Repair (first agent): Add an optional MERCURY_ALERT_URL that gets one short line (no names or paths) when a backup or its check fails or free space drops under the reserve, and a red line on the status page at the same threshold. Or else correct SERVER.md:153 and what-to-do.md:6. Test: with a small pretend listener and injected low free space, exactly one line arrives.

Second agent: /api/admin/alert, /alerts and /warnings answer 404 as Ana. (/api/alerts exists but is the unrelated per-person notes feature.) Searching the flags, environment names, deploy files and server source finds no alert address or outbound notice. admin/status returns version, address, free, people, backup; server-backup.js shows 'Free room on this server' with no threshold. The only red text is the backup error after a failure. /healthz said 'ok' with the disk completely full. The page leaks nothing: 401 without sign-in, 403 for Ben and Cem, and /healthz says only 'ok'. The status page also shows nothing about the certificate or a crash loop, which the same plan row names. what-to-do.md says Mercury warns 'before it is too late', which is false.

Repair (second agent): A red line on the status page when free room falls under the upload reserve or the next backup's need. Then either an optional MERCURY_ALERT_URL, set only by the host's environment, sending one line without names or paths, or correct SERVER.md:153 and what-to-do.md. The alert must fire while there is still room, because a full server cannot restart. _relay/plans/brain-and-backend/SERVER.md:153; local-brain-server/src/door/backup.rs:61-67; apps/desktop/src/shell/server-backup.js:46-58; docs/hosting/what-to-do.md (first section, step 2)

## 6. Each upload is held whole in memory with no limit on how many arrive at once, so one member can likely get a small server killed.

Verdict: confirmed, severity medium

Who: 3: a member sending a few large uploads in parallel.

Proof: A fresh server of mine peaked at 31 MB of memory when idle. Four simultaneous 40 MB uploads by Ben (all 200) took it to 299 MB. The kill itself is calculated, not shown: at the same ratio three to four 100 MB uploads exceed the 512 MB of the plan in deploy/render.yaml.

Where: local-brain-server/src/crew/files.rs:89-112 (whole file into a Vec) and 114-119 (the two-reader limit is taken only after the file has arrived)

Harm: The server is killed and restarted, ending open streams and running work for everyone. It can be repeated at will.

Repair (first agent): Take an upload permit before reading the body (one or two at a time, 503 otherwise), or stream to a temporary file in the data folder. Test: with the permits held, a further upload is refused before its body is read.

Second agent: Own box, memory footprint of my server process on macOS. Idle 14 MB. 8 uploads by Ben that each sent 30 MB and then stalled: 258 MB, still 261 MB after 60 s, with no timeout and nothing written to disk. 4 parallel 40 MB uploads: peak 263 MB. One single 99 MB upload peaked at about 305 MB, and one copy of a 99 MB file at 300 MB. So a few stalled 100 MB uploads pass the 512 MB of render.yaml without using any disk. The kill itself is calculated, not shown, and Linux memory use may differ. By reading, the two-reader permit is taken only after the whole file has arrived.

Repair (second agent): Take a small upload permit before reading the body, and give the body an idle or total timeout. Without the timeout, two stalled uploads would hold the permits and block everyone, so the proposed permit alone is not enough. Streaming to a temporary file is the fuller fix. The copy action also loads the whole file and should share the limit. Test: with permits held, a further upload is refused before its body is read, and a stalled one is dropped after the timeout. local-brain-server/src/crew/files.rs:89-112 and :114-119

## 7. Every member can read the server's exact free disk space.

Verdict: not judged yet, severity note

Who: 3: any member.

Proof: GET /api/w/<Studio>/storage as Ben returned {.."total":105007281,"free":34283520000,..}.

Where: crew-core/src/storage.rs:75-77

Harm: Small: it tells someone filling the disk how much is left.

Repair (first agent): On a shared server, leave 'free' out for people who are not the owner. Test: a member's storage answer has no free figure.

Second agent: 

Repair (second agent):  

## Also: The server also keeps up to five full, unsealed daily copies of the database on the same disk, made with no free-space check and not counted in the backup's need.

Severity medium, shown: True

Who: Nobody has to attack. It multiplies what a member (3) fills.

Proof: After restarting my box there was data/workspace.sqlite.backups/20261224T162606406-daily.sqlite of 105,844,736 bytes, the same size as the database, next to the 105 MB sealed archive in data/backups. By reading: it is made at every start and then daily by the worker when something changed, 5 are kept, and copies from before updates (up to 5 more) go to the same folder. room() counts only the database, company, people and .rain.

Where: local-brain-server/src/crew/mod.rs:111; crew-core/src/worker.rs:230-242; crew-core/src/backup.rs:24, :243-295 and :345-353

Harm: Disk use for the database is several times what the plan and hosting guide suggest, so uploads fill the disk and backups and updates stop much earlier. Deleted files stay in these copies.

Repair: On a shared server, keep at most one such copy (or none, relying on the sealed nightly archive), make it only when there is room, and count the folder in the status page. SERVER.md line 177 moves 'backup' to once per server, so confirm with the owner before removing it. Test: a server start with injected low free space makes no copy, and at most one copy remains after several days.

## Also: One upload that fails for lack of room takes all the free space that was left, and keeps it.

Severity medium, shown: True

Who: 3: a member sending one large upload when free space is under about twice its size.

Proof: On the 48 MB test volume: 4 x 5 MB stored, free 21,790,720. One 30 MB upload answered 500; free 0, database unchanged at 20,746,240 bytes, workspace.sqlite-wal grew from 5,253,032 to 27,017,216 bytes. It was still that size 65 s later and after stopping the server, and the restart was refused.

Where: crew-core/src/store.rs:306-307 (no journal_size_limit, nothing truncates the WAL after a failed write); crew-core/src/library.rs:72

Harm: The last of the disk goes in one request, without filling it gradually. Every other writer on the volume (notes, backups, a restart) then fails although the upload itself was refused.

Repair: Check free >= about 2 x upload size + reserve before the transaction (finding 1), and set PRAGMA journal_size_limit on the connections so the WAL shrinks again. Test: on injected low room the upload is refused before any write.
