# The Mac

Detail pages of the [ontology audit](README.md). Read at commit `2690177`; paths and line numbers are from the root of the repository at that commit. "Bug, confirmed by reading" means the code was followed from both ends, not that it was run.

## M1. A window's number does not reach accessibility reads
**Concept:** a window is one thing with the window server's number, carried to every read and input.

**Model fault**
- crates/hover/src-rust/src/model.rs:58-63: `WindowInfo` has `id`.
- crates/hover/src-rust/native/desktop.m:1267: the scan takes pid and a rectangle, no number.
- crates/hover/src-rust/native/desktop.m:555-563: `windowNumber()` exists; bounds cannot tell two windows apart.

**Workarounds**
- crates/hover/src-rust/native/desktop.m:840-859: finds a window by frame within 4 px.
- crates/hover/src-rust/native/desktop.m:872: picks a display's browser window that way.
- crates/hover/src-rust/native/desktop.m:1261: private check runs on the bounds match.
- crates/hover/src-rust/native/desktop.m:1302-1304: accepts the focused window if its frame matches.
- crates/hover/src-rust/native/desktop.m:1306-1324: else first exact frame, else 80% overlap.
- crates/hover/src-rust/native/desktop.m:2145-2147: compares the pinned browser window by bounds.
- crates/local-brain-server/src/crew/hover/gate.rs:432: browser only, focused window number must equal top.

Considered and dropped: crates/hover/src-rust/src/platform/macos.rs:423-429, 1167-1171, 1238-1242 and crates/local-brain-server/src/crew/hover/gate.rs:101-105 compare id and then look for change (moved, renamed, other page). That is safety before acting and stays.

**Harm**
- **possible, needs a run.** For apps that are not browsers, crates/local-brain-server/src/crew/hover/gate.rs:429-433 judges the top window's title, while the scan may read another window with the same frame. docs/rebuild/HOVER.md describes the number check for browsers only.

**Fix:** find every accessibility window by number and fail closed when there is none; the frame matching goes, and the browser rule reads the page of that window. Medium, no stored data.

Verdict: holds in part: the frame matching would go, the change checks would not.

## M2. A meeting action and its task have no link, and "due" is any phrase
**Concept:** one commitment with an id and a real date, or no date. (Same root as notes cause 8.)

**Model fault**
- crates/workspace-core/src/meetings.rs:16-21: `due` is free text, no id.
- crates/workspace-core/src/meetings.rs:408-422: returns "by friday", "next week" and similar.
- crates/workspace-core/src/vault.rs:852-853: a task refuses a due date that is not a date.

**Workarounds**
- crates/workspace-core/src/meetings.rs:25: owner and due are guessed from the text, never stored.
- crates/workspace-core/src/meetings.rs:383-406: guesses the owner from "@" or "will".
- crates/local-brain-server/src/vault_routes.rs:397: the task points back by "[[meeting title]]".
- crates/local-brain-server/src/vault_routes.rs:399: "already made" is same text and source.
- crates/local-brain-server/src/vault_routes.rs:403-404: copies owner and due strings across.
- crates/workspace-core/src/hindsight.rs:669-671: looks up the meeting by lower-cased title.

**Harm**
- **bug, confirmed by reading.** crates/local-brain-server/src/vault_routes.rs:404 passes "by friday" to `save_task`, which refuses it. The collect at crates/local-brain-server/src/vault_routes.rs:409 stops there, after earlier tasks were saved and without announcing them (crates/local-brain-server/src/vault_routes.rs:413). The button fails again at that action.
- **bug, confirmed by reading.** Renaming the meeting or editing the action text makes duplicates.

**Fix:** ids on actions, stored on the task, and the spoken phrase kept apart from an optional date. Medium. The smallest fix for the first bug is to pass only real dates.

Verdict: holds: nothing documents free-text due dates as input for tasks.

## M3. Consent to an action is modelled twice and rejoined by matching strings
**Concept:** one request for consent, naming the exact action and what was seen.

**Model fault**
- crates/hover/src-rust/src/engine.rs:2732: Hover's own `Review` card, 45 s (crates/hover/src-rust/src/engine.rs:275).
- crates/local-brain-server/src/crew/hover/gate.rs:144-149: Mercury's `Grant`, 45 s (crates/local-brain-server/src/crew/hover/gate.rs:46).

**Workarounds**
- crates/local-brain-server/src/crew/hover.rs:309-319: status merges the two cards.
- crates/local-brain-server/src/crew/hover.rs:347-350: approve tries the gate's card, then Hover's.
- crates/local-brain-server/src/crew/hover.rs:354-355: a yes becomes a Grant from two strings.
- crates/local-brain-server/src/crew/hover/gate.rs:218-228: matches label, `starts_with` and `contains(app)`.
- crates/local-brain-server/src/crew/hover/gate.rs:562-564: rebuilds label and description to match.
- crates/hover/src-rust/src/engine.rs:3464: Hover card for a control action.
- crates/hover/src-rust/src/engine/agent.rs:883: the same in the agent loop.
- crates/hover/src-rust/src/engine/launch.rs:131: Hover card before opening.
- crates/hover/src-rust/src/engine/chrome.rs:118: Hover card before closing a tab.
- crates/hover/src-rust/src/guard.rs:332-489: Hover's own allow or confirm rules.

Considered and dropped: the cards in codex_thread.rs, post_tabs.rs and retail.rs belong to features Mercury leaves out (docs/rebuild/HOVER.md). crates/crew-core/src/module.rs:164 is consent for a different surface, not a second card for one action.

**Harm**
- **bug, confirmed by reading.** Only `send` reads the Grant (crates/local-brain-server/src/crew/hover/gate.rs:564). Closing a Chrome tab shows Hover's card (crates/hover/src-rust/src/engine/chrome.rs:118) and then the gate asks again (crates/local-brain-server/src/crew/hover/gate.rs:799): two yeses for one action.
- **possible, needs a run.** Opening an app Hover calls sensitive, such as System Settings (crates/hover/src-rust/src/guard.rs:424-429), asks at crates/hover/src-rust/src/engine/launch.rs:131 and again at crates/local-brain-server/src/crew/hover/gate.rs:755.

**Fix:** the host supplies the single approver to Hover and receives the action value; `Grant`, `take_grant` and the card merge go. Medium. The blocking rules in guard.rs stay.

Verdict: holds in part: two askers are real, but guard's blocking rules and Mercury's wrapper boundary are deliberate.

## M4. Hover came in as a whole app, not as Mac control
**Concept:** one assistant with one memory, one set of services and one permission model.

**Model fault**
- crates/local-brain-server/src/crew/hover.rs:225: `Runtime::new` brings its own database, settings and journal.

**Workarounds**
- crates/local-brain-server/src/crew/hover.rs:101-105: rewrites Hover's error texts by keyword.
- crates/local-brain-server/src/crew/hover.rs:108-119: guesses the answer from the JSON shape.
- crates/local-brain-server/src/crew/hover.rs:435-443: separate database and version for backups.
- crates/local-brain-server/src/crew/hover.rs:445-458: separate check, backup and daily copy.
- crates/local-brain-server/src/crew/hover.rs:288-295: separate erase of all Hover keeps.
- crates/local-brain-server/src/crew/hover.rs:617-624: the only way to forget, all or nothing.
- crates/hover/src-rust/src/engine.rs:2772-2773: "remember" goes to Hover's own memory.
- crates/hover/src-rust/src/store.rs:123: its own `facts` table.
- apps/desktop/src/shell/native-settings.js:9-14: one permission list ("screenRecording").
- apps/desktop/src/shell/hover.js:43-47: a second ("capture").
- crates/local-brain-server/src/crew/hover.rs:594-598: a second way to ask macOS.

Considered and dropped: the dead-end client, forced preferences and overrides (crates/local-brain-server/src/crew/hover.rs:91, 206-222, 230-232), the brain overrides and the refusing driver methods are the deliberate safety boundary (docs/rebuild/HOVER.md). The event filter is a plain mapping. The duplicate Rect, Display and permission types have no translating code. "URL, tab and display methods only bail" was also wrong for crates/local-brain-server/src/crew/hover/gate.rs:678-697, which pass through.

**Harm**
- A memory saved through Hover is in no Mercury list, search or graph; no route in hover.rs reads it (crates/local-brain-server/src/crew/hover.rs:627-640). Confirmed by reading.
- docs/rebuild/HOVER.md ("Stored") says it is a second database, not in the account export, although PLAN.md asks for one.
- **possible, needs a run.** Hover's permission request skips the shell's "asked already" memory (apps/desktop/src-tauri/src/shell.rs:108-109).

**Fix:** keep driver, frame and planner; send memory and history to Mercury's stores; one permission model. Large; Hover's facts and history must be moved.

Verdict: holds in part: the second store and permissions are real, the switched-off services are deliberate.

## M5. Nothing owns "what this app, window or page is"
**Concept:** one classification of a surface from identity and address.

**Model fault**
- Lists in three layers that disagree.

**Workarounds**
- crates/local-brain-server/src/crew/hover/places.rs:20: private apps by bundle.
- crates/local-brain-server/src/crew/hover/places.rs:34: by name.
- crates/local-brain-server/src/crew/hover/places.rs:43: private windows by title.
- crates/local-brain-server/src/crew/hover/places.rs:54-61: browsers by bundle patterns.
- crates/local-brain-server/src/crew/hover/places.rs:74: web apps by bundle.
- crates/local-brain-server/src/crew/hover/places.rs:81: banks by bundle.
- crates/local-brain-server/src/crew/hover/places.rs:97: banks by title.
- crates/local-brain-server/src/crew/hover/places.rs:107: banks by address.
- crates/local-brain-server/src/crew/hover/places.rs:116: banks by host.
- crates/local-brain-server/src/crew/hover/places.rs:179: vaults by host.
- crates/local-brain-server/src/crew/hover/places.rs:195-196: browser by bundle or `web`.
- crates/local-brain-server/src/crew/hover/places.rs:205-237: judges titles.
- crates/local-brain-server/src/crew/hover/places.rs:262-276: judges addresses.
- crates/local-brain-server/src/crew/hover/places.rs:191-193: Mercury by pid or bundle.
- crates/local-brain-server/src/crew/hover/places.rs:232-235: Mercury by "mercury" in a title.
- crates/hover/src-rust/src/navigation.rs:576-601: browser by display name.
- crates/hover/src-rust/src/guard.rs:48-56: own vault and private lists.
- crates/hover/src-rust/src/guard.rs:73-75: own sensitive list, English.
- crates/hover/src-rust/src/guard.rs:228-260: applies them.
- crates/hover/src-rust/native/desktop.m:478-483: browser by bundle substring.
- crates/hover/src-rust/native/desktop.m:494-508: own private-window words.
- crates/hover/src-rust/native/desktop.m:1177-1178: English "private" only.
- crates/hover/src-rust/native/desktop.m:1278-1279: a fourth browser substring list.
- crates/hover/src-rust/native/desktop.m:583: Chrome singled out by bundle.
- crates/hover/src-rust/src/platform/macos.rs:652: browser name to bundle map.

Considered and dropped: crates/crew-core/src/computer/look.rs:32-54 is a list of private folders for agent commands, not a surface.

**Harm**
- **bug, confirmed by reading.** `org.chromium.chromium` and `org.mozilla.nightly` are browsers to crates/local-brain-server/src/crew/hover/places.rs:55 but not to crates/hover/src-rust/native/desktop.m:478-483, so the page read refuses them (crates/hover/src-rust/native/desktop.m:888) although docs/rebuild/HOVER.md lists Chromium.
- A page whose title contains "mercury" is refused (crates/local-brain-server/src/crew/hover/places.rs:232-235). The comment shows it is on purpose, to protect the approval buttons: a cost, not a bug.
- crates/hover/src-rust/src/guard.rs:261 uses names that miss Canary and Beta, so its toolbar check is skipped. The native check still blanks a private window's address (crates/hover/src-rust/native/desktop.m:590-591). Drift, no bug shown.

**Fix:** one classifier at the driver boundary returning a kind, used by all layers; recognise Mercury's page by its local address. Medium.

Verdict: holds: the lists disagree in a way that already refuses a supported browser.

## M6. Recording and meeting note are two records with no link
**Concept:** a meeting has one id; recording, transcript and note are its parts.

**Model fault**
- crates/voice/src/meeting.rs:78-86: a recording has no "filed" state.
- crates/workspace-core/src/meetings.rs:39-45: a note has no recording id.

**Workarounds**
- apps/desktop/src/mercury/recorder.ts:207-216: writes the note, then deletes the recording.
- apps/desktop/src/mercury/recorder.ts:216: swallows a failed delete.
- apps/desktop/src/mercury/views/Recorder.tsx:31: any recording still there counts as unfinished.
- apps/desktop/src/mercury/recorder.ts:209: speakers become "You:" and "Others:" text.
- crates/workspace-core/src/meetings.rs:192-193: those words are stripped off again.

Considered and dropped: the date and title made from the start time (apps/desktop/src/mercury/recorder.ts:202-208) are ordinary.

**Harm**
- **bug, confirmed by reading (rare trigger).** If the delete fails, or the window closes after the note is written, the recording shows "Make note" (apps/desktop/src/mercury/views/Recorder.tsx:22), and pressing it writes a second note (apps/desktop/src/mercury/recorder.ts:284-292, 151).
- "A typed line starting You: loses it": removed; it only affects the extracted actions, and the comment intends it.

**Fix:** recording id on the note, recording marked filed, speakers passed as data. Medium.

Verdict: holds: deleting last is deliberate crash safety, and only a link would stop the duplicate.

## M7. "What kind of file is this" is decided again by each caller
**Concept:** one format per file, detected once, with capabilities and limits; a page or draft is a role.

**Model fault**
- crates/crew-core/src/catalog.rs:9: one list mixes roles (Pages) with media kinds.

**Workarounds**
- crates/crew-core/src/extract.rs:16-21: accepted endings.
- crates/crew-core/src/extract.rs:68-92: ending to MIME and kind.
- crates/crew-core/src/extract.rs:130-136: size limits by purpose.
- crates/crew-core/src/folder_io.rs:19-23: second accepted list.
- crates/crew-core/src/folder_io.rs:110-120: second set of limits.
- crates/crew-core/src/previews.rs:8: third list.
- crates/crew-core/src/previews.rs:68-72: format from field, MIME or name.
- crates/crew-core/src/jobs.rs:287: chat limit again, by `type`.
- apps/desktop/src/shell/add-knowledge.js:15-16: accept lists repeated.
- apps/desktop/src/shell/document-view.js:7: format from field, MIME or name.

Considered and dropped: role checks in library.rs, `type == "Images"` tests in runner.rs, model_run.rs and transcription.rs (correct use of a kind), CSV checks in finance_csv.rs and revenue.rs (the feature needs a CSV), and the text converter in connectors/documents.rs.

**Harm**
- Folder import skips code and log files that upload accepts. The shell's knowledge list excludes them too (apps/desktop/src/shell/add-knowledge.js:16), so it looks intended: removed as harm. None seen.

**Fix:** one `Format` type owning ending, MIME, kind, limits and capabilities. Medium; splitting role from kind needs stored values mapped.

Verdict: holds in part: the repeated format lists are real; the role and feature checks would stay.

## M8. The person's time zone has no single owner
**Concept:** one "person's clock" that says what today is.

**Model fault**
- crates/crew-core/src/settings.rs:55: `zone` defaults to the word "Automatic".

**Workarounds**
- crates/crew-core/src/finance_csv.rs:90-97: resolves the zone or uses the computer's.
- crates/crew-core/src/runner.rs:85-99: the same again.
- crates/crew-core/src/todos.rs:50-58: falls back to a zone the client sends.
- crates/crew-core/src/schedules.rs:201: refuses "Automatic".
- crates/workspace-core/src/alerts.rs:241: computer zone only.
- crates/workspace-core/src/insights.rs:70: computer zone only.
- crates/workspace-core/src/genui.rs:160: computer zone only.
- crates/workspace-core/src/hindsight.rs:793: computer zone only.
- crates/workspace-core/src/meetings.rs:613: computer zone only.
- crates/local-brain-server/src/agent.rs:425: computer zone only.
- crates/orbs-runtime/src/lib.rs:371: computer zone only.
- apps/desktop/src/mercury/recorder.ts:202-204: computer zone.
- apps/desktop/src/shell/time.js:4-17: profile zone.

**Harm**
- **bug, confirmed by reading.** With a chosen zone that differs from the computer's, "today" and "overdue" differ between to-dos and vault tasks near midnight.

**Fix:** one resolver on the server used by both sides. Small, no data moved.

Verdict: holds: no document makes the vault side ignore the profile zone.

## M9. A Hover run has no cancel handle of its own
**Concept:** a run is one object with its id and cancel signal from the moment it is asked for.

**Model fault**
- crates/hover/src-rust/src/engine.rs:1805: the host passes an id, but the engine makes the ticket later, so a stop before that must be counted by the host.

**Workarounds**
- crates/local-brain-server/src/crew/hover.rs:388-389: saves stop and emergency counters.
- crates/local-brain-server/src/crew/hover.rs:406-408: compares them.
- crates/local-brain-server/src/crew/hover.rs:416-419: polls every 20 ms and stops twice.
- crates/local-brain-server/src/crew/hover/gate.rs:156: a stop counter in the gate.
- crates/local-brain-server/src/crew/hover/gate.rs:302-304: reads both as a mark.
- crates/local-brain-server/src/crew/hover/gate.rs:487-497: borrows `lock.holder()` for calls with no ticket.

Considered and dropped: `running` (crates/local-brain-server/src/crew/hover.rs:50) is ordinary view state; `refused` (crates/local-brain-server/src/crew/hover/gate.rs:155) remembers a "no".

**Harm:** none seen. crates/local-brain-server/src/crew/hover.rs:387 and docs/rebuild/HOVER.md state that a stop before the run begins must count, and the code meets it.

**Fix:** create the run handle in the host and pass it to engine and driver. Medium, mostly inside Hover.

Verdict: holds in part: the late ticket causes the counters; the id itself already exists.

## M10. A focused control is a string, and actions without a control get a stand-in
**Concept:** a focused control has fields; an action has a control or none.

**Model fault**
- crates/hover/src-rust/native/desktop.m:2606-2608: "role|label|x,y,w,h".
- crates/hover/src-rust/src/model.rs:662-719: stand-in targets with roles "system" and "window".

**Workarounds**
- crates/hover/src-rust/native/desktop.m:2603-2604: replaces bars so the split survives.
- crates/local-brain-server/src/crew/hover/gate.rs:92-93: splits the string.
- crates/local-brain-server/src/crew/hover/gate.rs:111-112: excludes the role "system" from "is it still there".
- crates/local-brain-server/src/crew/hover/gate.rs:567-568: splits again.
- crates/local-brain-server/src/crew/hover/gate.rs:592: splits a third time.

Considered and dropped: crates/hover/src-rust/src/model.rs:385-398 reads the person's words ("click X"), and the per-frame ids at crates/hover/src-rust/src/model.rs:154-156 compensate for nothing.

**Harm:** none seen.

**Fix:** return a focused-control struct and make the action's target optional. Small to medium.

Verdict: holds in part: the string and the stand-ins are real; the goal parsing and ids are not this.

## M11. An invoice's standing is its report wording
**Concept:** an invoice has an identity and a status; money is amount plus currency.

**Model fault**
- crates/crew-core/src/invoices.rs:64-78: `reason` holds display text, "" meaning eligible.

**Workarounds**
- crates/crew-core/src/invoices.rs:66: matches a held invoice by lower-cased row id.
- crates/crew-core/src/invoices.rs:80: tone depends on empty reason.
- crates/crew-core/src/invoices.rs:92: sorting depends on empty reason.
- crates/crew-core/src/invoices.rs:98: eligible means `reason == ""`.
- crates/crew-core/src/invoices.rs:111: parses the formatted amount back.
- crates/crew-core/src/invoices.rs:132-138: rebuilds dispute holds from reports by the word "Disputed".
- crates/crew-core/src/invoices.rs:173: lower-cases the id again.
- crates/crew-core/src/invoices.rs:197: eligible means empty reason.

**Harm:** none seen. Changing that word would drop the holds recorded in old reports.

**Fix:** a status enum and a stored hold per invoice. Small; old reports keep their text.

Verdict: holds: state is read back from display text.

## Looked like one, is not
- Private-window and password-field word lists in four languages: macOS gives no flag (their duplication is in 5).
- Re-reading window and clipboard before acting: safety.
- Two timestamp forms and date-only fields: each boundary converts cleanly.
- "Version" as row number, schema number and content hash: different things.
- `next = 0` for "no next run": untidy only.
- Dictation, clips and speech models: no model fault found.
- `REFLEXDESK_TARGET_PID`: only narrows access.
- Language settings (`auto` or a code; OCR fixed to English): a limit.

## What was not read, or only searched
- Hover parts not reached inside Mercury (voice, fish, firecrawl, youtube, phone, mcp, bridge, accounts, connections, shell, theme, doctor, other platforms, shopping and retail engines); not checked against build features.
- Hover reached but only partly read: engine.rs and engine/, guard.rs, navigation.rs, providers.rs, settings.rs, workflow.rs, preview.rs, desktop.m.
- Voice audio and model download; macos-bridge audio, notices, quit, power.
- Crew folders, schedules logs, computer/, office and most report bodies.
- Most of format.rs; the front ends beyond the cited files.
