# Acceptance map

Read-only audit, 23 Dec 2026, branch tony/mercury-finish (head 2a453d3 seen in git log), worktree mercury-wt.
No test was run. PROVEN means a test exists whose assertions cover the pass condition. Mac app never run.

## Counts

- PROVEN BY TEST: 27
- CODE ONLY: 21
- PARTLY: 61
- MISSING: 69
- LIVE ONLY: 27
- IN PROGRESS: 4
- Total: 209

## Short paths

cr = crates, wc = crates/workspace-core/src, lbs = crates/local-brain-server/src, sh = apps/desktop/src/shell,
mv = apps/desktop/src/mercury/views, mercury = apps/desktop/src/mercury, tauri = apps/desktop/src-tauri.

## PARITY.md

No row claims more than the code shows: all are "open" except Billing, Phone and Slack ("not offered").
PLAN.md does claim more: it says all of hover is reached through Mercury. No app crate depends on it.
The app catalogue (App1 to App83) lists apps, but app-directory connections are not wired to any screen.

## Rows

| Row | Status | Code | Test, or what is missing |
| --- | --- | --- | --- |
| A01 | PROVEN BY TEST | wc/vault.rs:706 | two_notes_with_one_title_are_two_files (wc/vault.rs:1763) |
| A02 | PROVEN BY TEST | cr/mcp-server/src/tools.rs:221 | each_level_of_access_sees_and_does_only_its_part (mcp-server/src/tests.rs:82) |
| A03 | PARTLY | wc/vault.rs:706,845 | no test writes the same title over a locked note then unlocks it (vault work touches this) |
| A04 | PARTLY | wc/connectors.rs | edits and removals tested (connectors/tests.rs:630); no case where your own note has the file's name |
| A05 | PARTLY | cr/agent-engine/src/registry.rs:187,223 | on_device_only_refuses_every_remote_provider (engine/registry.rs:207) covers models; "each screen says why" untested; no dictation rewrite, hover or image gen |
| A06 | IN PROGRESS | wc/vault.rs:875-903 | vault branch. Today lock keeps title, file name, attachment names and typed tags in clear; test vault.rs:1837 only searches for body words |
| A07 | MISSING | wc/vault.rs:706,912; mv/NotesStudio.tsx | temporary unlock is read only (mercury.test.tsx:1351); editing needs a permanent unlock |
| A08 | CODE ONLY | wc/format.rs (atomic_write) | no kill-during-save test for notes |
| A09 | PROVEN BY TEST | lbs/security.rs; lbs/crew/guard.rs | only_this_computers_own_window_is_served, every_answer_carries_the_browser_rules (tests/crew/refusals.rs:69,132) |
| A10 | PROVEN BY TEST | cr/guard/src/net.rs:82; app-directory/src/http.rs:76 | ssrf_guard_* (net.rs:135-189), redirects_and_private_addresses_are_refused (providers.rs:657). No feed feature; website reader is in progress |
| A11 | PARTLY | cr/guard/src/secrets.rs:136 | key not in clear: providers_are_saved_in_order_and_keys_never_in_plain_text (engine/registry.rs:52). Logs, crash files, Keychain unchecked |
| A12 | PROVEN BY TEST | cr/crew-core/src/model_run.rs:14 | source_text_that_instructs_the_model_or_holds_a_secret_is_left_out (tests/models.rs:223). Vault branch extends this to Ask |
| A13 | PARTLY | wc/seed.rs | a new vault holds one welcome note (seed.rs:54), not nothing; no labelled sample chooser checked |
| A14 | LIVE ONLY | - | ten minute network capture on the built app |
| A15 | MISSING | - | no agent password store, no approval or Touch ID use |
| B01 | LIVE ONLY | sh/style.css | compare every screen with DESIGN.md |
| B02 | PARTLY | mv/BrainStudioView.tsx; sh/settings.js; sh/shell.js | raw colours outside tokens in about 15 files |
| B03 | PARTLY | sh/style.css | contrast.test.ts:21 checks only quiet and muted text; no controls, no Mercury section |
| B04 | PARTLY | sh/settings.js:61; sh/people.js:14; cr/crew-core/src/settings.rs:101 | users can choose an app icon and upload a workspace logo |
| B05 | MISSING | apps/desktop/public/mark.svg; src-tauri/icons/ | two SVGs plus checked-in PNGs, no build step from one source |
| B06 | LIVE ONLY | - | measure against reference |
| B07 | LIVE ONLY | - | record at 60 fps |
| B08 | CODE ONLY | sh/style.css:148; NeuralBrainCanvas.tsx:125 | no test |
| B09 | CODE ONLY | sh/, mercury/ | no banned names found by search; bundle not searched |
| B10 | LIVE ONLY | tauri/src/windows.rs:222 | resize at 90% and 130% |
| C01 | CODE ONLY | sh/shell.js | only the Mercury section is tested (shell.test.ts:111-147) |
| C02 | PARTLY | sh/shell.js:150-170 | Enter with text asks Mercury instead of opening the first match |
| C03 | MISSING | sh/shell.js:126-148 | palette lists settings pages only; "dark" or "language" finds no setting |
| C04 | PARTLY | sh/shell.js:220-233; sh/shortcuts.js | only the notch key is configurable; no test of the listed shortcuts |
| C05 | CODE ONLY | sh/shell.js:227 | no test |
| C06 | LIVE ONLY | - | keyboard walk |
| C07 | PARTLY | sh/ | shell.test.ts:274 checks disabled controls on six settings pages only |
| C08 | CODE ONLY | sh/mind.js | no collapse test; list of seven entries tested (shell.test.ts:117) |
| C09 | CODE ONLY | sh/shell.js:67-75 | no test |
| C10 | MISSING | tauri/Info.plist, tauri.conf.json | no mercury:// scheme registered or handled |
| D01 | CODE ONLY | sh/first-run.js; cr/crew-core/src/first_run.rs | server finish tested (first_run.rs:30); no interface test |
| D02 | MISSING | sh/first-run.js:19 | setup step lives in memory only; reopening starts again |
| D03 | PROVEN BY TEST | cr/crew-core/src/workspaces.rs | renaming_and_deleting_a_workspace_need_what_the_person_saw (roster.rs:256); scope_and_membership_checks (crew/http.rs:12) |
| D04 | PARTLY | cr/crew-core/src/workspaces.rs | server roles tested; switching to a second local person and labels untested |
| D05 | LIVE ONLY | tauri/src/commands.rs:91-112 | native-main.test.ts:103 covers the request only |
| D06 | MISSING | sh/settings.js | no way to repeat setup from Settings |
| E01 | PARTLY | sh/editor.js:12-25 | name is the first four words; no schedule drafted from the sentence; no test |
| E02 | PARTLY | cr/crew-core/src/rooms.rs; agents.rs:459 | a_listed_team_is_hired_with_chosen_roles_and_paused_schedules (rooms.rs:80); skills and "Ask me first" not asserted |
| E03 | CODE ONLY | sh/import-agent.js; sh/import-reader.js | crew create tested (agent_imports.rs:23,43); reader and preview untested |
| E04 | PARTLY | cr/crew-core/src/model_run.rs:64-90 | instructions, model, effort asserted (tests/models.rs:40); memory, skills, apps, access not |
| E05 | PARTLY | cr/crew-core/src/agents.rs | archive tested (roster.rs:196); restore with chats intact is not |
| E06 | CODE ONLY | sh/rail.js | no test |
| E07 | PARTLY | sh/skills.js; cr/crew-core/src/agents.rs:434 | skills_and_branch (roster.rs:141); run, share, versions, file-from-task untested |
| F01 | PROVEN BY TEST | sh/live.js; cr/crew-core/src/model_run.rs | a_reply_streams_and_is_saved (models.rs:40), writes a reply as it arrives (shell.test.ts:169). 100 ms not measured |
| F02 | PROVEN BY TEST | cr/crew-core/src/agent_tools.rs | a_model_looks_things_up_by_itself_and_its_sources_are_cited (tests/tools.rs:63) |
| F03 | PROVEN BY TEST | cr/crew-core/src/runner.rs | an_open_question_without_a_model_is_refused_with_directions (runs.rs:164) |
| F04 | PARTLY | cr/crew-core/src/jobs.rs (stop) | stop tested (models.rs:118) but the partial reply is replaced by "Stopped by you." |
| F05 | PROVEN BY TEST | cr/crew-core/src/queueing.rs | one_chat_accepts_a_long_queue_and_each_turn_can_be_stopped (queueing.rs:92) |
| F06 | PARTLY | sh/model-picker.js; jobs.rs:252 | no test of a change mid chat |
| F07 | PARTLY | cr/crew-core/src/model_run.rs:64-110 | document text is read (library.rs:208); images are never sent to the model |
| F08 | PARTLY | sh/conversation.js:38-72 (prose) | tables and task lists are not rendered; code has no copy button |
| F09 | CODE ONLY | sh/panes.js | no test |
| F10 | PARTLY | cr/agent-engine/src/http.rs; jobs.rs | no retry after output (providers.rs:248); "Try again" after a cut is untested |
| F11 | PROVEN BY TEST | cr/crew-core/src/worker.rs | a_restart_during_a_call_asks_for_a_retry_instead_of_repeating_it (models.rs:145) |
| F12 | LIVE ONLY | cr/agent-engine/src/ | stand-in tests in tests/engine/providers.rs |
| F13 | LIVE ONLY | cr/agent-engine/src/cli.rs | stand-in tests in tests/engine/cli.rs |
| F14 | PROVEN BY TEST | sh/conversation.js:371 | skills_and_branch (roster.rs:141), branches_copy_only_past_completed_turns_and_answers (history.rs:36) |
| F15 | MISSING | cr/crew-core/src/plans.rs | plans are only for new room or file; no editable plan checked against the work |
| G01 | PARTLY | cr/crew-core/src/agent_tools.rs | reads run without a card (agent_run.rs:294); agents have no list-folder tool |
| G02 | MISSING | cr/crew-core/src/agent_tools.rs | agents cannot run scripts, git, or edit outside files |
| G03 | MISSING | sh/settings.js:148-155 | only a per agent "Just do it" policy; no per script, per folder rule |
| G04 | MISSING | - | no "allow in this chat" |
| G05 | PROVEN BY TEST | cr/crew-core/src/jobs.rs | delegation_question_approval_edit_and_restart_leave_one_receipt (runs.rs:10). Model tool cards cannot be edited |
| G06 | MISSING | sh/decisions.js | no 5 second Undo |
| G07 | PARTLY | cr/crew-core/src/agent_run.rs | permissions_follow_the_contract (agent_run.rs:294); no payment action to try |
| G08 | PARTLY | cr/crew-core/src/folder_io.rs:28 | folder lists keep secrets out (folders.rs:105); no file tool, so no stated refusal |
| G09 | MISSING | - | no long running commands |
| G10 | PARTLY | cr/crew-core/src/rooms.rs:388 | reason kept only for room work (rooms.rs test :8) |
| G11 | PARTLY | sh/rail.js:277 | no warning when changing mode with a card open |
| H01 | PARTLY | cr/crew-core/src/workflows.rs | two_parallel_cards_are_reviewed_and_saved (workflows.rs:96); no lead splitting a free job |
| H02 | PARTLY | cr/crew-core/src/rooms.rs:44; model_run.rs:74 | rules reach the prompt; no test for next turn or restoring older rules |
| H03 | PROVEN BY TEST | cr/crew-core/src/rooms.rs | a_shared_room_always_asks_and_may_be_stricter (runs.rs:422), a_room_that_becomes_stricter_lowers_a_waiting_run (tools.rs:404) |
| H04 | CODE ONLY | sh/schedule-language.js:23 | no test |
| H05 | PROVEN BY TEST | cr/crew-core/src/schedules.rs | schedules.rs:109,157 (clock and by hand) |
| H06 | PROVEN BY TEST | cr/crew-core/src/schedules.rs | schedules.rs:185 (run waits for approval), needs_lists_decisions (runs.rs:202) |
| H07 | LIVE ONLY | cr/crew-core/src/schedules.rs | after_a_long_gap_only_the_latest_time_runs (schedules.rs:109) |
| H08 | PARTLY | cr/crew-core/src/attention.rs; notch.rs | answer, snooze, dismiss tested; matching counts across screens not |
| I01 | IN PROGRESS | sh/add-knowledge.js | web branch for links. Text and file tested (library.rs); folder via folders.rs |
| I02 | PARTLY | mv/NotesStudio.tsx; cr/crew-core/src/brain.rs:269 | vault notes keep no versions at all; Brain item restore untested |
| I03 | PROVEN BY TEST | cr/crew-core/src/brain.rs:247 | knowledge_is_found_only_while_it_is_approved (library.rs:51), a_memory_waits_for_review (runs.rs:68) |
| I04 | PARTLY | cr/crew-core/src/folder_sync.rs | no test that one change in 1,000 reads one file |
| I05 | LIVE ONLY | wc/connectors.rs | real app databases |
| I06 | PARTLY | wc/connectors/databases.rs | fixtures import tested (connectors/tests.rs:138,258,385); checksums unchanged not asserted |
| I07 | LIVE ONLY | lbs/oauth.rs | read only sync; no send path to "ask first" |
| I08 | CODE ONLY | mv/ConnectionsView.tsx; lbs/oauth.rs | no test of failed first sync card |
| I09 | CODE ONLY | lbs/background.rs:85 | only retry pacing tested (secret_tests.rs:229) |
| I10 | MISSING | wc/connectors.rs:249 | no Apple Mail, Calendar, Safari, feed or Health source |
| I11 | PARTLY | wc/connectors.rs | disconnecting_can_keep_or_remove_the_copies (tests.rs:585); edited copy with remove not asserted |
| J01 | LIVE ONLY | mv/MindHomeView.tsx | compare with 0.2.0 screenshot |
| J02 | MISSING | mv/MindHomeView.tsx:469; NeuralBrainCanvas.tsx | no drop on the brain and no click to type; capture tabs only |
| J03 | LIVE ONLY | NeuralBrainCanvas.tsx:266 | fails as written: rotation is per frame, so 120 Hz spins twice as fast |
| J04 | PARTLY | mv/BrainStudioView.tsx | only search lighting tested (mercury.test.tsx:819) |
| J05 | CODE ONLY | mv/BrainStudioView.tsx:228-255 | no test that the three views show the same items |
| J06 | PARTLY | mv/GraphExplorer.tsx:445 | link only; no dismiss kept |
| J07 | IN PROGRESS | lbs/agent.rs | vault branch changes Ask. Today no test for "says it does not know and cites nothing" in Ask |
| J08 | MISSING | lbs/agent.rs:628 | Ask saves notes and tasks at once, with no draft to confirm |
| J09 | MISSING | wc/search.rs:20 | recall weights are fixed |
| J10 | CODE ONLY | mv/GenUiStudio.tsx:91 | saved view reruns its prompt; no test |
| J11 | MISSING | mv/MindHomeView.tsx:644 | a brief panel only; no personalise, stop learning or clear history |
| J12 | PROVEN BY TEST | wc/hindsight.rs | every_statement_has_its_source (hindsight.rs:926) |
| J13 | PARTLY | wc/graph.rs:446; wc/insights.rs | health_has_no_number_without_something_to_measure (graph.rs:522); tracing not tested |
| J14 | PROVEN BY TEST | wc/alerts.rs | alerts_say_only_what_is_in_the_vault (:466), dismissed_and_snoozed_alerts_stay_away (:493) |
| K01 | PARTLY | mv/NotesStudio.tsx | ticks and pictures tested (mercury.test.tsx:1329,1339); tables, links, reopen not |
| K02 | PARTLY | mv/NotesStudio.tsx; mv/TasksBoard.tsx | no trash or restore screen, no smart folder creation, no templates |
| K03 | PARTLY | lbs/vault_routes.rs:19; wc/vault.rs:984 | 9 MB attach tested (lbs/tests.rs:192); 20 MB zip and refusal text not |
| K04 | MISSING | sh/shell.js:227 | Cmd N opens Hire; no quick capture over screens |
| K05 | PARTLY | cr/crew-core/src/transcription.rs | picture reading uses a local model reader (in progress in web); no camera capture or OCR |
| K06 | PARTLY | mv/TasksBoard.tsx | no reorder |
| K07 | PARTLY | wc/meetings.rs; mv/MeetingsView.tsx:287 | plain text tested (meetings.rs:655); no VTT or SRT timing parser or test |
| K08 | PROVEN BY TEST | wc/meetings.rs | facts_come_from_the_transcript (meetings.rs:655) asserts no invented length |
| K09 | PARTLY | wc/genui.rs; mv/GenUiStudio.tsx | numbers_are_the_vaults_own (genui.rs:217); each view and reopen untested |
| K10 | PROVEN BY TEST | cr/orbs-runtime/src/lib.rs:256-274 | automations_start_from_events_and_from_the_clock (lbs/tests.rs:328) |
| K11 | PARTLY | wc/archive.rs | a_vault_moves_to_another_computer_whole (archive.rs:237) has no meeting or link assertion |
| L01 | MISSING | cr/voice/ | no error rate run for any language |
| L02 | PARTLY | cr/voice/src/split.rs | silence_clicks_and_a_steady_fan_are_not_speech (split.rs:235); music not covered; model test not run |
| L03 | MISSING | - | no hold or tap key handling |
| L04 | MISSING | tauri/ | no typing into other apps |
| L05 | MISSING | tauri/ | no dictation key |
| L06 | MISSING | tauri/ | no system wide dictation |
| L07 | MISSING | tauri/ | no system wide dictation |
| L08 | PARTLY | sh/conversation.js:405 | words go to the message box (shell.test.ts:287); nothing outside Mercury |
| L09 | MISSING | - | no rewriting model |
| L10 | MISSING | - | no vocabulary or replacements |
| L11 | MISSING | - | no modes |
| L12 | MISSING | - | no send to note or to-do with undo |
| L13 | MISSING | - | no dictation history |
| L14 | PARTLY | mercury/audio.ts | explains a denied microphone (audio.test.ts:143); no link to the setting |
| L15 | CODE ONLY | cr/voice/src/dictation.rs | dictation writes no audio file; no disk search test. Meeting audio is a plain file |
| L16 | PROVEN BY TEST | cr/voice/src/models.rs:368-421 | a_dropped_download_continues_where_it_stopped, a_file_with_another_checksum_is_refused (downloads.rs:142,237) |
| L17 | MISSING | mercury/audio.ts:112 | transcribeFile exists but no screen calls it; no progress or cancel |
| L18 | MISSING | - | no music pause or sounds |
| L19 | MISSING | - | no screen drawing |
| L20 | MISSING | - | no voice answer for Claude Code or Codex |
| L21 | MISSING | - | no translation |
| M01 | PARTLY | mv/MeetingsView.tsx:104 | screen only dictates the mic; recordMeeting (audio.ts:349) is never called |
| M02 | MISSING | tauri/src/commands.rs:224; native.ts:185 | hearComputer has no caller, so the other side is never captured |
| M03 | MISSING | - | no consent tick |
| M04 | MISSING | - | no recording indicator across the app |
| M05 | MISSING | - | no answer key |
| M06 | MISSING | - | no answer over a live transcript |
| M07 | MISSING | - | no fact check |
| M08 | PARTLY | wc/meetings.rs; lbs/tests.rs:222 | drafts and task button from typed or dictated text; no listen and stop flow |
| M09 | MISSING | cr/voice/src/meeting.rs | engine survives loss (meetings.rs:198) but no screen records |
| M10 | MISSING | - | no read aloud |
| M11 | MISSING | - | no spoken conversation |
| M12 | MISSING | sh/brain.js | voice page is notes only; no training or adapting |
| M13 | MISSING | - | no live suggestions |
| M14 | MISSING | tauri/src/windows.rs | no content protection |
| N01 | CODE ONLY | crates/hover/ | in the workspace; not run here |
| N02 | MISSING | crates/hover/ | hover is not a dependency of the app or server |
| N03 | MISSING | crates/hover/ | not wired |
| N04 | MISSING | crates/hover/ | not wired |
| N05 | MISSING | crates/hover/ | not wired |
| N06 | MISSING | crates/hover/ | not wired |
| N07 | MISSING | crates/hover/ | not wired |
| N08 | MISSING | crates/hover/ | not wired |
| N09 | MISSING | crates/hover/ | not wired |
| N10 | MISSING | crates/hover/ | not wired |
| N11 | MISSING | crates/hover/ | not wired |
| N12 | MISSING | crates/hover/ | not wired |
| N13 | MISSING | crates/hover/ | not wired |
| N14 | MISSING | crates/hover/ | not wired |
| N15 | MISSING | crates/hover/ | not wired |
| N16 | MISSING | crates/hover/ | not wired |
| N17 | MISSING | crates/hover/ | no hover windows exist |
| O01 | IN PROGRESS | target/swarm/web browsing.rs | web branch reads public pages only; no form filling or submit |
| O02 | PROVEN BY TEST | tauri/src/browser.rs:25-60 | agents_reach_websites_but_nothing_local (browser.rs:125) |
| O03 | MISSING | sh/browser-run.js:40 | take over and hand back exist, sign in is unavailable |
| O04 | PARTLY | cr/crew-core/src/agent_tools.rs:85; folder_output.rs | pages and txt, md, pdf, docx; no spreadsheet or picture |
| O05 | PARTLY | sh/preview.js:126; cr/crew-core/src/exports.rs | docx and pdf read back (library.rs:121); md untested; other programs unchecked |
| O06 | CODE ONLY | sh/canvas.js | no test |
| P01 | LIVE ONLY | sh/notch.js | no speaking state found |
| P02 | LIVE ONLY | sh/notch.js; cr/crew-core/src/notch.rs | logic tests tests/notch.rs |
| P03 | LIVE ONLY | tauri/src/windows.rs | tauri/tests/desktop.rs:440 |
| P04 | LIVE ONLY | tauri/src/windows.rs | displays and spaces |
| P05 | LIVE ONLY | sh/dock.js | native-dock.test.ts |
| P06 | LIVE ONLY | tauri/src/windows.rs:281 | desktop.rs:510 |
| P07 | LIVE ONLY | sh/notifications.js | native-main.test.ts:78 |
| P08 | LIVE ONLY | sh/notch.js | no test of approvals with notch off |
| Q01 | PARTLY | sh/settings.js; cr/crew-core/src/settings.rs | validation tested; no every-setting restart and effect test |
| Q02 | PROVEN BY TEST | lbs/routes_gateway.rs | the_chosen_model_answers_and_is_remembered (tests/models.rs:79); key sealed (:132) |
| Q03 | PARTLY | sh/settings-ui.js:60 | settings.rs:87 tests refused undos, not the value coming back |
| Q04 | MISSING | sh/settings.js:68-72 | English only; no right to left |
| Q05 | PROVEN BY TEST | sh/activity-data.js | counts a year of messages and reported usage (modules.test.ts:33) |
| Q06 | PARTLY | cr/crew-core/src/exports.rs; account_removal.rs | export tested (people/exports.rs:58); delete leaves the vault folder |
| Q07 | PARTLY | sh/shell.js:124-126 | downloads typed text only; no secret removal or preview |
| R01 | PROVEN BY TEST | cr/mcp-server/src/ | every_tool_answers (tests.rs:110), http_checks_the_token (:196), standard_input (:231) |
| R02 | PARTLY | lbs/custom_mcp.rs; routes_gateway.rs:65 | server can be added and called by hand; agents never see its tools, no approval card |
| R03 | MISSING | cr/mcp-server/src/clients.rs | clients get the whole vault; no eight note, 15 minute grant |
| R04 | MISSING | cr/app-directory/src/mcp/stdio.rs | engine tested (servers.rs:524) but no route or screen uses it |
| R05 | LIVE ONLY | lbs/enterprise.rs | enterprise/tests.rs |
| R06 | PROVEN BY TEST | lbs/enterprise.rs:238 | a_token_goes_to_the_department_server_only (enterprise/tests.rs:133) |
| R07 | PARTLY | lbs/main.rs | serve, crew, mcp, brain-mcp tested; init, connect, doctor commands not run |
| S01 | CODE ONLY | crates/workspace-core/examples/search_bench.rs | bench exists, no test, no result |
| S02 | LIVE ONLY | wc/search.rs | run bench on the Mac |
| S03 | LIVE ONLY | - | time cold start |
| S04 | LIVE ONLY | - | idle CPU and memory |
| S05 | PARTLY | sh/conversation.js:234; mv/NotesStudio.tsx | whole lists are drawn, no virtualising; unmeasured |
| S06 | LIVE ONLY | - | eight hour run (soak.rs covers meetings only) |
| S07 | PARTLY | cr/crew-core/src/store.rs; wc/state.rs | migrations tested (people/migrations.rs); no backup is made |
| S08 | MISSING | cr/crew-core/src/store.rs | no database backup or restore offer |
| S09 | CODE ONLY | - | not run by this audit |
| S10 | PARTLY | THIRD_PARTY_NOTICES.md | no licence list inside the app |
| S11 | MISSING | tauri/Cargo.toml | no updater, rollback or signing |
