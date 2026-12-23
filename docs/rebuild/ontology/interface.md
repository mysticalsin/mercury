# The interface

Detail pages of the [ontology audit](README.md). Read at commit `2690177`; paths and line numbers are from the root of the repository at that commit. "Bug, confirmed by reading" means the code was followed from both ends, not that it was run.

## I1. Unsent text has no owner
**Concept:** no "draft" with an owner (vault, thread or note), a lifetime and one home.

**Model fault**
- `apps/desktop/src/mercury/kept.ts:3`: one module-wide map, no vault in the key.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:77-80`: second map by note id, "" for the new note.
- `apps/desktop/src/shell/state.js:10`: third map.
- `apps/desktop/src/shell/state.js:38-41`: creates its entries.
- `apps/desktop/src/shell/first-run.js:24-36`: fourth, in localStorage.
- `apps/desktop/src/shell/native-host.js:16`: dock, notch and ask each get an empty unsaved map.

**Workarounds**
- `apps/desktop/src/shell/session-drafts.js:17-20`: checks the thread still exists.
- `apps/desktop/src/shell/session-drafts.js:34`: no storing outside the main window.
- `apps/desktop/src/shell/session-drafts.js:49`: no pruning there.
- `apps/desktop/src/shell/session-drafts.js:61`: no restoring there.
- `apps/desktop/src/shell/session-drafts.js:77`: no reconciling there.
- `apps/desktop/src/shell/session-drafts.js:48-59`: prunes by account and session (needed, stays).
- `apps/desktop/src/shell/session-drafts.js:76-105`: drops dead threads, confirms delivery (partly crash safety).
- `apps/desktop/src/shell/companion.js:21-25`: relays draft changes between two windows.
- `apps/desktop/src/shell/companion.js:74-76`: shares the map with the child window.
- `apps/desktop/src/shell/state.js:252`: chooses which map this window uses.
- `apps/desktop/src/shell/local-session.js:13-19`: deletes each store by hand at sign-out.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:99-102`: moves the draft's version after own changes.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:323`: reopens the new-note form if a draft exists.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:515-518`: moves typed text to the saved id.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:547`: deletes on discard.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:705`: deletes on note delete.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:1445`: deletes before using a template.
- `apps/desktop/src/mercury/views/MeetingsView.tsx:54-60`: "form is open" kept as text.
- `apps/desktop/src/mercury/recorder.ts:206`: reads the page's form by string key.
- `apps/desktop/src/mercury/recorder.ts:215`: clears it by key.
- `apps/desktop/src/mercury/recorder.ts:230`: reads the title by key.
- `apps/desktop/src/mercury/recorder.ts:329-332`: writes the form by key.
- `apps/desktop/src/mercury/Section.tsx:57`: separate `prompt` state to hand a question to Ask.
- `apps/desktop/src/mercury/Section.tsx:100-103`: sets it.
- `apps/desktop/src-tauri/src/server.rs:95-98`: fixed port range because drafts belong to the address.

**Harm so far**
- `bug, confirmed by reading`: nothing clears these maps on a vault switch (`apps/desktop/src/mercury/views/VaultView.tsx:29-34` calls the switch, `crates/local-brain-server/src/lib.rs:239-278` swaps the vault, the page is not reloaded). A new note, meeting form, task title, capture or question typed in vault A appears in vault B and can be saved there (`apps/desktop/src/mercury/views/NotesStudio.tsx:323`, `apps/desktop/src/mercury/views/MeetingsView.tsx:54-59`, `apps/desktop/src/mercury/recorder.ts:206-215`).
- Confirmed by reading, minor: text typed in the dock, notch or ask window stays in that window's own map and is lost if that page reloads (`apps/desktop/src/shell/native-host.js:13-20`). Whether this is wanted is not written anywhere.
- Confirmed by reading, minor: link fields (`apps/desktop/src/mercury/views/MindHomeView.tsx:100-101`) and task assignee and due (`apps/desktop/src/mercury/views/TasksBoard.tsx:24-25`) are lost on leaving the page; their neighbours stay.
- A draft of a note deleted elsewhere stays unreachable in memory (untidy only). Removed: "or switched away from": selecting the note again reaches it.

**Fix:** one draft store keyed by (vault or workspace, subject, field). Large. The vault-switch bug alone is small: clear or key by vault path. No stored data moves.

Verdict: holds in part, because the missing owner causes a real cross-vault leak, but session pruning and delivery confirmation are needed under any model.

## I2. The opened form of a locked note is a second note held beside the note
**Concept:** "locked, currently open" is one state of one note; the interface holds two objects and derives the state from booleans.

**Model fault**
- `apps/desktop/src/mercury/views/NotesStudio.tsx:360-361`: cache of {note, passphrase}.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:417-422`: opened, active, isLockedView, sealed.

**Workarounds**
- `apps/desktop/src/mercury/views/NotesStudio.tsx:427`: hides the draft while shown locked.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:456-459`: reopen and forget keep the copy in step.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:482-502`: two save paths (needed: two server calls).
- `apps/desktop/src/mercury/views/NotesStudio.tsx:536-546`: unlocks again on discard because the copy is stale.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:586`: copies pinned and version into the copy.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:612`: drops the copy after lock.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:623`: drops it after permanent unlock.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:644`: drops it on lock again.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:649-651`: ticks a checkbox in the draft, not the server.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:1083-1090`: buttons read `rawActive`.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:1101-1114`: lock button branches on sealed.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:1152`: saves over with `rawActive.version`.

**Harm so far**
- `bug, confirmed by reading`, minor (memory only, never disk): `apps/desktop/src/mercury/views/NotesStudio.tsx:360` says text and passphrase go when the page is left, and line 421 that the text must not leave this view; typed, unsaved text of a sealed note stays in the module map (lines 80, 433).

**Fix:** one client-side `OpenNote` with its draft, dropped together. Small to medium. The server must not be given the passphrase to hold, so the client copy stays.

Verdict: holds in part, because the flags and the orphaned draft would go, but a second decrypted copy in the client is deliberate security design.

## I3. Why something happened exists only as a sentence
**Concept:** a refusal or outcome has no kind, so code recognises it by its wording.

**Model fault**
- `crates/local-brain-server/src/reply.rs:39-40`: same sentence as `detail` and `error`.
- `crates/local-brain-server/src/crew/mod.rs:273`: workspace side sends `detail` only.

**Workarounds**
- `crates/local-brain-server/src/hand.rs:28-31`: re-reads the body to find its own refusal.
- `crates/local-brain-server/src/hand.rs:32`: searches for "error": to guess the shape.
- `apps/desktop/src-tauri/src/server.rs:86`: picks help by "newer version".
- `crates/crew-core/src/store.rs:214`: produces that wording.
- `crates/crew-core/src/backup.rs:163`: produces it.
- `crates/hover/src-rust/src/store.rs:111`: produces it.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:505-506`: counts "[REDACTED:" to learn something was removed.
- `crates/workspace-core/src/vault/notes.rs:118`: scrubs without saying so.
- `apps/desktop/src/mercury/api/client.ts:548-550`: accepts detail or error.
- `apps/desktop/src/shell/folders.js:11`: makes the label "Needs attention".
- `apps/desktop/src/shell/folders.js:16`: compares that label (same file, style only).
- `crates/local-brain-server/src/custom_mcp.rs:163`: status and reason in one string.
- `crates/local-brain-server/src/custom_mcp.rs:216`: the same.

**Harm so far:** none seen as a bug. `apps/desktop/src-tauri/src/server.rs:162-168` pins the wording in a test. A typed `code` already exists in one place (`crates/local-brain-server/src/enterprise.rs:459`).

**Fix:** an error code, and a `redacted` flag on save. Medium; no stored data.

Verdict: holds in part, because three places really parse text, while the rest is two response dialects or local style.

## I4. Server facts are copied into each screen and kept in step by hand
**Concept:** privacy, enterprise status and alerts have no single holder.

**Model fault**
- `apps/desktop/src/mercury/Section.tsx:52-54`: holds all three.
- `apps/desktop/src/mercury/views/ConnectionsView.tsx:84-88`: own privacy with an invented default.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:365`: own enterprise status.
- `apps/desktop/src/shell/mind.js:70-85`: own alert count.

**Workarounds**
- `apps/desktop/src/mercury/views/ConnectionsView.tsx:102`: fetches privacy again.
- `apps/desktop/src/mercury/views/ConnectionsView.tsx:110`: stores it.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:368-373`: fetches enterprise status again.
- `apps/desktop/src/mercury/views/EnterpriseGatewayView.tsx:95`: and again.
- `apps/desktop/src/mercury/Section.tsx:63-69`: pushes alerts back into the shell.
- `apps/desktop/src/shell/mind.js:72-75`: polls alerts separately.
- `apps/desktop/src/mercury/Section.tsx:93-96`: refetches on each page change.
- `apps/desktop/src/mercury/Section.tsx:108`: sends its whole privacy copy back.
- `apps/desktop/src/mercury/views/ConnectionsView.tsx:324-325`: sends its whole copy back.

**Harm so far**
- The server saves the whole object with no version check (`crates/local-brain-server/src/routes_gateway.rs:193-197`). Read and confirmed.
- `bug, confirmed by reading`, narrow: the assistants toggle (`apps/desktop/src/mercury/views/ConnectionsView.tsx:706-711`) is clickable before the load finishes or after it failed, and then sends the invented default: it turns the append-only protection off and resets `modelMode` to on_device_only and `storageMode` to this_mac (lines 84-88, 322-325).
- `possible, needs a run`: turning the on-device lock off by a stale copy needs a second window changing it while this page is open. In one window the lock toggle is on other pages, and this page reloads its copy when opened.
- `possible, needs a run`: after changing the assistants toggle and moving to Models, `Section` holds the old value until its refetch answers; a lock click in that gap restores it (`apps/desktop/src/mercury/Section.tsx:108`).

**Fix:** one store per resource and a patch-style privacy write. Small for privacy, medium overall.

Verdict: holds in part, because the privacy copies can overwrite each other, while the enterprise and alert copies are only extra fetches.

## I5. Kinds of window are flags, and a floating window pretends to be a companion
**Concept:** "main, dock, notch, ask, picture-in-picture child" is one enumeration with abilities.

**Model fault**
- `apps/desktop/src/shell/native-host.js:6-11`: floats, outside, hasNotch.
- `apps/desktop/src/shell/native-host.js:13-21`: fake `mercuryCompanion` for native windows.

**Workarounds**
- `apps/desktop/src/shell/state.js:154`: companion and not floats means real child.
- `apps/desktop/src/shell/state.js:207`: routes elsewhere.
- `apps/desktop/src/shell/state.js:249-253`: keeps history for non-companions.
- `apps/desktop/src/shell/state.js:305`: polling rate by `outside`.
- `apps/desktop/src/shell/state.js:358`: follows workspace if floating.
- `apps/desktop/src/shell/dock.js:28`: outside and floats.
- `apps/desktop/src/shell/dock.js:33`: host and floats.
- `apps/desktop/src/shell/dock.js:54`: host and floats.
- `apps/desktop/src/shell/dock.js:77`: three-way menu.
- `apps/desktop/src/shell/dock.js:107`: host or floats.
- `apps/desktop/src/shell/main.js:24-27`: screen from `host.view`, else dock.
- `apps/desktop/src/shell/companion.js:9`: support test.
- `apps/desktop/src/shell/companion.js:23`: relay if host.
- `apps/desktop/src/shell/companion.js:116`: `!host || host.view`.
- `apps/desktop/src/shell/notch.js:26-32`: wording by `outside`.
- `apps/desktop/src/shell/notch.js:61`: hasNotch.
- `apps/desktop/src/shell/notch.js:148`: hasNotch.
- `apps/desktop/src/shell/notch.js:196`: hasNotch.
- `apps/desktop/src/shell/notch.js:224`: outside.
- `apps/desktop/src/shell/mind.js:56`: not in a companion.
- `apps/desktop/src/shell/first-run.js:54`: not in a companion.
- `apps/desktop/src/shell/export-data.js:68`: not in a companion.
- `apps/desktop/src/shell/session-drafts.js:34`: not in a companion (also lines 49, 61, 77).
- `apps/desktop/src/shell/notifications.js:165`: not in a companion (also lines 188, 212).
- `apps/desktop/src/shell/notifications.js:23`: wording and checks by `outside` (also lines 35, 39, 40, 154).
- `apps/desktop/src/shell/shortcuts.js:26`: wording by `outside` (also lines 31, 40, 65, 71).
- `apps/desktop/src/shell/settings.js:109`: by `outside` (also line 115).
- `apps/desktop/src/shell/native-windows.js:151`: floats branch.
- `apps/desktop/src/shell/reader.js:161`: route elsewhere.
- `apps/desktop/src/shell/browser-run.js:148`: route elsewhere.
- `apps/desktop/src/shell/editor.js:80`: route elsewhere.
- `apps/desktop/src/shell/local-session.js:20`: close instead of redirect.

**Harm so far:** only the separate draft map in cause 1.

**Fix:** one `windowKind` (the Rust side already sends abilities, `apps/desktop/src/native.ts:110`). Medium.

Verdict: holds in part, because the flags would read better as one value, but reusing the companion is a stated choice (native-host.js:1-3) and nearly every branch stays.

## I6. Display labels are the identity of kinds
**Concept:** permission level, template, built-in model, skill and step event have no id apart from their English text.

**Model fault**
- `crates/crew-core/src/settings.rs:20`: permissions are sentences.
- `crates/crew-core/src/jobs.rs:19`: "Local tools".
- `crates/crew-core/src/model_status.rs:10`: "Local tools" again.
- `crates/crew-core/src/catalog.rs:66`: templates are names.
- `crates/crew-core/src/jobs.rs:504`: step sentence later read as an event.
- `crates/crew-core/src/model_run.rs:472`: the same.

**Workarounds: permission**
- `apps/desktop/src/shell/conversation.js:147`: compares "Read only" (also line 459).
- `apps/desktop/src/shell/first-job.js:34`: compares.
- `apps/desktop/src/shell/invoices.js:35`: compares.
- `apps/desktop/src/shell/local-tools.js:105`: compares.
- `apps/desktop/src/shell/page-chat.js:140`: compares.
- `apps/desktop/src/shell/save-file.js:9`: compares.
- `apps/desktop/src/shell/settings.js:158`: filters "Just do it" (also line 161).
- `apps/desktop/src/shell/rail.js:272`: option list (also 275, 280).
- `apps/desktop/src/shell/room-editor.js:20`: option list and compares (also 58, 61, 102).
- `apps/desktop/src/shell/editor.js:13`: option list.
- `apps/desktop/src/shell/teams.js:99`: repeats default.
- `apps/desktop/src/shell/agents.js:108`: repeats default.
- `apps/desktop/src/shell/schedule-details.js:66`: repeats "Ask me first".

**Workarounds: model**
- `apps/desktop/src/shell/first-run.js:75-76`: regex and literal.
- `apps/desktop/src/shell/model-picker.js:7`: re-cuts the prefix.
- `apps/desktop/src/shell/page-chat.js:139`: compares literal.

**Workarounds: template, skill, step, other**
- `apps/desktop/src/shell/conversation.js:107-108`: greeting by template name.
- `apps/desktop/src/shell/composer-options.js:11`: by template name (also 13-14).
- `apps/desktop/src/shell/first-job.js:9-20`: table by name (also line 79).
- `apps/desktop/src/shell/editor.js:11`: preset names.
- `apps/desktop/src/shell/history-worker.js:30-64`: rules and teams by name.
- `apps/desktop/src/shell/discovery-view.js:7`: match by template.
- `apps/desktop/src/shell/teams.js:10`: match by template.
- `apps/desktop/src/shell/first-run.js:174`: template or lower-cased name.
- `apps/desktop/src/shell/skills.js:51`: built-in skill by name.
- `apps/desktop/src/shell/activity-data.js:25`: finds a time by step text.
- `apps/desktop/src/shell/activity-data.js:30`: the same, old jobs only (`usageAt` is set now).
- `apps/desktop/src/shell/schedule-details.js:50`: renames "Run now" to "Manual".
- `apps/desktop/src/shell/rooms.js:18`: slot "Room feedback".
- `crates/workspace-core/src/gateway.rs:331`: writes the magic `source_app` "mac-synced".
- `apps/desktop/src/mercury/smart.ts:12`: reads it as "has any source app".

**Harm so far**
- `bug, confirmed by reading`: the smart folder "Synced from this Mac" also lists copies from online accounts (Gmail, GitHub and so on), because they carry `source_app` too (`crates/local-brain-server/src/cloud_sync.rs:120`, `crates/workspace-core/src/connectors.rs:719`, `apps/desktop/src/mercury/smart.ts:12`).
- Otherwise none seen.

**Fix:** fix mac-synced now (small). Stable ids everywhere is large and needs a data migration.

Verdict: holds in part, because mac-synced bites, while the other names are fixed catalogue values with no user rename and no harm shown.

## I7. "What is open" is not one thing
**Concept:** page and item should be one route that both halves read and write.

**Model fault**
- `apps/desktop/src/shell/shell.js:15-23`: `mindViews` route table.
- `apps/desktop/src/mercury/places.ts:2-19`: second table.
- `apps/desktop/src/mercury/Section.tsx:37-39`: FLUSH, ITEM, PAGES.

**Workarounds**
- `apps/desktop/src/shell/mind.js:27-31`: writes `s.sub` and the address directly.
- `apps/desktop/src/shell/mind.js:36`: decodes the address for React.
- `apps/desktop/src/shell/mind.js:88-89`: kind-to-page map.
- `apps/desktop/src/mercury/places.ts:22-29`: second kind-to-page map.
- `apps/desktop/src/mercury/Section.tsx:60-61`: splits sub into page or item.
- `apps/desktop/src/mercury/Section.tsx:139`: passes "mac" and "mcp" as places (they are keys of `places`, not stray pages).
- `apps/desktop/src/mercury/Section.tsx:254`: maps sub to a tab.
- `apps/desktop/src/mercury/views/ConnectionsView.tsx:52-55`: tab held privately, address not updated.
- `apps/desktop/src/mercury/views/GraphExplorer.tsx:65`: private tab.
- `apps/desktop/src/mercury/views/NotesStudio.tsx:408-416`: guesses the open note.
- `apps/desktop/src/mercury/views/MeetingsView.tsx:53`: private selection.
- `apps/desktop/src/mercury/views/MeetingsView.tsx:88-92`: follows the address only when it changes.
- `apps/desktop/src/mercury/views/MeetingsView.tsx:105`: falls back to the first.
- `apps/desktop/src/mercury/recorder.ts:428`: hard-codes "#mind/meetings".
- `apps/desktop/src/shell/panes.js:76`: rewrites the address by hand.
- `apps/desktop/src/shell/settings-search.js:145-149`: compares what is drawn, not the address.
- `apps/desktop/src/shell/rail.js:22`: panels identified by label (also 24-44, 271).
- `apps/desktop/src/shell/panel-loading.js:6-12`: layouts keyed by label.
- `apps/desktop/src/shell/preview.js:15-18`: branches on label.

**Harm so far**
- `bug, confirmed by reading`: choosing another meeting does not change the address (`apps/desktop/src/mercury/views/MeetingsView.tsx:276`), so opening the first meeting's link again leaves the second one shown (lines 88-92).
- Comments show friction: `apps/desktop/src/mercury/views/NotesStudio.tsx:408`, `apps/desktop/src/shell/settings-search.js:145`.
- "Canvas" names two pages (`apps/desktop/src/shell/mind.js:89`, `apps/desktop/src/shell/notch.js:72`); "Connections" two (`apps/desktop/src/shell/shell.js:21` and `shell.js:27`, report said line 11). Untidy only.

**Fix:** write the selection to the route (small for meetings); one route table (medium).

Verdict: holds, because private selections beside the address cause a visible wrong result (the label-keyed panels are the weakest part).

## I8. The shell and the React section are two clients and two design systems
**Concept:** session identity, the "may I contact this address?" question and class names should be shared.

**Model fault**
- `apps/desktop/src/shell/style.css:82`: `.danger` means red text with `!important`; React uses it for a red button.

**Workarounds**
- `apps/desktop/src/shell/api.js:6-32`: fetch wrapper one.
- `apps/desktop/src/mercury/api/client.ts:528-553`: wrapper two.
- `apps/desktop/src/mercury/audio.ts:81-90`: wrapper three.
- `apps/desktop/src/shell/api.js:25`: ask then retry.
- `apps/desktop/src/mercury/api/client.ts:549`: the same.
- `apps/desktop/src/mercury/audio.ts:88`: the same.
- `apps/desktop/src/shell/api.js:3`: one `ApiError`.
- `apps/desktop/src/mercury/api/client.ts:522`: another.
- `apps/desktop/src/mercury/styles/rain.css:382-392`: overrides the red.
- `apps/desktop/src/test/contrast.test.ts:36-48`: guards the collision.
- `apps/desktop/src/shell/ui.js:180`: shell uses `destructive` instead.

**Harm so far**
- `apps/desktop/src/mercury/styles/rain.css:382` records that words on red buttons were hidden (fixed and tested).
- Considered and dropped: "section requests skip the session-ended check". They do not. `crates/local-brain-server/src/crew/guard.rs:166-167` runs `state.read` after the cookie check for every section route, and `crates/crew-core/src/store.rs:248-264` refuses a deleted account or a signed-out server with 410. The launch token is new on each start (`crates/local-brain-server/src/crew/launch.rs:125-133`) unless set by environment. Only difference: the React side shows the error instead of closing the tab. The `/mcp` and OAuth callback exceptions are deliberate (`guard.rs:155-157`).

**Fix:** one request function; namespaced classes. Medium.

Verdict: holds in part, because the duplication is real, but the security-looking harm is wrong: the server enforces the session.

## I9. A setting has no identity; it is its position in rendered HTML
**Concept:** settings and sections should be declared records with ids.

**Model fault**
- `apps/desktop/src/shell/settings-search.js:5-6`: finds settings by `h4` and `h3`, by index.
- `apps/desktop/src/shell/settings-search.js:23-31`: renders every page to list them, route `settings/<page>/<index>`.

**Workarounds**
- `apps/desktop/src/shell/settings-search.js:14-22`: synonyms keyed by label text.
- `apps/desktop/src/shell/settings-search.js:51-58`: renders all pages per keystroke.
- `apps/desktop/src/shell/settings-search.js:98-108`: jumps by index.
- `apps/desktop/src/shell/settings-search.js:145-149`: deferred highlight by index.
- `apps/desktop/src/shell/settings.js:200-202`: regex over its own HTML for section links.
- `apps/desktop/src/shell/settings.js:28`: table by page key.
- `apps/desktop/src/shell/settings.js:29`: second table.
- `apps/desktop/src/shell/settings.js:47`: third table.
- `apps/desktop/src/shell/settings-ui.js:48-49`: another label table for "saved".

**Harm so far:** none seen. All seven synonym labels still match. Renaming one would silently drop its synonyms.

**Fix:** declare settings as data. Medium.

Verdict: holds, because ids would remove the index routes, the label keys and the HTML regex, though nothing is broken yet.

## I10. "Something that needs you" is not one concept
**Concept:** room task, reminder, note check, workflow proposal and job share no shape.

**Model fault**
- `apps/desktop/src/shell/state.js:22-29`: per-kind `if` chain.

**Workarounds**
- `apps/desktop/src/shell/native-windows.js:15-16`: title per kind.
- `apps/desktop/src/shell/notch.js:72-77`: open command per kind.
- `apps/desktop/src/shell/notch.js:94-95`: title and body per kind.
- `apps/desktop/src/shell/notifications.js:116`: command per kind.
- `apps/desktop/src/shell/attention.js:10-13`: card per kind (needed: different cards).
- `apps/desktop/src/shell/state.js:239`: DOM attribute per kind.
- `apps/desktop/src/shell/conversation.js:260`: card per kind.
- `apps/desktop/src/shell/notch.js:62`: the string "preview" stands for a job (also 72, 92, 166, 178).
- `apps/desktop/src/shell/notifications.js:137`: glues workspace and job id into a tag.
- `apps/desktop/src/shell/native-windows.js:48`: recovers the id by splitting at "-".

**Harm so far**
- `possible, needs a run`: an alert banner is made with no tag (`apps/desktop/src/shell/mind.js:80`), gets a random UUID (`apps/desktop/src/shell/native-notices.js:10`), and after a page reload a click splits it and says "This is no longer here" (`apps/desktop/src/shell/native-windows.js:41-48`). Job tags are safe: job ids have no dash.

**Fix:** one title and open-command function per item; structured banner id. Small to medium.

Verdict: holds in part, because titles and commands are mapped in several files, but the kinds really have different states and cards.

## I11. A visit of setup is inferred from a variable, two flags and the DOM
**Concept:** "setup is running" should be one state with a clear end.

**Model fault**
- `apps/desktop/src/shell/first-run.js:22`: `visit` variable.

**Workarounds**
- `apps/desktop/src/shell/first-run.js:52`: clears on workspace switch.
- `apps/desktop/src/shell/first-run.js:55-58`: ends when the dialog closed.
- `apps/desktop/src/shell/first-run.js:60-64`: completion seen elsewhere.
- `apps/desktop/src/shell/first-run.js:66-68`: admin rights lost.
- `apps/desktop/src/shell/first-run.js:70-72`: reopens or begins.
- `apps/desktop/src/shell/local-session.js:17`: deletes saved step at sign-out.

**Harm so far:** none; a comment only.

**Fix:** none needed.

Verdict: rejected, because `visit` already is the state and each listed line handles an outside event (switch, close, rights, completion, sign-out) that any state object must also handle.

## Looked like one, is not
- `Desk` sent to the Rust shell: deliberate one-way projection.
- Window labels in Rust and capability files: one clean mapping.
- Focus and scroll restoration (`apps/desktop/src/shell/state.js:44-100`): rendering technique.
- `apps/desktop/src/mercury/kept.ts:20-22` forced redraw: React subscription timing.
- Window hide, pointer pass-through, full-screen delay: platform quirks.
- Request ids in `apps/desktop/src/shell/session-drafts.js`: crash safety.
- "Words typed while saving" (`apps/desktop/src/mercury/views/NotesStudio.tsx:517`): ordinary concurrency.
- `apps/desktop/src/mercury/words.ts` `NAMES`: display table for ids.
- Checkbox by position and wikilink by title: note format, not the interface model.

## Not read, or only partly
- As in the original: most other shell files were opened only at cited or searched lines; `audio.ts` and CSS by search; `tray.rs`, `notices.rs`, `shortcuts.rs`, `lib.rs` not read.
- This check ran nothing; vault switch behaviour and the privacy race are from reading.
