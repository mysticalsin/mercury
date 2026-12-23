# People, folders and the two stores

Detail pages of the [ontology audit](README.md). Read at commit `2690177`; paths and line numbers are from the root of the repository at that commit. "Bug, confirmed by reading" means the code was followed from both ends, not that it was run.

## P1. An account is identified by its email address
**Concept:** a person has no identity of their own. The address, which can be deleted and reused, is the key everywhere. The right model: a permanent account id that all rows and records refer to, with the address as an attribute.
**Evidence:** crates/crew-core/migrations/001_base.sql:2 (`address TEXT PRIMARY KEY`); address-valued columns at crates/crew-core/migrations/001_base.sql:16,18,25,28,38,52,62, crates/crew-core/migrations/actions.sql:4, crates/crew-core/migrations/010_note_checks.sql:10, crates/crew-core/migrations/012_attention_order.sql:4, crates/crew-core/migrations/013_local_sessions.sql:5, crates/crew-core/migrations/014_notch_cards.sql:4. A second identity, `instance`, was added later (crates/crew-core/migrations/011_account_instances.sql:1-3).
**Workarounds:**
- crates/crew-core/migrations/011_account_instances.sql:5-8: trigger gives each lifetime of an address an id
- crates/crew-core/src/store.rs:192-195: binds the process to address plus instance
- crates/crew-core/src/store.rs:248-256: every session check compares address plus instance
- crates/crew-core/src/brain_mcp.rs:83-89: remembers the instance to detect recreation
- crates/crew-core/src/backup.rs:576-579: notes a pending deletion by instance
- crates/crew-core/src/backup.rs:585-594: confirms the deletion by instance
- crates/local-brain-server/src/crew/mod.rs:94-100: reads and binds the instance at start
- crates/local-brain-server/src/crew/guard.rs:96-97: refuses requests carrying another lifetime's id
- apps/desktop/src/shell/api.js:9: sends the instance with each request
- apps/desktop/src/shell/api.js:28: keeps the instance of the session
- apps/desktop/src/shell/session-drafts.js:41: stores the instance with each draft
- apps/desktop/src/shell/session-drafts.js:55: prunes drafts of another lifetime
- apps/desktop/src/shell/session-drafts.js:68: refuses to restore another lifetime's draft
- apps/desktop/src/shell/account-removal.js:18-21: checks the review against the instance
- apps/desktop/src/shell/local-session.js:12: tells other tabs which lifetime ended
- apps/desktop/src/shell/local-session.js:16-17: removes browser keys named by address
- apps/desktop/src/shell/local-session.js:25: tabs match sessions by instance
- crates/crew-core/src/account_removal.rs:88-108: moves owned rooms to another address
- crates/crew-core/src/account_removal.rs:175-208: rewrites every saved monthly org chart
- crates/crew-core/src/account_removal.rs:211-235: hand-kept list of JSON keys holding addresses
- crates/crew-core/src/account_removal.rs:237-294: substring search over entries and revisions for the address
- crates/crew-core/src/account_removal.rs:22: fake person "Deleted user"
- crates/crew-core/src/account_removal.rs:256: inserts the fake person as an account row
- crates/crew-core/src/account_removal.rs:286: makes the fake person the owner of retained work
- crates/crew-core/src/account_removal.rs:313-323: deletes invitations, submissions and private rows by address
- crates/crew-core/src/account_removal.rs:330: records the deletion under the fake person
- crates/crew-core/src/actions.rs:483-487: deletes the action record by address
- crates/crew-core/migrations/008_exports.sql:20: trigger deletes exports by address
- crates/local-brain-server/src/crew/hover.rs:124-126: names Hover's data folder by a hash of the address
- crates/local-brain-server/src/crew/computer.rs:36-47: folder and tool grants are looked up by address
- crates/local-brain-server/src/crew/computer.rs:155: folder and tool grants are saved by address
- crates/app-directory/src/connections.rs:72-73: app sign-ins are owned by the address
- crates/local-brain-server/src/crew/people.rs:101-103: disconnects apps by address after deletion
**Harm so far:**
- **bug, confirmed by reading:** folder and tool grants survive account deletion. crates/local-brain-server/src/crew/computer.rs:155 saves them in `connected.json` under the address; nothing in crates/local-brain-server/src/crew/people.rs:82-106 or crates/crew-core/src/account_removal.rs removes them; the desktop always uses the same address (crates/local-brain-server/src/crew/launch.rs:196), so after the next start the new account is created (crates/local-brain-server/src/crew/mod.rs:95) and crates/local-brain-server/src/crew/computer.rs:46-69 gives its agents the old read folders, save folders and tool addresses. crates/crew-core/src/account_removal.rs:20-21 says a new person with the same address gains no rights. docs/security.md:110-116 lists what deletion keeps and does not name these.
- **bug, confirmed by reading (needs more than one account, so the `crew` command):** `clean` (crates/crew-core/src/account_removal.rs:211-235) does not touch `proposal`, and a room change writes "Add person · address" and "Remove person · address" into it (crates/crew-core/src/room_changes.rs:199-201). Another person's run keeps the deleted address.
- **possible, needs a run:** app sign-ins are disconnected after the commit (crates/local-brain-server/src/crew/people.rs:101-103) and the start-up retry (crates/crew-core/src/backup.rs:583) does not cover them, so a quit in between would leave them for the next account at that address.
- The reuse problem itself is stated at crates/crew-core/migrations/011_account_instances.sql:1-2.
**Severity:** high (privacy).
**Direction of the fix:** key accounts, grants, Hover data and connections by a generated id and keep address and name on the account row. Large, and stored data must be migrated, including JSON payloads and the action record (the person is part of the row hash, crates/crew-core/src/actions.rs:67-83). Clearing `connected.json` on deletion is a small fix that need not wait. Room and group member lists still need cleaning under any model.
**Confidence:** confirmed by reading.
**Verdict: holds in part** because a generated id would remove most of the instance and redaction code and the inherited grants, but removing a departed person from rooms, groups and charts stays.

## P2. A vault has no stable identity
**Concept:** one vault has three identities: its path, a hash of its path, and the id in its manifest. The right model: a vault has one id, and the path is only where it is now, while trust given on this computer stays bound to the place the person approved.
**Evidence:** crates/workspace-core/src/state.rs:156-162 (state folder = hash of real path); crates/guard/src/secrets.rs:61-64 (Keychain account = another path hash, of the settled path); crates/crew-core/src/store.rs:65-68 (`vault_id` = state folder name); crates/workspace-core/src/vault.rs:375-379 (manifest id, "goes with the vault wherever it is"); crates/workspace-core/src/seed.rs:43 (the id is random and written into the vault).
**Workarounds:**
- crates/workspace-core/src/connectors.rs:347-351: path-keyed sync progress is also stamped with the manifest id
- crates/local-brain-server/src/lib.rs:251-252: settles the typed path so state and sign-ins go by one name
- crates/crew-core/src/store.rs:65-68: derives the run's vault mark from the path
**What hangs on the path:** connector list and sync progress (crates/workspace-core/src/connectors.rs:336,344), assistant tokens (crates/mcp-server/src/clients.rs:43-45), which notes were locked here (crates/workspace-core/src/lock/copies.rs:49-62), lock journal (crates/workspace-core/src/lock/journal.rs:126), tidy journal (crates/workspace-core/src/tidy.rs:150), approved server addresses (crates/guard/src/approved.rs:11-13), sign-ins (Keychain), run marks, the record pointer (cause 3).
**Harm so far:** **bug, confirmed by reading (fails closed):** after the folder is renamed or moved, `dir_for` names a new state folder, so the connector list, assistant tokens, approved addresses and the list of locked notes are not found, and a saved token is refused with "Sign in again" (crates/local-brain-server/src/enterprise.rs:200-203). Whether this is accepted behaviour is a product call. Effects on an interrupted lock are **possible, needs a run**.
**Severity:** medium.
**Direction of the fix:** do not key secrets, tokens or approvals by the manifest id alone: the manifest sits in a folder that may be synced or shared, and crates/guard/src/approved.rs:1-2 says such a file is not trusted by itself. Keep a machine-local record of id and approved path, offer to move the state when a known id appears at a new path, and move non-secret bookkeeping with it. Medium; state folders and Keychain items must be moved; a copied vault (same id twice) must be told apart.
**Confidence:** confirmed for the keying and for the loss on rename.
**Verdict: holds in part** because the three identities are real, but path binding of trust data is deliberate and most of the listed path code is platform or old-format handling that a better model keeps.

## P3. Nothing says which vault goes with which workspace database
**Concept:** the vault is one process-wide swappable handle, while agents, chats and runs live in database workspaces that have no relation to any vault. The right model: an installation (or each crew workspace) names its vault, and vault-derived records and settings belong to that pair.
**Evidence:** crates/crew-core/src/store.rs:49-53 (`vault` and `notebook` are process config); no migration has a column that names a vault; privacy lives in the vault (crates/workspace-core/src/privacy.rs:10) but governs the database's agents.
**Workarounds:**
- crates/crew-core/src/jobs.rs:353-356: stamps a run with the open vault
- crates/crew-core/src/model_run.rs:156-160: stamps again when the model is asked
- crates/crew-core/src/store.rs:72-74: falls back from the open vault to the one named at start
- crates/crew-core/src/store.rs:82-89: `vault_of` and `moved` compare the mark with the open vault
- crates/crew-core/src/jobs.rs:408: refuses a retry after a switch
- crates/crew-core/src/jobs.rs:619: refuses a side effect after a switch
- crates/crew-core/src/model_run.rs:40: the "notes folder was changed" refusal
- crates/crew-core/src/model_run.rs:158: refuses a model call after a switch
- crates/crew-core/src/history.rs:87: drops earlier turns from another vault
- crates/crew-core/src/agent_tools.rs:110: offers notes only under the matching vault
- crates/crew-core/src/agent_tools.rs:267-272: cannot judge locks of another vault's run
- crates/crew-core/src/agent_tools.rs:363: judges note access only under the matching vault
- crates/local-brain-server/src/crew/models.rs:57: picks providers by the run's vault mark
- crates/local-brain-server/src/crew/launch.rs:204-209: hooks lock changes of the vault to the database
- crates/local-brain-server/src/crew/launch.rs:212: tags providers with a vault id
- crates/local-brain-server/src/lib.rs:257-260: re-reads locks before leaving a vault
- crates/local-brain-server/src/lib.rs:261: carries the record pointer to the new vault
- crates/local-brain-server/src/lib.rs:265-268: re-reads locks after entering a vault
- crates/local-brain-server/src/crew/mod.rs:101-105: points the vault at this database
- crates/crew-core/src/actions.rs:29-30: `record-home.json` lets vault code find a database
- crates/crew-core/src/actions.rs:370-386: the pointer file and its writer
- crates/crew-core/src/actions.rs:389-399: `follow` and `carry` rewrite the pointer
- crates/crew-core/src/actions.rs:401-410: vault code looks the database up through the pointer
- crates/mcp-server/src/lib.rs:203: pointer user
- crates/local-brain-server/src/vault_routes.rs:222: pointer user
- crates/local-brain-server/src/vault_routes.rs:245: pointer user
- crates/local-brain-server/src/custom_mcp.rs:240: pointer user
- crates/local-brain-server/src/custom_mcp.rs:257: pointer user
- crates/local-brain-server/src/custom_mcp.rs:296: pointer user
- crates/local-brain-server/src/routes_gateway.rs:207: pointer user
- crates/local-brain-server/src/oauth.rs:990: pointer user
- crates/local-brain-server/src/oauth.rs:1227: pointer user
- crates/local-brain-server/src/enterprise.rs:234: pointer user
- crates/local-brain-server/src/enterprise.rs:350: pointer user
- crates/local-brain-server/src/enterprise.rs:447: pointer user
- crates/local-brain-server/src/enterprise.rs:450: pointer user
- crates/local-brain-server/src/enterprise.rs:603: pointer user
- crates/local-brain-server/src/enterprise.rs:644: pointer user
- crates/local-brain-server/src/cloud_sync.rs:101: pointer user
- crates/local-brain-server/src/crew/mod.rs:201-216: a closure re-reads the open vault for the privacy setting
- crates/local-brain-server/src/crew/hover.rs:85-86: Hover reads privacy from the open vault
- crates/local-brain-server/src/crew/launch.rs:267-274: `crew` without a vault invents a root from the database folder
**Harm so far:**
- **possible, needs a run:** the pointer holds one database and `follow` overwrites it (crates/crew-core/src/actions.rs:389-392), so `crew --vault` (database ~/.mercury-local/workspace.sqlite, crates/local-brain-server/src/crew/launch.rs:270) takes the app's vault over until the app follows it again; the app uses the state folder (crates/local-brain-server/src/crew/launch.rs:148-151).
- A missing pointer counts as success (crates/crew-core/src/actions.rs:405). The comment at crates/crew-core/src/actions.rs:401 says this is meant, so it is not a bug by itself.
- Tests exist for locks across vaults (crates/local-brain-server/src/crew/launch.rs:423-479).
**Severity:** medium. Runs are guarded by their mark; the comment at crates/crew-core/src/jobs.rs:353 shows that switching vaults, each with its own privacy setting, is intended.
**Direction of the fix:** store the vault id in one installation row in the database and have vault code receive that handle instead of reading a pointer file. Large; needs cause 2 first. The standalone `mcp` command (crates/local-brain-server/src/main.rs:111-114) knows only a vault and still needs a way to find the database. Run marks and refusals stay as long as switching vaults is a feature.
**Confidence:** confirmed by reading.
**Verdict: holds in part** because an owned relation would replace the pointer and its callers, but the run marks and switch refusals are the deliberate cost of letting one database serve several vaults.

## P4. "The person at this computer" is a fake address and a repeated comparison
**Concept:** the operator of this installation is not modelled; a made-up address stands in, and each feature compares strings to ask "is this the operator". The right model: an operator account flagged as such, and one capability check.
**Evidence:** crates/crew-core/src/workspaces.rs:20 (`local@example.invalid`); crates/crew-core/src/workspaces.rs:30 (name "You" by magic-value test); crates/crew-core/src/store.rs:47-48 (`Config.user`); crates/local-brain-server/src/crew/launch.rs:34,196.
**Workarounds:**
- crates/crew-core/src/agent_tools.rs:110: compares actor to `config.user` for note tools
- crates/crew-core/src/agent_tools.rs:362: same for note access of history
- crates/crew-core/src/apps.rs:630: same for app tools
- crates/crew-core/src/browsing.rs:28: same for browsing
- crates/crew-core/src/folder_io.rs:58: same for folders
- crates/crew-core/src/folder_sync.rs:35: takes `config.user` as the actor of the sync (not a comparison)
- crates/crew-core/src/folder_sync.rs:79: same
- crates/crew-core/src/local_tools.rs:26: same comparison for local services
- crates/crew-core/src/local_tools.rs:64: same
- crates/crew-core/src/computer/mod.rs:51: same for computer tools
- crates/crew-core/src/computer/mod.rs:168: same for file changes
- crates/crew-core/src/computer/mod.rs:287: same for commands
- crates/crew-core/src/computer/allow.rs:17: same for standing allowances
**Harm so far:** confirmed by reading, cosmetic: the placeholder is shown in the member list (apps/desktop/src/shell/people.js:10) and account deletion asks the person to type it (crates/crew-core/src/account_removal.rs:298, apps/desktop/src/shell/account-removal.js:32). Whether that is a bug is a product call.
**Roles and invitations:** crates/crew-core/src/workspaces.rs:91-235,384-399 and apps/desktop/src/shell/people.js:53-61 assume several identities. The desktop always uses the one fixed address, so an invitation made there can only be accepted through `crew --user` on the same database (docs/rebuild/PARITY.md:20 marks Join done). docs/security.md:9 asks for one person per Mac. That is a product decision, not dead code.
**Severity:** low to medium.
**Direction of the fix:** generated id plus an operator flag (fits cause 1), and show no address for it. Small to medium after cause 1.
**Confidence:** confirmed by reading.
**Verdict: holds in part** because the sentinel is a real stand-in, but the checks are real capability checks in a multi-account database and would become one helper rather than disappear.

## P5. "Note", "memory", "brain", "workspace" each name different things
**Concept:** there is no single model of what the person has asked Mercury to remember, and the same words cover separate stores.
**Evidence and translating code:**
- crates/local-brain-server/src/agent.rs:412-417: "Remember" in Ask drafts a vault note
- crates/local-brain-server/src/agent.rs:652-663: saves it and traces it as `save_memory_note`
- crates/crew-core/src/runner.rs:307-319: typed `/remember` proposes crew knowledge
- crates/crew-core/src/runner.rs:379-392: saves it as knowledge to review
- crates/crew-core/src/agent_tools.rs:95-107: the agent's "remember" tool
- crates/crew-core/src/agent_tools.rs:209-226: adds pending crew knowledge
- crates/orbs-runtime/src/lib.rs:420-423: an automation adds a line to `Orbs/<n>/Memory.md`
- crates/local-brain-server/src/crew/backups.rs:55: Hover keeps its own "Hover memory" database
- crates/workspace-core/src/vault.rs:28: `Memory/` is also a notes folder
- crates/crew-core/src/note_requests.rs:59: "personal note" means knowledge of source type Memory
- crates/crew-core/src/shared_brain.rs:55-65: presents those as invented `.md` paths
- crates/crew-core/src/agent_tools.rs:60,111: the "Brain" permission covers crew knowledge and vault notes
- crates/local-brain-server/src/lib.rs:207: "workspace" is the vault's manifest name
- crates/mcp-server/src/tools.rs:202: same
- crates/crew-core/src/workspaces.rs:80-89: "workspace" is also a database team
- crates/local-brain-server/src/enterprise.rs:34: "brain" is also a remote department brain
- crates/local-brain-server/src/main.rs:111-118: two MCP servers with two access models
**Harm so far:** none seen beyond the confusion itself.
**Severity:** low; little code would disappear without a product decision to merge stores.
**Direction of the fix:** pick one word per store (vault note, knowledge, automation log) and use "vault" wherever the folder is meant. Small for names; merging stores is large and moves data.
**Confidence:** confirmed for the stores; that they should be one is judgement.
**Verdict: holds in part** because the word clash is real, but the stores have different owners and review rules and may be meant to stay apart.

## Looked like one, is not
- `.restore`, `.restoring`, `.stop-runs` (crates/crew-core/src/backup.rs:399,474,516): restore overwrites the database, so this state must live outside it (crash safety).
- `.forgetting` (crates/crew-core/src/backup.rs:573): backups outlive the database; only its use of `instance` belongs to cause 1.
- Path comparing and re-spelling (crates/workspace-core/src/state.rs:71-78,113-153): macOS case, links and absent drives.
- Older and unmarked Keychain accounts (crates/guard/src/secrets.rs:66-89): reading and deleting an old format.
- "The vault is away" (crates/workspace-core/src/vault.rs:203-208, apps/desktop/src-tauri/src/startup.rs:141-142): an absent drive or cloud folder; no id can be read from it.
- Privacy is stored only in the vault and crew settings have none; the open question is cause 3.
- Memory in Hindsight: a graph derived from vault files, not a second memory.
- Model chosen in the vault, crew workspace, agent, thread and Hover: separate features or an override chain; not traced fully.
- `action_record_home.computer` (crates/crew-core/src/actions.rs:179-196): detects a database carried to another machine.
- Test-copy isolation by `MERCURY_STATE_DIR` (crates/workspace-core/src/state.rs:26-57): deliberate boundary.

## Not read
The Hover crate, app-directory beyond search hits, voice and most crew features (rooms, schedules, mail, workflows, exports, folders); the bodies of search, hindsight and lock; the React section; oauth.rs and cloud_sync.rs apart from hits; ACCEPTANCE.md, DESIGN.md and most of PARITY.md; tests except those cited. crates/agent-engine was searched only for these causes; its provider names are covered in 3-work.checked.md.
