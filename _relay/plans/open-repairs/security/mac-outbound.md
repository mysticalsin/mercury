# mac-outbound

## 1. A file that goes whole (such as a Word file) is sent with a locked note's title in it while the preview shows the title as removed, and a key in a part the preview does not read goes too.

Verdict: confirmed, severity medium

Who: No attacker is needed: the person sends the file. Members and admins of the company workspace (3, 4) who open it receive what the screen said was cut.

Proof: Mac app: locked the note 'Project Orion Buyout'. Uploaded memo.docx with that title and a 'private:' line in the body, and a made-up ghp_ token plus the title in word/comments.xml. POST /api/company/preview {kind:file} answered lines 'Memo about a locked note' and 'private: I am leaving in March', keys [], whole memo.docx, with only a note about private lines. POST /api/company/{id}/send answered 200 'new'. Unzipping the recorded upload: word/document.xml holds 'Project Orion Buyout'; word/comments.xml holds the title and the ghp_ token.

Where: crates/local-brain-server/src/company_link/sending.rs:269 (title removed only from the extracted text), 283-306 (original bytes sent; the key check runs over the still-compressed bytes at 297)

Harm: The title of a locked note, and keys in comments, hidden parts or other unread parts of an Office file or similar, reach the company server, although the person was shown that the title was taken out.

Repair (first agent): In preview(), for a whole file, unpack every part (zip entries, PDF streams) and run the locked-title and key checks on each, plus the extracted text. If anything is found, refuse as for keys, and never show a replacement in lines that cannot be applied to the bytes. Test: a docx with a locked title in the body and a token in a comment must be refused.

Second agent: Reproduced on my own box (Mac app fe29200, server b4fcd38, recording proxy; sending.rs is the same in both). Made memo.docx with the locked title and a 'private:' line in the body, and a made-up ghp_ token plus the title in word/comments.xml. POST /api/company/preview answered lines 'Memo about a locked note' and 'private: I am leaving in March', keys [], whole memo.docx. Send answered 200 'new'. Unzipping the body on the wire: document.xml holds the title; comments.xml holds the title and the token. A .json file does not show this: it is treated as text, and the title was replaced in the bytes sent. No plan sentence allows it (CONNECT C2: keys are cut and shown as cut).

Repair (second agent): For a whole file: (1) never show a replacement that cannot be applied to the bytes; if without_locked_titles changed the title or extracted text, refuse and say why (a common note title such as 'Budget' will block files, so the message must name the reason); (2) for zip containers (docx, xlsx, pptx), unpack each entry within a size limit and run both the key and locked-title checks; (3) for formats that are not unpacked (PDF, images, non-UTF-8 text), replace 'This is exactly what leaves' with a sentence saying comments, hidden text and properties go too and were not checked. Test: a docx with the title in the body and a token in a comment is refused. crates/local-brain-server/src/company_link/sending.rs:268-269 (titles replaced only in the title and extracted text), 289-305 (original bytes go; the key check at 297 reads the still-compressed bytes); apps/desktop/src/shell/company-send.js:57 says 'This is exactly what leaves this Mac' for whole files too

## 2. Moving a workspace uploads the saved model conversation of paused runs, including the full text of notes they read, although the dialog says notes stay on the Mac.

Verdict: confirmed, severity medium

Who: No attacker is needed: the owner presses 'Copy and move'. The text then sits on the company server and in its backups, where a hacked server (8), or someone with the data and the key (9), can read it.

Proof: Mac app: note 'Diary' with the marker NOTEBODY-PRIVATE; an agent run did read_note then ask_user and was waiting. GET move plan says 'Notes, tasks and meetings in your notes folder: send them one by one'. POST /api/company/{id}/move/{ws} answered 200 (21 records). The uploaded records/entries.json has a job with status cancelled whose run.transcript holds a tool_result 'Diary\n\nNOTEBODY-PRIVATE: my own note, stays on this Mac.'. The same text is in data/workspace.sqlite of my server.

Where: crates/crew-core/src/keep/moving.rs:110-150 (tame cancels the job but never removes 'run'), used at 188 and 336. Views (jobs.rs:38) and exports (exports.rs:224) do strip it.

Harm: Whole private notes, the earlier turns of that chat and whatever other tools returned to the run are copied to the company server without being listed or shown.

Repair (first agent): In tame(), remove 'run' and 'claim' from every job, whatever its status; this covers both pack and take_in. Test in crew-core/tests/moving.rs: a waiting run whose saved conversation holds a marker; the packed archive and the server database must not contain it.

Second agent: Reproduced. Note 'Diary' with a marker; run did read_note then ask_user and was waiting; the Mac view had no 'run'. Plan said notes stay. The uploaded records/entries.json had the job with status cancelled and data.run.transcript.messages[2].blocks[0].content holding the whole note. With a matching server build the move answered 200 and the marker was in plain text in data/workspace.sqlite-wal, so the data disk alone is enough to read it (no key needed). Server views and exports strip 'run', so other members do not see it through the app. Limit: only unfinished runs (finished runs drop 'run', jobs.rs:144), and locking a note first fails the waiting run that read it, which I saw.

Repair (second agent): In tame(), remove 'run' and 'claim' from every job whatever its status, and mark the record changed so cut() writes it back. This covers pack and take_in. Test in crew-core/tests/moving.rs: a waiting run with a marker in its transcript; neither the archive nor the server database holds it. crates/crew-core/src/keep/moving.rs:110-150 (tame cancels the job but keeps 'run'), applied at 188 (cut) and 336 (take_in)

## 3. Words and titles of a locked note still leave the Mac through pages and Brain records that an agent wrote from it, and a move also carries locked titles typed in chats and schedules.

Verdict: partly, severity low

Who: No attacker is needed: the person sends or moves. Members and admins of the company workspace (3, 4) receive records shared there; a move puts everything on the server.

Proof: Mac app: an agent read the note 'Falcon Layoff Plan' (body SECRETBODY-FALCON), saved a page and a Brain suggestion from it, then the note was locked. The Mac then shows those runs' results as 'This used a note that is locked now'. Preview and send of the page answered 200; the uploaded file decodes to 'Summary of a locked note: SECRETBODY-FALCON forty people leave on 3 May.'; the Brain record sent 'a locked note: SECRETBODY-FALCON ...'. Move: the archive's artifact, knowledge and source rows hold 'Falcon Layoff Plan' and SECRETBODY-FALCON unchanged, 'Project Orion Buyout' (another locked note) stays in job, schedule and page text, and GET /api/w/{ws} on the server shows SECRETBODY in the record 'Headcount'.

Where: crates/local-brain-server/src/company_link/sending.rs:231-262 (from_store has no check of which runs wrote the item); crates/crew-core/src/keep/moving.rs:154-155 (only job rows are withheld). Publishing has the check: public_links.rs:268 and 300.

Harm: Content of a note the person has locked reaches the company server. On a move nothing shows it, and the locked titles travel in full.

Repair (first agent): Make public_links::hidden usable from both places. from_store refuses an item whose writing runs read a locked note; cut() leaves such pages, records and their sources behind and names them under 'Stays on this Mac'. Run the locked-title replacement over moved text as well. Test: lock after an agent wrote a page; send refuses and the move archive holds neither title nor body.

Second agent: The mechanics are true. After locking 'Falcon Layoff Plan' the run's result was withheld, but preview and send of the page and of the Brain record went through with the body marker on the wire, and the move archive held title and body in the artifact, source and knowledge rows. Overstated: on Send the preview shows the exact lines, including the marker, so the person sees the content and chooses to send it; only its origin in a now locked note goes unsaid. Titles typed in chats and schedules are the person's own words. The Mac itself still shows the Brain record text after the lock, and the unlocked copy withholds only job rows (keep/content.rs), so this is how the product treats derived items elsewhere, apart from publishing. On a move the items land as the mover's private items. The plan does not decide it either way.

Repair (second agent): Send: run the publish-style check (writing runs that read a locked note) and refuse or show a clear warning. Move: leave behind artifacts and sources written by such a run (knowledge follows its source through source.job; cut() already drops records of a dropped source) and name them under 'Stays on this Mac'. Withhold only on a confirmed locked read, not on hidden()'s 'cannot check' case, or pages whose run was deleted stay behind. Do not run the title replacement over moved text: it would permanently rewrite the person's own chats and schedules on the server, and unlocking could not restore them. crates/local-brain-server/src/company_link/sending.rs:231-262 (from_store has no writer check); crates/crew-core/src/keep/moving.rs:154-205 (cut keeps pages, records and sources); compare public_links.rs:268 and 299-320

## 4. Several common kinds of keys and passwords are not cut before sending.

Verdict: confirmed, severity low

Who: No attacker is needed: a note that holds a key is sent, and whoever reads the company workspace (3, 4) gets a working credential.

Proof: Mac app POST /api/company/preview of a note with made-up values answered keys [] for these and left them whole: 'password = ...', 'Authorization: Bearer <32 hex>', 'aws_secret_access_key = ...', a hooks.slack.com/services/ address, 'mongodb+srv://admin:pw@...', 'amqp://admin:pw@...', 'npm_...'. Only the ghp_ line was cut.

Where: crates/workspace-core/src/defense.rs:97-127 (prefix list) and 210 (only five database schemes)

Harm: Live credentials for databases, cloud accounts and webhooks are sent to the company unless the person notices and unticks the line. In a file that goes whole they are not noticed at all.

Repair (first agent): Add mongodb+srv, amqp(s), rediss, npm_, Slack webhook addresses, 'Bearer <long token>' and 'password|secret|api key = <value>' assignments to scrub_secrets, with each form in the test removes_every_known_key_and_leaves_words_alone.

Second agent: Reproduced with a note of made-up values: password assignment, Authorization Bearer, aws_secret_access_key, Slack webhook address, mongodb+srv://, amqp://, npm_, rediss:// and an SG. key all stayed whole with keys []; only ghp_ and postgres:// were cut. The lines are visible in the preview and can be unticked.

Repair (second agent): Smaller and safer than proposed. scrub_secrets also rewrites what is stored (vault/notes.rs:166, vault.rs:1089, meetings.rs:205), so a 'password|secret|api key = value' rule there would silently destroy what a person typed. Add only unambiguous forms to scrub_secrets (mongodb+srv, amqp(s), rediss, npm_, SG., Slack webhook addresses). Handle 'Bearer <token>' and assignments in the send preview only, as lines that start unticked with a reason. Test each form, and that saving a note with 'password = see the vault' keeps it. crates/workspace-core/src/defense.rs:97-127 (prefix list) and 209-210 (five database schemes); apps/desktop/src/shell/company-send.js:58 says 'Keys and passwords were cut.'

## 5. A locked title is only recognised in nearly the exact spelling, so ordinary variants are sent.

Verdict: confirmed, severity low

Who: No attacker is needed: the person sends a note that mentions the locked note in another spelling.

Proof: Mac app: locked notes 'Project Orion Buyout' and 'Éviction Müller'. The preview left these unchanged: 'ÉVICTION MÜLLER', the decomposed (NFD) form of the name, a no-break or double space, '**Project Orion** Buyout', '[deal](Project%20Orion%20Buyout.md)', 'Project_Orion_Buyout_v2.pdf', 'project-orion-buyout.md', and the title broken over two lines.

Where: crates/workspace-core/src/vault.rs:1371 (ascii_case_insensitive) and 1385 (to_ascii_lowercase); lock.rs mark() folds ASCII only

Harm: The locked title leaves, most easily for French, German or Portuguese titles in capitals and for file names or links.

Repair (first agent): Before matching and before making marks, apply NFC and Unicode lowercase, and treat runs of spaces, line breaks, '_', '-' and %20 as one space, mapping positions back to the original text. Test with the spellings above.

Second agent: Reproduced in the preview of a note. Replaced: the exact title, its lowercase ASCII form, the exact accented form and a [[wikilink]]. Sent unchanged: the accented title in capitals and in lowercase, the NFD form, a no-break space, a double space, bold across part of the title, a %20 link, underscores, a hyphen slug and a title broken over two lines.

Repair (second agent): As proposed (NFC, Unicode lowercase, separators folded, positions mapped back), with one correction: marks already stored are digests of the ASCII-only fold with exact spacing. Folding only the text would stop an old mark for 'Éviction Müller' from matching even its exact spelling. Try both the old and new fold against existing marks, or write a versioned mark at the next unlock or lock. Test with an old-form mark as well as the spellings above. crates/workspace-core/src/vault.rs:1369-1385 (ascii case folding, exact spacing); crates/workspace-core/src/lock.rs:111-114 (mark() folds ASCII only)

## 6. Moving the same workspace a second time fails on the server when it has more than one agent.

Verdict: confirmed, severity low

Who: Nobody attacks: the owner uses 'Change it here again' and moves once more. This is a reliability fault found while testing C5, not a security hole.

Proof: After a successful move, POST /api/company/moved/{ws}/back then POST /api/company/{id}/move/{ws}: the Mac got 502 'The local database could not complete this request', the server answered 500 and logged 'UNIQUE constraint failed: chart_changes.workspace'. An in-memory SQLite with the same trigger and two agent upserts gives the same error on the second row. Seen on server-small-fe29200; the migration and the upsert are the same in the frozen source.

Where: crates/crew-core/src/keep/moving.rs:387 (upsert) with crates/crew-core/migrations/003_org.sql:21-22 (the outer statement's conflict rule overrides the trigger's OR IGNORE)

Harm: The server's copy cannot be brought up to date. Nothing is lost, because the whole step is rolled back.

Repair (first agent): Write the trigger bodies as INSERT INTO chart_changes ... ON CONFLICT DO NOTHING (in a new migration), or update and insert separately in take_in. Test: extend moving_again_after_a_change_here with two agents.

Second agent: Reproduced: two agents, back, move gave 502 'The local database could not complete this request', and the server log had 'UNIQUE constraint failed: chart_changes.workspace'. It repeats on every retry. Correction: it needs a change since the first move; an unchanged resend succeeds because it returns early (moving.rs:360). With one agent the move works. Nothing is written and the Mac stays writable.

Repair (second agent): Smallest: in take_in, UPDATE the row first (same workspace condition) and INSERT only when no row changed, so no upsert overrides the trigger's OR IGNORE. No migration needed; I checked the pattern in SQLite 3.53 with the same triggers. A new migration with ON CONFLICT DO NOTHING in the trigger bodies also works. Test: move, change an agent, move again with two agents. crates/crew-core/src/keep/moving.rs:387-397 (upsert) with crates/crew-core/migrations/003_org.sql (chart_hire and chart_edit use INSERT OR IGNORE)
