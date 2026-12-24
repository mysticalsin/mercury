# people-apart

## 1. Any member can read lines the author removed from a private Brain item before sharing it, by asking Records for an earlier day.

Verdict: confirmed, severity high

Who: 3 (also 4): an ordinary signed-in member of the workspace, after a colleague has shared the item with them, their team or the workspace.

Proof: Ana: brain.add (private) with text 'Anna Rivers is the CFO of Contoso Ltd and XPASTSECRET salary talk is 250000 EUR. / Contoso Ltd signed for 100 EUR.'. To stand in for an item a few days old I moved its claims.stated_on back 3 days in my box database (the only database change). Ana: brain.edit removes the secret, then team.share with a team that holds Ben. Ben: action/records.list -> 200, lists 'Anna Rivers' and 'Contoso Ltd'. Ben: action/records.page {id:<Contoso>, on:<two days ago>} -> 200, claims include 'Anna Rivers is the CFO of Contoso Ltd and XPASTSECRET salary talk is 250000 EUR.'. The same call without 'on' shows only the cleaned lines. Ben: GET /api/w/{wid}/history/{item} -> 403.

Where: crates/crew-core/src/records.rs:685-690 (the claim_past query in visible_at) and :714 (a past line has no version, so it passes whenever the source is readable now).

Harm: Text that was taken out on purpose before sharing (pay, a name, a price) is readable by everyone the item is shared with. History of the item itself is correctly refused, and handover deletes pre-share revisions, but these claim lines are kept and served. It works for any removed line that names a person, company or project and existed on an earlier day.

Repair (first agent): In the past query add AND owner=?2, so a line a source no longer holds is shown only to its author (or keep it for others only if it was retired after the item's current audience began). Test: private knowledge with a marker line, edit it out, share, then a second member calls records.page with an earlier 'on' and must not get the marker.

Second agent: Reproduced on people-apart-v. Ana: brain.add (private, two lines, marker XPASTSECRET), records.list; I moved that source's claims.stated_on and confirmed_on back 3 days (the only DB change); Ana: brain.edit removes the line; group.save with Ben; team.share. Ben: records.list shows only 'Contoso Ltd'. records.page without 'on' gives only the cleaned line. With on=2026-12-23, -22 or -21 it also returns 'Anna Rivers is the CFO of Contoso Ltd and XPASTSECRET salary talk is 250000 EUR.' Ben GET /api/w/{wid}/history/{item} -> 403. claim_past held the removed line with owner=Ana.

Nothing else stops it: the past query (records.rs:685-690) filters only workspace, model claims and dates, and :714 lets a past line (empty version) through whenever the source is readable now. I found no plan sentence that allows it.

Conditions: the reader is someone the item is shared with (not literally any member). The removed line must name a person, company or project, and must have been first stated on an earlier UTC day than the replacement, because 'on' means end of that day.

Repair (second agent): Add AND owner=?2 to the past query. It fails closed and is one line. The cost is that colleagues lose dated views of shared items' former lines; the author keeps them.

Do not use the report's alternative ('keep it for others if retired after the current audience began'). until is the updated time of the version that was read, not of the edit that removed the line: in my run claim_past.until equalled the share's entries.updated (version 3), although the secret was removed at version 2. That rule would have kept the secret. A lossy but equivalent option is to delete claim_past, claims and claim_reads for the source whenever its audience widens, but it has to cover team.share, group.save and room membership.

Test: private knowledge with a marker line, claims dated yesterday, edit, share; a second member's records.page with an earlier 'on' must not contain the marker. crates/crew-core/src/records.rs:685-690 (past query) and :714 (version.is_empty() passes); RETIRE stamps until=doc.date (:309, :319-321)

## 2. Whoever a decision rule names reads the owner's private chat prompt and the files made in that chat, although the plan says an admin cannot read private chats.

Verdict: confirmed, severity medium

Who: 4: an admin who is not the server owner sets the rule and names themselves. The named person may also be any ordinary member (type 3). Needs a private run that reaches a payment, discount, contract or publishing call of a connected app.

Proof: My box restarted with a pretend app server on helper port 47601 named in MERCURY_INSIDE. Ana made Ben an admin; Ben: action/decide.rule {of:'publishing', person:'ben@example.invalid'}. In Ana's own private chat: 'My private notes. call make_file {title:QPIECENAME, content:"QPIECEBODY private resignation letter", kind:word} then pretend__publish_post {body:"We are hiring"}'. Ana approved the file card, the run then waited on publish_post. Ben: GET /api/w/{wid} -> an entry of kind 'decision' with from 'Ana', asked = the whole prompt, pieces = [{name:'QPIECENAME.docx', text:'QPIECENAME / QPIECEBODY private resignation letter'}]. Ben could not see the job or the thread themselves. Ana is the server owner; Ben is not.

Where: crates/crew-core/src/authority.rs:369 (the 'private' test only looks at whether the run read something) and :391 (asked, pieces). The test browser_tools.rs:350-357 knows nothing of what the person typed.

Harm: Up to 500 characters of the prompt and up to 5 files of 4000 characters from a colleague's private chat, including the server owner's, reach the person a rule names. SERVER.md line 157 ('no way for an admin to read somebody's private chats in the app') is not true.

Repair (first agent): Send 'asked' and 'pieces' only when the decider can already see the run (ctx.visible(&job), for example a shared room). Otherwise the card carries only what would be sent. Test: the decision card for a run in a private chat has an empty 'asked' and no pieces.

Second agent: Reproduced with my own pretend MCP server on 47626. Ana (server owner) made Ben admin; Ben: decide.rule {of:'publishing', person:ben}. Ana connected 'pretend', allowed it for her Mercury, and in her own private chat asked for make_file then pretend__publish_post, approving only the file card. Ben's snapshot: the job and thread are absent, but a 'decision' entry has from 'Ana', asked = the whole prompt including QPROMPTSECRET, pieces = [QPIECENAME.docx with 'QPIECEBODY private resignation letter'].

authority.rs:369 treats a run as private only when it read something (or is hidden by a note lock); what the person typed does not count. SERVER.md line 157 ('no way for an admin to read somebody's private chats in the app') is contradicted. The person named may be any member.

One more field on the same card, shown by reading only: weighing.rs:181 adds weigh.words = up to 600 characters of what the agent said in that turn unless asked is empty (weighing.rs:158). My pretend model writes no text with tool calls, so it was empty here.

Repair (second agent): Send asked and pieces only when ctx.visible(&job) is true for the decider (shared room runs keep them). Emptying asked also hides weigh.words, because weighing.rs:158 reads an empty asked as private. Keep that link, or give the card an explicit private flag used by both. text, view and question (what would be sent) stay.

Trade-off: the decider no longer sees drafts from a private run that are not part of the call itself. If that is needed, the owner should be shown what will be handed over and agree to it.

Test: a ruled publishing call in a private chat gives the decider an empty asked, no pieces and empty weigh.words; the same run in a shared room still shows them. crates/crew-core/src/authority.rs:369 and :391 (asked, pieces); crates/crew-core/src/weighing.rs:158,181 (weigh.words keyed off asked)

## 3. A workspace admin can find, test the wording of, and permanently destroy deleted knowledge of a room they are not in.

Verdict: confirmed, severity medium

Who: 4: an admin of the workspace who is not the server owner and not a member of the room.

Proof: Ana made a room without Ben, brain.add {scope:room, title:'ZSECRET Project Heron layoffs', text:'Heron: 40 people leave in March.'}, then brain.delete. Ben (made admin) did not see room or item in his snapshot. Ben: action/forget.find {about:'ana@example.invalid'} -> a 'trash' place titled 'ZSECRET Project Heron layoffs'. {about:'40 people leave'} -> the same hit; {about:'41 people leave'} -> none. Ben: forget.remove {about, keys:[that key]} -> 200 done:1. Ana's 'deletedKnowledge' list, which held the item before, was then empty. As a plain member he got nothing.

Where: crates/crew-core/src/forgetting.rs:311 (WHERE owner=? OR ?=admin over every deleted row), unlike brain_keeping.rs:130-144 (may_restore asks that a room item's room be visible and the caller own it).

Harm: The admin reads titles of deleted knowledge from members-only rooms, can confirm guessed contents word by word (an author's address matches all of their rows), and can take away the author's ability to restore it.

Repair (first agent): In search(), keep a deleted row only if its owner is the actor, or its scope is workspace and the actor is admin (the same rule may_remove uses for live items). Test: an admin outside a room gets no 'trash' place for that room's deleted knowledge.

Second agent: Reproduced. Ana made a room without Ben, brain.add {scope:room, title:'ZSECRET Project Heron layoffs'}, then brain.delete. Ben as a member: forget.find returned no trash place. Ben as admin (snapshot holds no ZSECRET): forget.find with about = Ana's address, 'Heron', 'ZSECRET' or '40 people leave' returned a 'trash' place titled 'ZSECRET Project Heron layoffs'; '41 people leave' returned none. Ben: forget.remove with that key -> 200 done:1. Ana's brain.restore -> 404 'This can no longer be restored.' and deleted_knowledge had 0 rows.

No other check applies: remove() accepts any key that search() listed, and deletes by id and workspace only.

Repair (second agent): As proposed: keep a deleted row only if its owner is the actor, or data.item.scope is 'workspace' and the actor is admin (the may_remove rule). Rows are pruned after 30 days anyway (brain_keeping.rs:216), so nothing needs an admin purge of room rows.

Test: an admin outside a room gets no 'trash' place for its deleted knowledge and cannot remove it by key; the author still can. crates/crew-core/src/forgetting.rs:311 (WHERE owner=? OR ?=admin); compare may_remove at :172-173 and brain_keeping.rs:130-144

## 4. A schedule listing can name a file's current title after the person lost access to it.

Verdict: confirmed, severity low

Who: 3: a member who set a schedule to look at a file while it was shared with them, after the sharing was taken back.

Proof: By reading only. schedules.rs:255 and watch.rs:44 check the file with ctx.get when the schedule is saved. lead.rs:1069-1076 (looks) later turns each source id into a name with the unchecked ctx.load(id), with no ctx.visible call, so a rename made after team.share was taken back would be told. I did not drive the lead agent's schedule tool to show it.

Where: crates/crew-core/src/lead.rs:1074.

Harm: Only the file's name, including a later rename, reaches somebody who can no longer open the file.

Repair (first agent): Use the visible read (ctx.find(id)) in looks and print 'Unavailable' when it fails. Test: take the sharing back, rename the file, ask for the schedule list.

Second agent: Driven on the box (the report had only read it). Ana shared page 'OldTitle plan' with a team holding Ben; Ben: schedule.save with look and that file as source; Ana took the share back and renamed it 'QRENAMEDSECRET layoffs' (Ben's snapshot: not there). Ben asked his Mercury: call schedule {action:'change', name:'Bensched', enabled:false}. His approval card read 'Look first · At QRENAMEDSECRET layoffs'.

Correction: it is not a listing. looks() is used only on the lead agent's schedule change card (lead.rs:887, :896). Pausing goes through schedule.enable, which does not recheck sources; a full schedule.save would fail at watch::check while look stays on.

Repair (second agent): Use ctx.find(id) in the looks() name closure and print 'Unavailable' when it fails. Test: take the share back, rename, pause through the lead's schedule tool, and the card must not hold the new name. crates/crew-core/src/lead.rs:1074-1076 (unchecked ctx.load in looks)

## Also: A schedule that looks at a file keeps telling its owner when the file changes after their access was taken back.

Severity low, shown: True

Who: 3: a member who set a schedule with 'look first' on a file while it was shared with them.

Proof: After the share was taken back (Ben's snapshot has no such file), I set the schedule's next time to now in my own box database to stand in for the clock. First look: a run started. Next, file unchanged: no run, reason 'Nothing new since 24 Dec, 15:32.'. Ana then edited her now-private page (artifact.edit -> 200). Next: a second run started and the stored fingerprint changed.

Where: crates/crew-core/src/watch.rs:69-71 (Source::File uses unchecked ctx.load and puts id:version in the fingerprint); access is checked only when the schedule is saved (watch.rs:44)

Harm: The former reader learns each time the owner changes the private file, through runs starting or being skipped. No content is shown by this path.

Repair: In stored(), return a File's fingerprint only when the file is visible to the schedule owner (ctx.find), and stop the schedule with a reason otherwise. Returning None alone also closes the leak, since the run then goes ahead every time. Test: take the share back, edit the file, and the schedule's skip or run result must not depend on the edit.
