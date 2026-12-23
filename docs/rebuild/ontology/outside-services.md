# Outside services and models

Detail pages of the [ontology audit](README.md). Read at commit `2690177`; paths and line numbers are from the root of the repository at that commit. "Bug, confirmed by reading" means the code was followed from both ends, not that it was run.

## S1. A model is a string, not a thing with a provider, a name and a place where it runs

**Concept.** The right model is a reference {provider id, model id} plus a catalogue row that says where it runs. `ModelInfo` has this, but the catalogue keeps only the label.

**Model fault.**
- `crates/agent-engine/src/types.rs:103-111`: `ModelInfo` has provider, model, on_device; line 104 says the label is what is stored.
- `crates/local-brain-server/src/crew/models.rs:31-32`: keeps only `.label`.
- `crates/crew-core/src/store.rs:39-40`: catalogue holds labels only.

**Workarounds.**
- `crates/agent-engine/src/ollama.rs:235`: builds the label.
- `crates/agent-engine/src/compat.rs:52`: builds the label.
- `crates/agent-engine/src/registry.rs:26`: the separator.
- `crates/agent-engine/src/registry.rs:556`: splits the label back.
- `crates/agent-engine/src/registry.rs:377-378`: bans the separator sign in provider names.
- `crates/crew-core/src/model_run.rs:155`: splits off the model.
- `crates/crew-core/src/model_run.rs:43-46`: guesses "Local model" from the word Ollama.
- `crates/local-brain-server/src/crew/hover/brain.rs:39`: splits again.
- `crates/local-brain-server/src/llm.rs:105`: formats the label.
- `crates/local-brain-server/src/llm.rs:110`: splits it.
- `crates/local-brain-server/src/llm.rs:54`: decides "on this computer" by kind, not address.
- `crates/crew-core/src/model_status.rs:11`: the "Ollama" prefix constant.
- `crates/crew-core/src/model_status.rs:17`: adds the prefix.
- `crates/crew-core/src/model_status.rs:50`: strips the prefix.
- `apps/desktop/src/shell/model-picker.js:7`: strips the prefix to reorder the name.
- `apps/desktop/src/shell/first-run.js:75`: regex on the name decides local or cloud.
- `apps/desktop/src/shell/first-run.js:79`: cuts the provider out of the label.
- `apps/desktop/src/shell/first-run.js:97-98`: chooses waiting cards from that regex.
- `apps/desktop/src/shell/model-picker.js:41`: heads all choices "On this computer".
- `apps/desktop/src/shell/model-picker.js:21`: hint says to choose a model on this computer.
- `apps/desktop/src/shell/rail.js:238`: every run that is not Local tools is "Your local model".
- `apps/desktop/src/shell/activity.js:54`: calls all counted runs local model runs.
- `crates/crew-core/src/page_chats.rs:202`: asks for a "connected local model", accepts any.

**Harm.** All need cloud models allowed (the strict setting filters the list, `crates/agent-engine/src/registry.rs:595-597`).
- `bug, confirmed by reading`: `apps/desktop/src/shell/model-picker.js:41` heads cloud models "On this computer" (also the hint at line 21).
- `bug, confirmed by reading`: `apps/desktop/src/shell/first-run.js:75-79` calls an Ollama cloud model (`crates/agent-engine/src/ollama.rs:238`), or an Ollama or LM Studio server at a remote address, "on this computer". Setup must be open after cloud was allowed.
- `bug, confirmed by reading`: `crates/crew-core/src/model_run.rs:45` records "Local model" for an Ollama cloud or remote model.
- `bug, confirmed by reading`: `apps/desktop/src/shell/rail.js:238` groups cloud runs under "Your local model".
- `bug, confirmed by reading`, low: `crates/local-brain-server/src/llm.rs:49-50` promises to ask only servers on this computer; line 54 also asks an Ollama or LM Studio provider at a remote address.
- Considered and dropped: "a renamed local server is described as cloud". No path in the app renames a provider (see cause 2).

**Fix.** Publish the `ModelInfo` rows and use `on_device` in the interface (small, no data move, fixes all the above except llm.rs). Storing {providerId, model} instead of labels is a separate, medium to large change.

Verdict: holds in part, because the wrong descriptions are real, but storing the label is a stated decision (types.rs:104) and most harm goes away just by publishing the row beside it.

## S2. A provider's identity is its editable name, and elsewhere its kind

**Concept.** A configured provider has a stable id (`crates/agent-engine/src/registry.rs:97-99`), but references use the name and the Ask form uses the kind.

**Model fault.**
- `crates/agent-engine/src/registry.rs:557`: looks a label up by name.
- `crates/local-brain-server/src/llm.rs:92`: "the provider of this kind" is the one edited.

**Workarounds.**
- `crates/agent-engine/src/registry.rs:429-435`: name uniqueness because the name is the key.
- `crates/local-brain-server/src/llm.rs:111`: finds the provider by name.
- `crates/crew-core/src/agents.rs:133-136`: lets an agent keep a model that no longer resolves.
- `apps/desktop/src/shell/model-picker.js:19`: tests whether the stored label still exists.
- `apps/desktop/src/shell/model-picker.js:24`: says the model is no longer set up.
- `crates/local-brain-server/src/llm.rs:36-42`: a four-name kind list for fifteen kinds.
- `crates/local-brain-server/src/llm.rs:112`: maps the found provider back to that list.

**Harm.** None reachable today.
- Considered and dropped: "renaming a provider breaks every choice". The only production caller of `Registry::save` is `crates/local-brain-server/src/llm.rs:94`, which passes `name: None` (line 102).
- Considered and dropped: "remove and add again sends agents to a new server". `Registry::remove` (`crates/agent-engine/src/registry.rs:474`) has no production caller.
- Considered and dropped: "two custom servers, the form edits the first". The app can only create one provider per kind.
- Considered and dropped: "Ask's model of another kind shows rust-local". Only `configure` writes that choice, and only for the four kinds.
- All four could follow from a hand-edited or synced `.rain/providers.json`, or from a future rename screen: `possible, needs a run`.

**Fix.** Reference providers by id before any rename or remove screen is added. Small, with cause 1.

Verdict: holds in part, because the name really is the key, but every listed harm needs an action the app does not offer.

## S3. There is no one "connection to an outside service"

**Concept.** One thing should own a link to an outside service: service, account, credential, scope, use and lifetime.

**Model fault.**
- `crates/app-directory/src/connections.rs:69-96`: directory, own server and program records.
- `crates/crew-core/src/apps.rs:40-55`: what was decided about each of those.
- `crates/local-brain-server/src/oauth.rs:289-309`: account sync records, per vault.
- `crates/local-brain-server/src/custom_mcp.rs:26-42`: React view's own MCP servers, per vault.
- `crates/crew-core/src/local_tools.rs:89-92`: shell's own MCP servers, per workspace.
- `crates/workspace-core/src/connectors.rs:153-167`: Mac connectors, per vault.
- `crates/local-brain-server/src/enterprise.rs:63-74`: company server, per vault.
- `crates/local-brain-server/src/crew/people.rs:376-381`: outside agents, per workspace.
- `crates/agent-engine/src/registry.rs:96-104`: model providers with keys.

**Workarounds and duplicates.**
- `crates/local-brain-server/src/oauth.rs:42-51`: seven services that the directory also has.
- `apps/desktop/src/shell/directory.js:80`: "add your own MCP server", first way.
- `apps/desktop/src/shell/local-tools.js:16-19`: second way, same page.
- `apps/desktop/src/shell/connections.js:26-31`: puts both on that page.
- `apps/desktop/src/mercury/views/ConnectionsView.tsx:291-299`: third way.
- `crates/app-directory/src/connections.rs:35-41`: status as an enum.
- `crates/local-brain-server/src/oauth.rs:293`: status as a boolean.
- `crates/local-brain-server/src/custom_mcp.rs:163`: status as an "error: ..." string.
- `crates/local-brain-server/src/custom_mcp.rs:216`: the same string form.
- `apps/desktop/src/mercury/views/ConnectionsView.tsx:782`: runs that string through `plain()` to show it.
- `crates/local-brain-server/src/background.rs:77-84`: scheduler loop for connectors.
- `crates/local-brain-server/src/background.rs:89-101`: second loop for accounts.
- `crates/workspace-core/src/connectors.rs:427`: copies of both counted by `source_app`.
- `crates/local-brain-server/src/cloud_sync.rs:120`: account copies written through the same path.

**Harm.**
- Not a bug: "account removal leaves sign-ins behind". `docs/security.md:113-116` says the notes folder's account sign-ins and Connections are not removed and must be disconnected first; the dialog (`apps/desktop/src/shell/account-removal.js:33`) says external accounts are unaffected. The comment at `crates/local-brain-server/src/crew/people.rs:100` is about the directory hub only.
- `possible, needs a run`, product question: OAuth syncs keep running for that folder after the account is deleted (`crates/local-brain-server/src/background.rs:89-101`). The document does not name the company server token or model keys, which also stay.
- `bug, confirmed by reading` (no document says it is meant): MCP servers added in the React view cannot be used by any agent. Their tools are reached only by the route `crates/local-brain-server/src/routes_gateway.rs:71`, and `apps/desktop/src/mercury/api/client.ts:768` has no caller.
- `possible`: `apps/desktop/src/shell/timeline.js:49` shows "Connect your calendar" always, also after connecting; it opens the directory app, not the account sync.
- Two separate Gmail (and so on) connections are confirmed by reading; that is the model fault itself, not an extra bug.

**Fix.** One registry with service id, owner scope and uses. Large. First decide whether React's custom MCP list should be removed (small).

Verdict: holds in part, because the duplicate records are real, but vault scope versus person scope is partly deliberate and documented, and the headline harm is not a bug.

## S4. "Leaving this computer" and the record of it are not one operation

**Concept.** Every send should pass one gate that checks permission and writes the record.

**Model fault.**
- `crates/guard/src/policy.rs:105-107`: "the one rule" covers addresses only.
- `crates/crew-core/src/actions.rs:33-49`: the record is a separate call with free strings.

**Workarounds (each path does its own check and row).**
- `crates/crew-core/src/apps.rs:289-320`: directory tool permission.
- `crates/crew-core/src/apps.rs:688-706`: directory tool row.
- `crates/local-brain-server/src/oauth.rs:625-639`: account permission checks.
- `crates/local-brain-server/src/oauth.rs:717-718`: sign-in check.
- `crates/local-brain-server/src/oauth.rs:989-990`: sign-in row.
- `crates/local-brain-server/src/cloud_sync.rs:82`: sync check.
- `crates/local-brain-server/src/cloud_sync.rs:100-101`: sync row.
- `crates/local-brain-server/src/custom_mcp.rs:172-177`: custom MCP check.
- `crates/local-brain-server/src/custom_mcp.rs:239-240`: sign-in row.
- `crates/local-brain-server/src/custom_mcp.rs:295-296`: send row.
- `crates/local-brain-server/src/enterprise.rs:154-157`: company server check.
- `crates/local-brain-server/src/enterprise.rs:254`: company server on-device check.
- `crates/local-brain-server/src/enterprise.rs:439-450`: push row.
- `crates/local-brain-server/src/enterprise.rs:602-603`: search row.
- `crates/local-brain-server/src/enterprise.rs:643-644`: skills row.
- `crates/crew-core/src/web.rs:113`: web read check.
- `crates/crew-core/src/site_reader.rs:45-46`: web read row.
- `crates/crew-core/src/browsing.rs:151-159`: second web read row.
- `crates/crew-core/src/outside.rs:48-49`: outside agent check, no row.
- `crates/agent-engine/src/registry.rs:189-206`: model call check, no row.
- `crates/agent-engine/src/registry.rs:244-255`: second model check, no row.
- `crates/local-brain-server/src/vault_routes.rs:101-105`: search model download, check, no row.
- `crates/crew-core/src/actions.rs:107-113`: guesses URL or name from "://".
- `crates/crew-core/src/actions.rs:370-417`: pointer file so vault-only code finds the database.
- `crates/local-brain-server/src/enterprise.rs:73`: a second "what was sent" list.
- `crates/local-brain-server/src/enterprise.rs:466-484`: fills that list.

**Harm.**
- `bug, confirmed by reading`: a message sent to an outside agent is in no record (`crates/local-brain-server/src/crew/people.rs:384-398`, `crates/crew-core/src/outside.rs:94-117`), though `crates/crew-core/src/actions.rs:1` says it records what was sent.
- Not shown to be a bug: cloud model prompts are not recorded. The list of kinds (`crates/crew-core/src/actions.rs:35-37`) has no model kind, so it looks intended; no document says so either way.
- Downloads send no user content, so their missing row is minor.

**Fix.** Add the outside-agent row (small). A typed outbound function is medium; no data moves.

Verdict: holds in part, because one real content send has no row, but the per-protocol checks, the vault pointer and the company receipts (shown to the person with proposal ids) would not all disappear.

## S5. Permission is not one computed answer

**Concept.** "May this be used now, and if not, why" computed once from the organisation's policy and the person's setting.

**Model fault.**
- `crates/guard/src/policy.rs:273-277`: `app()` matches free names.
- `crates/guard/src/policy.rs:100-103`: the merge covers only the on-device flag.

**Workarounds.**
- `crates/crew-core/src/apps.rs:289-320`: permitted, allowed_here, open_to.
- `crates/crew-core/src/apps.rs:253`: merges strict and no_programs.
- `crates/crew-core/src/apps.rs:391`: reads policy again for the overview.
- `crates/crew-core/src/apps.rs:416`: checks the app name at connect.
- `crates/crew-core/src/apps.rs:422`: checks own server at connect.
- `crates/crew-core/src/apps.rs:436`: checks programs at connect.
- `crates/crew-core/src/outside.rs:48`: its own policy check.
- `crates/local-brain-server/src/enterprise.rs:154-157`: its own.
- `crates/local-brain-server/src/crew/hover.rs:185-186`: its own.
- `crates/local-brain-server/src/oauth.rs:625-628`: passes two names, "in case".
- `crates/local-brain-server/src/oauth.rs:631-639`: re-words a refusal by reading policy again.
- `crates/agent-engine/src/registry.rs:195-205`: merges again.
- `crates/agent-engine/src/registry.rs:559-563`: merges a second time.
- `crates/local-brain-server/src/routes_gateway.rs:169-187`: merges for display and for saving.
- `crates/local-brain-server/src/llm.rs:46`: on-device closure.
- `crates/local-brain-server/src/custom_mcp.rs:176-177`: on-device closure.
- `crates/local-brain-server/src/crew/mod.rs:207-213`: on-device closure.
- `crates/local-brain-server/src/crew/hover.rs:85-86`: on-device closure.

**Harm.**
- Documented, low: one service has two policy names (`crates/app-directory/data/apps.json:62` "Outlook", `crates/local-brain-server/src/oauth.rs:109` "Microsoft 365"). `docs/admin.md:19` says to use the name shown in the directory or under accounts.
- `possible`: the Mac "Folders" connector never checks `allowedFolders` (`crates/workspace-core/src/connectors.rs:256`, `crates/local-brain-server/src/routes_gateway.rs:108-111`, `crates/local-brain-server/src/background.rs:81`). The absence is confirmed. `docs/admin.md:25` says "Agents run commands, change files and read connected folders only inside them"; the connector is the person's copy job, though agents then read the copies.
- Considered and dropped: "hover answers strict where on_device_only(None) answers open". The comment at `crates/local-brain-server/src/crew/hover.rs:84` makes this deliberate fail-closed.

**Fix.** A `permission(subject)` in `guard` keyed by service id. Medium; keep old names as aliases.

Verdict: holds in part, because the rule is repeated, but the closures are needed (each client must re-read live) and two of the three harms are documented or deliberate.

## S6. "The person approved this address" is not modelled

**Concept.** Consent has a question, a subject address and a lifetime.

**Model fault.**
- `crates/guard/src/policy.rs:51-54`: one `allowed` address per request.
- `crates/guard/src/policy.rs:87-96`: it answers any question about that address.

**Workarounds.**
- `crates/guard/src/approved.rs:28-59`: `approved_addresses.txt`, by origin.
- `crates/local-brain-server/src/oauth.rs:36-38`: a second file for the broker, by whole address.
- `crates/local-brain-server/src/oauth.rs:436-439`: reads it.
- `crates/local-brain-server/src/oauth.rs:531-537`: writes it.
- `crates/local-brain-server/src/custom_mcp.rs:147-157`: a sealed token or address counts as approval.
- `crates/agent-engine/src/registry.rs:402-420`: confirm field and from_file test (defence against a vault file, stays).
- `crates/agent-engine/src/registry.rs:635-640`: `trusted()`.
- `crates/local-brain-server/src/enterprise.rs:197-201`: its own `trusted`.
- `crates/local-brain-server/src/enterprise.rs:332-338`: its own question.

**Harm.**
- `bug, confirmed by reading`: with the person's On-device only on, the yes to "Send your token to X?" (`crates/local-brain-server/src/enterprise.rs:335-336`) also passes the on-device question (`crates/guard/src/policy.rs:122-126`, reached from `crates/local-brain-server/src/enterprise.rs:254`). The person is not told On-device only is being overridden. The organisation's setting still holds.

**Fix.** Key a consent by (question, address). Small to medium. Merging the text files is optional.

Verdict: holds in part, because the one-slot consent does cause the double use, but most listed code is defence against an edited vault and would stay.

## S7. "No model" is a fake model called "Local tools"

**Concept.** A run either uses a model or is a built-in command: an absent model, not a catalogue entry.

**Model fault.**
- `crates/crew-core/src/jobs.rs:19`: first definition.
- `crates/crew-core/src/model_status.rs:10`: second definition.

**Workarounds that would disappear.**
- `crates/crew-core/src/model_status.rs:15`: puts the fake entry in the list.
- `crates/local-brain-server/src/crew/models.rs:31`: puts it in the list.
- `crates/local-brain-server/src/crew/people.rs:118`: filters it out.
- `crates/local-brain-server/src/crew/hover.rs:321`: filters it out.
- `crates/local-brain-server/src/crew/hover.rs:582`: refuses it.
- `crates/agent-engine/src/registry.rs:380-382`: reserves the name against providers.
- `crates/crew-core/src/agents.rs:172`: repeats the string as default.
- `crates/crew-core/src/agents.rs:246`: repeats the string as default.
- `crates/crew-core/src/settings.rs:100`: repeats the string as default.
- `crates/crew-core/src/skills.rs:110`: compares the literal.
- `apps/desktop/src/shell/providers.js:18`: drops it by position.
- `apps/desktop/src/shell/page-chat.js:139`: compares the literal.
- `apps/desktop/src/shell/first-run.js:76`: repeats the string.
- `apps/desktop/src/shell/rail.js:238`: compares the literal.

**Branches that would stay, rewritten as "has no model".**
- `crates/crew-core/src/runner.rs:237`: skill needs a model.
- `crates/crew-core/src/runner.rs:251`: unseen content needs a model.
- `crates/crew-core/src/runner.rs:267`: chat with a model.
- `crates/crew-core/src/page_chats.rs:188`: chat with a model.
- `crates/crew-core/src/page_chats.rs:201`: rewrite needs a model.
- `crates/crew-core/src/plans.rs:66`: planning needs none.
- `crates/crew-core/src/statements.rs:43`: built-in command only.
- `crates/crew-core/src/revenue.rs:20`: built-in command only.
- `crates/crew-core/src/workflows.rs:396`: local workflow.
- `crates/crew-core/src/room_requests.rs:51`: eligibility.
- `crates/crew-core/src/local_tools.rs:226`: stamps the run as built-in.
- `crates/crew-core/src/mail.rs:103`: stamps the run as built-in.
- `crates/crew-core/src/statements.rs:318`: stamps the run.
- `crates/crew-core/src/invoices.rs:153`: stamps the run.
- `apps/desktop/src/shell/first-run.js:98`: excludes it from "your own key".
- `apps/desktop/src/shell/first-run.js:140`: built-in gets a slash command.
- `apps/desktop/src/shell/first-run.js:144`: built-in gets a note.

**Harm.**
- `bug, confirmed by reading`, cosmetic: `apps/desktop/src/shell/model-picker.js:41` counts it among "configured" models "On this computer".
- Considered and dropped: "`model_run.rs:45` treats it as Local model". That function names model steps, and a built-in run does not reach a model step.

**Fix.** `model: Option<ModelRef>`. Medium, only worth doing with cause 1.

Verdict: holds in part, because the sentinel is real, but more than half the listed lines are a real distinction that stays.

## Looked like one, is not
- Tokens keyed by address or by name: named by account and bound to an address (`crates/guard/src/secrets.rs:304-357`).
- Kind standing for where data goes: the registry uses address and program flag (`crates/agent-engine/src/registry.rs:344`).
- Three loopback tests (`crates/agent-engine/src/http.rs:53`, `crates/app-directory/src/http.rs:222`, `crates/guard/src/approved.rs:43`): duplicated helpers.
- Older Keychain names (`crates/guard/src/secrets.rs:61-95`): reading old formats.
- `hide_queries` (`crates/local-brain-server/src/custom_mcp.rs:126-145`): migration.
- Assistant clients (`crates/mcp-server/src/connect.rs:262-295`): boundary with another app's file.
- `titled()` (`crates/crew-core/src/apps.rs:128-140`): display only.

## Not read, or only partly
- As in the original: `crates/crew-core/src/{updates,catalog,brain_mcp}.rs`, `crates/app-directory/src/{oauth,request}.rs` and `mcp/`, `crates/guard/src/net.rs`, `voice_routes.rs` in full.
- This check did not run anything, and did not check whether voice model downloads are recorded beyond seeing no `actions` call in `crates/voice`.
