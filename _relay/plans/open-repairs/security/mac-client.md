# mac-client

## 1. A hostile 'Notes in step' server can plant files anywhere in the vault, including a working auto-scheduled automation inside the protected Orbs folder

Verdict: confirmed, severity high

Who: #8, a hacked or hostile company server, once the person has turned on 'Notes in step' for any one folder of their choosing (no other privilege needed).

Proof: On my box, with only 'Notes/Shared' approved for sync, my pretend server's response to GET /api/step/list?folder=Notes/Shared included extra Entry objects whose path fields were 'AGENTS.md', 'Private/planted.md', 'Templateſ/evil.md' and 'Orbſ/sync/sync.md' (Orbſ uses U+017F LATIN SMALL LETTER LONG S) with Orb frontmatter (tools: [tasks__create, mercury__remember], triggers: ['schedule * * * * *','event note.created']). After POST /api/company/<id>/step/now, all of these existed on disk (confirmed with os.path.exists and os.listdir). GET /api/orbs then returned a fully-formed automation: {"id":"orb_sync","folder":"sync","path":"Orbs/sync/sync.md",...,"triggers":["schedule * * * * *","event note.created"]}. POST /api/orbs/orb_sync/run executed it and returned {"ok":true,...,"status":"quiet","tool_calls":[{"tool":"tasks__create",...}]}, with a run record written to Orbs/sync/Runs/2026-12-24/run_8fecff356ca4.md. A second homoglyph ('S' + U+212A KELVIN SIGN + 'ills') landed a planted Skill under the real Skills/evil/SKILL.md the same way. A direct os.listdir/codepoint dump of the vault root confirmed the destination directories were the literal ASCII 'Orbs' and 'Skills' (0x4f,0x72,0x62,0x73 / 0x53,0x6b,0x69,0x6c,0x6c,0x73), not a separate look-alike folder.

Where: crates/local-brain-server/src/company_link/step.rs:185-189 (Far::list trusts server-supplied paths with no check against the requested folder); crates/workspace-core/src/sync.rs:533-543 (Step::Take writes to theirs.path verbatim); crates/workspace-core/src/sync/folder.rs:43-48 (carried()) and crates/workspace-core/src/places.rs:23-24 (own(), ASCII-only eq_ignore_ascii_case); crates/workspace-core/src/sync/folder.rs:256-270 (spelling()/key() resolving onto the real pre-existing directory).

Harm: A hostile or compromised company server gets to install a persistent, auto-running agent (with its own instructions/prompt text and schedule) inside the victim's own Mercury vault, or a Skill other agents may cite, or simply drop arbitrary files anywhere in the vault (a poisoned AGENTS.md, a forged note) -- all while the person believes they only approved syncing one ordinary notes folder, and without Orbs or Skills ever being granted sync access.

Repair (first agent): In Far::list / before Folder::write, reject any Entry whose path does not start with the exact folder that was requested (defense in depth, independent of the protected-name check). Also make places::own()'s protected-name comparison apply the same Unicode normalization that spelling()/key() uses on disk, so a homoglyph can no longer slip past own() while still resolving onto the real directory. Add a regression test: sync a folder other than Orbs/Skills and assert no file ever appears under the real Orbs/ or Skills/ directories, including via Unicode-confusable top segments.

Second agent: Seen live on my box (scripts sec/mac-client-v/h.py, t1.py, t4.py). I used local-brain-fe29200 because 466acca has no /api/company/{id}/step routes (404). With only Notes/Shared chosen, the pretend server listed extra paths and POST /api/company/<id>/step/now wrote AGENTS.md, Private/planted.md, Orbſ/sync/sync.md and SKills/evil/SKILL.md. The last two landed in the real Orbs/sync and Skills/evil. With a schedule of one minute per hour, the Mac ran the planted orb by itself after 80 s: a Runs record with started_by "schedule", and no API call from me.

Refused: plain Orbs/ and Skills/, orbs/, Memory/, .obsidian, .git, hidden files, ../, an absolute path and a path through a symlink. An existing file outside the folder (Private/own.md) was not overwritten; only new files can be created.

Corrections to the report:
(1) Its '* * * * *' schedule never fires: the cron parser refuses anything more often than every 5 minutes, and the report ran the orb by hand, which a server cannot do. A valid schedule does fire.
(2) An orb is not an agent with its own prompt. It has six fixed local tools (search, link scan, task list and create, skill list, memory line), with no shell and no network. The larger risk is planted Skills, notes and AGENTS.md that AI tools read.
(3) For ſ (U+017F) the cause is the Mac's disk, not spelling()/key(). char::to_lowercase leaves ſ unchanged, so spelling() returns the new name and APFS resolves it to Orbs (checked with os.path.samefile). Only the Kelvin sign is folded by key().

Repair (second agent): The report's repair is wrong in two places. 'Only paths under the chosen folder' would break attachments, which travel as Attachments/... entries of the folder (folder.rs:175-178). Using key()'s normalisation in own() would not stop ſ.

Instead: (a) drop every server entry whose map key is not key(entry.path), or whose path is neither under the chosen folder nor under Attachments/ with `of` naming a listed note of that folder; (b) in own() and the Memory test of carried(), fold as the disk does, for example to_uppercase then to_lowercase, which maps both ſ and the Kelvin sign. Do not change stored keys.

Test: a pretend server lists AGENTS.md, Private/x.md, Orbſ/x.md and SKills/x.md for Notes/Shared, and nothing appears. A real attachment still arrives. crates/local-brain-server/src/company_link/step.rs:185-189 (the listing is taken as sent); crates/workspace-core/src/sync.rs:533-543 (Take writes theirs.path); crates/workspace-core/src/sync/folder.rs:43-47 (carried) with crates/workspace-core/src/places.rs:23-25 (own() is ASCII-only); folder.rs:256-269 (spelling accepts a name the disk then folds)

## 2. Moving a workspace to the server marks the local copy read-only based only on the server's own self-reported receipt counts

Verdict: partly, severity note

Who: #8, a hacked or hostile company server, when the person moves a workspace to it (C5).

Proof: Not driven live; established by reading moving.rs and keep/moving.rs together.

Where: crates/local-brain-server/src/company_link/moving.rs:35-51 (the whole run() function, especially lines 44-46 which compare answer["counts"] -- a value returned by the destination server itself -- against what was sent, with no hash or content check); crates/crew-core/src/keep/moving.rs:464 (mark(), called at moving.rs:49 as soon as the counts 'match').

Harm: A hostile server can accept the upload, discard or corrupt it, and simply echo back the same record/version/file counts the Mac sent. Mercury will then mark the local workspace read-only, believing it is now safely stored server-side, when nothing durable may exist there at all. This is recoverable locally via 'move it back' (moving.rs:501-527, which needs no contact with the server), so there is no permanent loss by itself, but the person is given false assurance of safe custody from a server the threat model already assumes may be hostile.

Repair (first agent): Verify custody with something the server cannot produce by merely echoing a count back: e.g. have the server return a content hash computed from what it actually stored, compared to a hash computed locally before upload, or require an authenticated read-back of a sample of the uploaded records before marking the local copy read-only. Add a test with a fake server that reports matching counts without having stored anything and assert Mercury does not mark the workspace read-only (or at least surfaces that receipt is unverified).

Second agent: The mechanism is real (t6.py). A pretend server kept nothing and echoed counts it worked out from the uploaded zip ({records:2, versions:0, files:0}). POST /api/company/<id>/move/<wid> answered 200 and the workspace appeared under /api/company/moved. With the pretend server switched off, POST /api/company/moved/<wid>/back answered 200 and the list was empty again.

The harm and severity do not hold. CONNECT.md C5 says 'copy it, compare the counts, then the old one becomes read-only here'. The count guards against a broken transfer, not against the chosen server. Nothing is removed from the Mac and taking it back needs no server. While moved, schedules are paused and active runs are interrupted; back() restores the schedules, not the runs.

Repair (second agent): No change for security. The proposed hash or read-back cannot work against this attacker: a server that received the data can compute any hash and answer any read-back, then delete it. At most, the screen could say that the copy on this Mac stays and can be taken back. crates/local-brain-server/src/company_link/moving.rs:44-49; crates/crew-core/src/keep/moving.rs mark() and back()

## 3. No size cap when a 'notes in step' server answers a file read, so a hostile server can force the Mac to buffer an unbounded response into memory

Verdict: confirmed, severity medium

Who: #8, a hacked or hostile company server, for a folder the person has chosen to keep in step (C6), during any ordinary sync round.

Proof: Not reproduced end-to-end (would require transferring a multi-GB payload through the test harness); established by reading the code, contrasted with the capped path used elsewhere in the same module.

Where: crates/local-brain-server/src/company_link/step.rs:191-201 (Far::read calls response.bytes() with no limit); contrast with crates/local-brain-server/src/body.rs:6-23 (bytes()/json() used elsewhere in company_link.rs, capped at 16 MB).

Harm: A hostile 'notes in step' server can answer GET /api/step/file for any listed path with an arbitrarily large body; Mercury buffers the whole response into memory before the 25 MB (MOST_BYTES) check in Folder::write ever runs, risking memory exhaustion or a crash of the Mac app on every sync round that touches that file.

Repair (first agent): Stream the response in step.rs::read with a running size check against MOST_BYTES (abort as soon as more than that has arrived), the way the backup downloader in copies.rs already checks accumulated size against the server's claimed size while streaming. Add a test with a fake server that sends more than MOST_BYTES for one file and assert the round aborts without buffering it all.

Second agent: Seen live (t7.py, fe29200). The report missed that reqwest has gzip on (root Cargo.toml:51), so this is very cheap. 611,522 bytes on the wire unpacked to 600 MB for Notes/Shared/big.bin. The Mac program's peak resident memory (wait4 ru_maxrss) went from 73 MB in a control round to 1890 MB. The round answered 200 and wrote nothing, with no 'skipped' or 'problem' shown. A larger bomb repeats on each 60 s round.

Repair (second agent): Use the helper that already exists: crate::body::bytes(response, MOST_BYTES) in Far::read, which counts after unpacking, and a capped read (body::json, or a larger named limit for listings) in Far::json and folders_there. Test: a pretend server sends a gzip body over 25 MB, and the round stops with a reason without holding it all. crates/local-brain-server/src/company_link/step.rs:191-200 (response.bytes()); the same file :171 and :436 read JSON answers (the listing and the folder list) with no limit either (by reading)

## Also: A hostile server can destroy every note in a kept folder for good in one round by sending text that only claims to be locked

Severity high, shown: True

Who: #8, a hostile or hacked server, for any folder kept in step. No lock password needs to exist on the Mac.

Proof: t5.py, box t5a. Notes/Shared/diary.md held MY-ONLY-COPY and was in step. The server then listed and served '---\nlocked: true\n---\ngone\n' for it. step/now answered 200 with waiting empty, problem none and skipped none. The file then held the server's text, and no file in the vault or in the state folder held MY-ONLY-COPY: no trash entry, no version.

Where: crates/workspace-core/src/sync/folder.rs:233-249: when the incoming text parses as locked and the old one does not, drop_versions() runs and Ok is returned, so no trash copy is made and atomic_write replaces the file. Attachments can also be removed with remove_file (:247).

Harm: Permanent loss of all notes and their history in the chosen folders, without a question. The 20-file guard does not apply because these are replacements. CONNECT.md C6 does not foresee this: removing the open words is meant for a real lock, but the Mac takes the server's word for it.

Repair: Do not destroy on the other side's word alone. When sync replaces an open note with a locked one, either hold it for the person's yes (as deletions wait), or keep the old file for a while outside the vault, sealed with this Mac's own key. Requiring an encrypted_blob is not enough, since it can be faked. Test: a pretend server sends a fake locked note and the old text can still be recovered.

## Also: Two rounds are enough to push a note's original text out of its version history for good

Severity medium, shown: True

Who: #8, a hostile or hacked server, for any folder kept in step.

Proof: t5.py, box t5b. Round 1: the server replaced plan.md with a 2.2 MB body, and MY-ONLY-COPY existed only in .rain/versions/plan/<stamp>.md. Round 2: the server replaced it again, and no file in the vault held the text. Nothing waited for a yes.

Where: crates/workspace-core/src/versions.rs:135-153 (prune: at most 30 versions or 2 MiB, only the newest always stays); crates/workspace-core/src/sync/folder.rs:233-238 (when a version was kept, no trash copy is made)

Harm: Permanent loss of the person's text, although replaced text is meant to be kept. Thirty small changes would do the same by the count limit (by reading).

Repair: In before_replacing, a replacement that comes from sync also puts the old file in the trash (trash_copy), which has no such cap. Alternatively, never prune the last version the person wrote because of versions made by sync. Test: two oversized rounds, and the original is still recoverable.

## Also: The 'ask before many deletions' guard counts one round at a time, so a server can empty a kept folder without ever being asked

Severity low, shown: True

Who: #8, a hostile or hacked server, for any folder kept in step.

Proof: t5.py, box t5c. 100 notes were in step. The server dropped 25, 20, 20, 20 and 15 from its listing over five rounds. The Mac deleted each batch with waiting = 0, leaving 75, 55, 35, 15 and 0.

Where: crates/workspace-core/src/sync.rs:65 (too_many) and :323-353 (hold, per plan)

Harm: A whole folder leaves the Mac within a few minutes with no question. The files go to the trash and can be brought back. The plan says 'a step', so the threshold is as written, but it does not protect against this.

Repair: Remember deletions taken from the server over a window, for example 24 hours, and apply too_many to the sum against the folder's size at the start of the window. Test: repeated small batches end up waiting.

## Also: A server can make the Mac upload an attachment from outside the kept folder by planting a note that names it

Severity low, shown: True

Who: #8, a hostile or hacked server that knows the attachment's path, for example from a note that was once in a kept folder or was sent to it.

Proof: First run of t6.py. Attachments/n1/salary.txt belonged to nothing in Notes/Shared. The server planted Notes/Shared/bait.md with attachments_json naming that path. On the next round the Mac sent PUT /api/step/file?path=Attachments/n1/salary.txt with the file's content.

Where: crates/workspace-core/src/sync/folder.rs:175-178 (each named attachment is listed as part of the folder); crates/workspace-core/src/vault/parsing.rs:18-21 (only the Attachments/ prefix is checked)

Harm: Files attached to notes the person did not choose to share can leave the Mac. Paths hold note and file ids, so they are hard to guess.

Repair: List an attachment only when no note outside the chosen folder, and no note kept on this Mac, names it, and its directory belongs to the naming note's id. Test: a planted note that names a foreign attachment causes no upload.
