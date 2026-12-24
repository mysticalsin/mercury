# roles

## 1. A revoked or removed person keeps a working server account that spends the company's models

Verdict: confirmed, severity medium

Who: A person who was invited and then revoked, or a member removed from their last workspace (kinds 2 and 3).

Proof: Revoked: owner does people.invite for dan, makes a link (POST /api/door/people/link), then people.revoke (200). POST /api/door/link answers 200 with workspaces [] and POST /api/door/join still answers 200. Dan's GET /api/session shows workspaces [] and invitations [], yet with the company model set, POST /api/agent/ask answers 200 with planner 'LM Studio · scripted-test', a note can be created (201), and the owner's limits page counts Dan's tokens. Removed: people.remove {dan, takeover: ana} (200), then GET /api/session shows workspaces [] and POST /api/agent/ask {"prompt":"mine: wait 3"} answers 200 from the model. Ben, removed the same way, kept his session and his AI-tool key (tools/list 200).

Where: crates/crew-core/src/workspaces.rs:185 (revoke) and :258 (remove_member) leave the account and its join code; crates/local-brain-server/src/door/accounts.rs:170 (join) and door/checks.rs forward give every account the member routes

Harm: Taking back an invitation or removing somebody does not end their use of the server: they keep spending the company's model keys and storing data. A workspace owner or admin who is not the server owner cannot end it at all; only the server owner's 'Switch off' does. I found no sentence in the plan that decides this.

Repair (first agent): On revoke and remove, delete unused join codes of an account that has no other membership or invitation, and refuse model-calling routes and AI-tool keys for an account that is in no workspace and is not the server owner. Test: invite, link, revoke, then join answers 404; remove, then /api/agent/ask answers 403.

Second agent: On box roles-v. Revoked: people.invite dan, link, people.revoke (200); door/link 200 with workspaces [], door/join 200; session shows workspaces [] and invitations []; POST /api/notes 201; POST /api/agent/ask 200 with planner 'LM Studio · scripted-test'; Dan's 19 tokens appear in /api/limits. Removed: people.remove of rita (200), then ask 200 from the model, /api/genui 200 from the model, sign-in again 200, /mcp tools/list 200. Two corrections. Ask reaches the model only when a note or Brain item matches (a bare 'mine: wait 3' answered rust-local); genui always calls it. The key does not reach company data: a removed person's key with Brain reach lost every company_* tool at once. The revoked case also needs a link the server owner had already made. Owner 'Switch off' ends it (ask 401, sign-in 401). No plan sentence decides this.

Repair (second agent): Smaller than gating routes: in company_limits::spent, refuse a person who is not the server owner and has no row in members. That one place covers ask, genui and calls made through /mcp. Also delete unused join codes on revoke or remove when the account has no other membership or invitation. Ending AI-tool keys is not needed: after removal they reach only the person's own notes. Keep sign-in, export and account removal. Test: remove, then ask and genui make no model call and tokens stay unchanged; revoke, then join answers 404. crates/crew-core/src/workspaces.rs:185 (revoke) and :258 (remove_member) leave the account and join code; crates/local-brain-server/src/door/accounts.rs:170 (join); crates/crew-core/src/company_limits.rs:93 (spent never asks whether the person is in any workspace)

## 2. The monthly token limit is passed by sending requests at the same time

Verdict: confirmed, severity medium

Who: Any member (kind 3).

Proof: Owner sets personTokens one above what Dan has used (POST /api/limits). 8 concurrent POST /api/agent/ask: all answered by the model, tokens 19 to 171 against a limit of 20. With limit 172, 40 concurrent asks: all 40 answered, tokens 171 to 931. The next single request is refused: 'You have used all of your tokens for this month on this server.'

Where: crates/agent-engine/src/meter.rs:91-130 (allow() before the call, used() after it, nothing reserved); crates/crew-core/src/company_limits.rs:93 (spent)

Harm: Per-person and company-wide token limits are exceeded by about as much as the person cares to send in parallel; with real models that is money.

Repair (first agent): Reserve an estimate in the same write transaction as the check and settle it after the answer, or cap concurrent model calls per person. Test: limit one token above use, 8 concurrent asks, at most one is answered.

Second agent: Ben had used 19 tokens; personTokens set to 20. 8 concurrent /api/agent/ask: all answered by the model, 171 tokens used; the next one was refused with 'You have used all of your tokens for this month on this server.' Company-wide: allTokens one above use (229), 20 concurrent asks, all 20 answered, total 608. Code agrees: allow() reads, the call runs, used() writes, nothing is held in between. Nothing else bounds direct asks (see the run-limit finding). The overshoot happens once per limit per month and is as large as the number of requests sent in parallel.

Repair (second agent): There is one server process, so an in-memory reservation in Meter is enough: allow() takes an estimate (crate::run::guess already exists), spent() adds what is reserved, and used() or the Owed drop releases it. No schema change. A bare cap on calls in flight per person only bounds the overshoot and would fail the proposed test unless the cap were 1. Test: limit one token above use, 8 concurrent asks, at most one answered. crates/agent-engine/src/meter.rs Metered::stream (allow before the call, used after); crates/crew-core/src/company_limits.rs:93 (spent) and :211 (Meter::allow)

## 3. Run limits (per day and at once) do not apply to direct questions

Verdict: partly, severity note

Who: Any member (kind 3).

Proof: Owner sets personPerDay=1, allPerDay=1, personAtOnce=1, allAtOnce=1. Dan sends 6 concurrent POST /api/agent/ask: six 200, each answered by 'LM Studio · scripted-test'. GET /api/limits then shows Dan runsToday 0 and tokensMonth 1064.

Where: crates/local-brain-server/src/routes_gateway.rs:160 (api_ask_mind makes no run-limit check); route allowed to every member at door/rules.rs:340

Harm: With run limits set and no token limit, a member can use the company model without bound. The owner's page speaks of runs per day, and the plan (SERVER.md:198) does not say that direct questions are outside it.

Repair (first agent): Count a direct ask as a run and apply the same refusal check, or say plainly on the limits page that only agent runs are counted. Test: personPerDay=1, the second ask is refused.

Second agent: The behaviour is real: with all four run limits at 1, Dan's 6 concurrent asks all got 200 from the model, and /api/limits showed runsToday 0, tokensMonth 133. But a direct question is not a 'run' in this product: the page reports runs and tokens separately. The token limits cover direct asks, and so does the stop switch (with stopped:true the ask said 'The owner of this server has stopped all agents.' and genui made its summary without a model). What is left is that the limits page does not say questions count only toward tokens.

Repair (second agent): Add one sentence to the limits page: questions asked directly count toward tokens, not runs. Do not count an ask as a run: with a per-day limit, a few questions would then stop the person's scheduled agent runs. crates/local-brain-server/src/routes_gateway.rs:160; apps/desktop/src/shell/server-limits.js (LIMITS labels and the note under 'What was used')

## 4. A join or password link accepts invitations it did not name, and a password reset forces pending ones

Verdict: partly, severity low

Who: An admin or owner of another workspace against a person there (kinds 2 and 4). There is no action to leave a workspace.

Proof: Eve's link page (POST /api/door/link) names only ['Lab']. A Studio admin invitation is then added. POST /api/door/join with the same link: Eve is in Studio (admin) and Lab. Separately, Cem (member of Lab) had left a Studio invitation unanswered; the owner made him a new link for a password. The page titles it 'Join Studio' with only a Join button, and after joining Cem is a member of Studio. people.remove on himself answers 403.

Where: crates/local-brain-server/src/door/accounts.rs:176-178; apps/desktop/src/shell/join.js:16

Harm: People are put into a workspace without having agreed, cannot set a new password without accepting, and cannot leave. DOOR-CONTRACT.md:40 'Joining accepts the invitations the page has just named' is not what the code does.

Repair (first agent): Have join carry the invitation ids the page showed and accept only those; a reset link for an account that already has a password accepts none. Offer 'Leave workspace'. Test: invite after the page was read, join, the new one is still pending.

Second agent: Eve's link page named only ['Lab']; a Studio admin invitation was added; join 200, and Eve was Studio admin and Lab member. So an invitation created between page load and pressing Join is accepted unseen, against DOOR-CONTRACT.md:40. It is a narrow window: anything invited before the page loads is named. Cem's password link page named ['Studio'] and joining made him a member. That half is the written rule (the page says 'Join Studio'), though the page offers no decline. Leaving is impossible: people.remove on oneself answered 403 for Cem in both workspaces and for Eve as Studio admin. Account removal is the only way out.

Repair (second agent): Have join send the workspace ids the page showed and accept only those. Do not apply 'a reset link accepts none': the People screen makes a link after every invite, also for people who already have an account (people.js, on('invite') calls newLink), so that would break joining a second workspace from the link. A 'Leave workspace' action is a separate, reasonable addition. Test: invite after the page was read, join, the new invitation is still pending. crates/local-brain-server/src/door/accounts.rs:170-181 (join re-reads invitations and accepts all); apps/desktop/src/shell/join.js (form)

## 5. Saving limits from a stale window or with a partial body restarts stopped agents and clears limits

Verdict: confirmed, severity low

Who: The server owner with two windows or tabs, or a script of the owner's. No lower role can call it.

Proof: Window A reads GET /api/limits. Window B sends stopped:true (200, stopped true). Window A sends its loaded values with personPerDay:20, as the dialog does: 200, stopped false. Also POST /api/limits {"personPerDay":1} answers 200 with stopped false and every other limit 0; {} zeroes everything.

Where: crates/crew-core/src/company_limits.rs:31 (serde(default) on the request type, no version); apps/desktop/src/shell/server-limits.js:74 (sends the stopped value held by that window)

Harm: The switch that stops all agents can be turned off again, and limits removed, without anyone choosing it.

Repair (first agent): Require every field, give the stop switch its own request or send the version the window saw and answer 409 when it moved. Test: the stale save above is refused and stopped stays true.

Second agent: Window A read the limits, B sent stopped:true (200), then A sent its old values with personPerDay:20: 200, stopped false. {"personPerDay":1} and {} both answered 200 with stopped false and every other limit 0. An unknown field is refused (422); Ben and Eve get 403 on read and write. The client sends the window's held stopped value on Save, and 'Stop all agents' sends the window's held numbers, so stale numbers come back that way too. The route's own comment says 'The whole choice at once'.

Repair (second agent): Give the stop switch its own request carrying only stopped, and give the limits request its own struct with all six numbers required and no stopped. Keep serde(default) on Limits for the stored row. This closes both stale directions without version numbers. Update tests/door/company.rs:141, which posts a partial body. Test: stop, then a stale limits save, stopped stays true. crates/crew-core/src/company_limits.rs:31 (serde(default) on the type used as request body); crates/local-brain-server/src/crew/company_limits.rs save(); apps/desktop/src/shell/server-limits.js:68-75

## 6. A demoted admin's pending invitations stay valid

Verdict: confirmed, severity low

Who: A former admin, demoted to member (kind 3).

Proof: Ben, made admin, does people.invite for dan (200). Owner does people.role ben to member (200). Dan then POSTs /api/invitations/{Studio} {"accept":true}: 200.

Where: crates/crew-core/src/workspaces.rs:207 (change_role keeps invitations; removal in handover.rs deletes those by the inviter)

Harm: Somebody whose right to invite was taken away still brings in the addresses they chose. Those invitations are for the member role only and stay listed to admins.

Repair (first agent): When a role drops to member, delete invitations made by that person. Test: invite, demote, accept answers 404.

Second agent: Ben made admin, people.invite dan 200, Ana demoted Ben to member (200), Dan POSTed /api/invitations/{Studio} {accept:true}: 200 and became a member. One correction from reading the code: they are not always member-only. An owner who hands the workspace over (becoming admin) and is then demoted to member leaves admin-role invitations pending, and answer_invite uses the stored role. An invitee without an account still needs a link from the server owner.

Repair (second agent): In change_role, when the new role is member, DELETE FROM invitations WHERE workspace=? AND inviter=?. Test: invite, demote, accept answers 404. crates/crew-core/src/workspaces.rs:207 (change_role leaves invitations); handover.rs:231 deletes them only on removal

## 7. The server owner loses restore and cancel-restore after handing over any workspace

Verdict: confirmed, severity low

Who: Follows from a handover; the new workspace owner is not the server owner.

Proof: Owner: POST /api/backups/restore {"database":"workspace","file":"nope"} answers 422 'That backup is not there any more.' After people.role ben owner (200) the same request answers 403 'Only the owner of every workspace here can restore a backup or cancel a restore.', and so does /api/backups/cancel. The new workspace owner cannot use these routes either, since the door keeps them for the server owner (by the rule table).

Where: crates/local-brain-server/src/crew/backups.rs:66-76, used at :84 and :112

Harm: Nobody can restore or cancel a restore in the app until the new owner hands the workspace back. DOOR-CONTRACT.md:9 says backups are for the server owner.

Repair (first agent): On a server, let the server owner pass this check. Test: hand over a workspace, the server owner's restore still reaches the file lookup.

Second agent: Before handover, restore of 'nope' answered 422 and cancel 200. After people.role ben owner (200), both answered 403 'Only the owner of every workspace here can restore a backup or cancel a restore.' Ben gets 403 'Only the owner of this server can do this.' on list, restore and cancel. Ana cannot take the role back herself (403), and Ben could also remove her from the workspace (200). The console command local-brain restore still works, so only the in-app way is lost. The comment at rules.rs:95 shows the design assumed the server owner owns every workspace; handover breaks that assumption.

Repair (second agent): On a server (config.desk_person() is None), pass for the server owner, checking Visit.owner in the route as crew/company_limits.rs does; leave the Mac rule unchanged. Test: hand over a workspace, the server owner's restore still reaches the file lookup. crates/local-brain-server/src/crew/backups.rs:67 (owns_everything), used by restore and cancel

## 8. Owner settings accept fields they should refuse

Verdict: not judged yet, severity note

Who: The server owner or their script only.

Proof: POST /api/privacy {"modelMode":"on_device_only","bogus":true} answers 200; {} answers 200; {"modelMode":"nonsense"} answers 200 and is read as strict. POST /api/connect/llm and /api/onboarding/complete with an added 'bogus' field answer 200.

Where: crates/workspace-core/src/privacy.rs:18 (PrivacySettings); crates/local-brain-server/src/llm.rs:26 (LlmConfig); routes_gateway.rs:786 (Finished)

Harm: A misspelt field is silently ignored and the owner believes a setting was saved. No lower role gains anything.

Repair (first agent): Give these request types deny_unknown_fields (a separate request type for privacy, since the stored file type is shared). Test: an unknown field answers 422.

Second agent: 

Repair (second agent):  

## Also: A model sorting a person's inbox is not counted against that person and ignores their token limit

Severity low, shown: False

Who: Kind 3: a member with a connected mail or tracker app who switched inbox looking on with a model to judge it.

Proof: By reading only; a box has no real mail app. worker.rs:272 starts the inbox errand; inbox.rs:553 calls sort(), which asks a metered provider without agent_engine::meter::for_person (compare pictures.rs:136, company.rs:425, model_run.rs:433). The meter therefore gets person None: company_limits.rs spent() skips the per-person check, and used(None) records the tokens under an empty account. The stop switch and the company-wide token limit still apply.

Where: crates/crew-core/src/inbox.rs:553

Harm: Somebody over their monthly token limit still has mail sent to the company model, and those tokens show in the server's total but in no person's row. The amount is small: only new items, per account, per look.

Repair: Wrap the call in agent_engine::meter::for_person(reader.person.clone(), sort(...)), and set model to None in the errand when company_limits::holds says the person is over, as pictures::errand does. Test: with a fake model and a person over their limit, the inbox look makes no model call; under the limit, the tokens land in that person's row.
