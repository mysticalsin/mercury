# Mercury 10,000x Master Plan: Pure-Rust Hindsight Engine, Instant-Feel Core, Software Pipeline & Orca/T3 Parallel Coding Workspace

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver all 6 generational upgrades into Mercury in pure Rust + lean shell JS: (1) Pure-Rust Hindsight Recall + Reflect engine with Codebase Symbol-Graph memory, temporal windows, supersession/contradiction detection, MMR diversity reranking & quantitative eval suite; (2) Closed-loop auto-distillation into human review; (3) Universal MCP tools, dynamic `mercury://context/*` resources, CLI `recall`/`reflect` & opt-in context hook installer; (4) Incremental workspace Delta Sync (`GET /api/w/{wid}/delta?since=rev`), vault caching, batched folder rename, DOM morphing, `O(1)` `s.byKind`, `lazyOn`, `React.lazy`, & list windowing; (5) 10x Software Factory 5-Stage Delivery Pipeline + Knowledge-Impact & Recall Inspector cockpit; and (6) Orca/T3 Parallel Git Worktrees, Live Unified/Side-by-Side Diff Viewer, Chat ↔ Live Terminal toggle, `local-brain worktree` CLI, and mobile approval/diff polish.

**Architecture:** Build bottom-up along Mercury’s strict crate DAG (`workspace-core` → `crew-core` → `mcp-server` → `local-brain-server` → `apps/desktop`), maintaining `#![forbid(unsafe_code)]`, zero Python/Node sidecars, all 12 security invariants, and zero regressions across existing Rust and desktop test suites.

**Tech Stack:** Rust (`#![forbid(unsafe_code)]`, SQLite FTS5 + in-memory BM25 postings, Model2Vec `int8` vectors, Axum, Clap, `git --no-optional-locks`), Vanilla ES Modules + CSS (`apps/desktop/src/shell/`), React 19 + Vite 6 + Vitest (`apps/desktop/src/mercury/`, `src/test/`).

**Spec:** `docs/superpowers/specs/2026-12-29-phase1-hindsight-context-engine-and-instant-core-design.md`

## Global Constraints

- `#![forbid(unsafe_code)]` in all core crates (`workspace-core`, `crew-core`, `mcp-server`, `local-brain-server`); zero Python/Node sidecars.
- Crate DAG (`architecture_boundaries.rs`): `workspace-core` must never depend on `crew-core`, `mcp-server`, or `local-brain-server`.
- Security Invariant #5: Locked AES-256-GCM notes and agent-closed (`Closed`) notes must never enter `RetrievalGraph`, `ContextPack`, `ReflectBrief`, MCP tools/resources, CLI output, HTTP responses, or `#factory` `contextEngine`; `ContextPack` and `contextEngine` must omit locked-note counts entirely.
- Security Invariants #8 & #10: `client.only` MCP keys remain restricted to `CHOSEN = ["search_notes", "ask_mind", "read_note"]` and cannot read `mercury://context/*`; `prompts/list` remains `-32601`; every packed excerpt runs through `defense::scan_prompt_threats` + `scrub_secrets`.
- Read-only git inspection runs strictly with `git --no-optional-locks` inside approved local folders, rejects symlinks escaping the root, and never runs on pooled SaaS tenants.
- Worktree mutations (create/remove worktree, hunk revert, commit, PR creation) require explicit user action / approval gates, enforce canonical repo-root boundary checks, sanitize branch/ref names against option injection (`--` separators, disallow leading `-`), and never execute destructive operations without confirmation.
- Fail-closed server door: every new HTTP route must be explicitly registered in `crates/local-brain-server/src/door/rules.rs` (`rules::every_route_of_the_server_has_a_rule`).
- New Rust integration test files in `workspace-core`, `crew-core`, or `local-brain-server` must be listed in that crate’s `tests/all.rs` (or `tests/crew/main.rs`).
- Verification before commit: `python3 scripts/outbound.py`, `cargo clippy --offline --workspace --all-targets -- -D warnings`, `cargo build -p local-brain-server --bin local-brain`, `cargo check -p local-brain-server --no-default-features --bin local-brain`, `pnpm --dir apps/desktop typecheck && test && build`; agents never merge `main` (`AGENTS.md` Rule 1).

## Review Focus

1. **Externally locked or deleted note within the 2-second `STALE` cache window:** Warm `context_pack()` and `reflect_context()` must validate every selected file-backed hit via `Stamp::at` and immediately drop deleted or newly locked notes (pinned in Task 2).
2. **Ultra-common hub entity (> 25% of vault), MMR near-duplicate flooding, & 1,000+ note scale:** `RetrievalGraph` must skip hub entities for co-occurrence edges, MMR must prevent near-duplicate passages from crowding out distinct sources, and warm recall must stay fast at 1,000+ notes (pinned in Task 2).
3. **Symlink escape, binary files, or git argument injection in `repo_context.rs` & `worktrees.rs`:** Symlinks pointing outside approved roots must be rejected, git branch/path arguments must forbid leading `-` and use `--` separators, and non-git directories must degrade cleanly without panicking (pinned in Task 2 & Task 6).
4. **Empty/punctuation queries, extreme budgets (`0` / `999_999`), & non-year numbers (`ADR-042`):** Must clamp `token_budget` (`256..=16_000`) and `max_items` (`1..=40`), return valid empty packs without panics, and never misparse `ADR-042` as a year (pinned in Task 2 & Task 5).
5. **Focused `<input>` / `<textarea>` typing, `[data-live]` React Mind root, Delta Sync out-of-order revisions, & `lazyOn` async commands:** `morph.js` must preserve live node identity, focused values/selections, and scroll positions; stale delta responses must fall back safely to full reload; `lazyOn` must never throw duplicate command errors (pinned in Task 5 & Task 7).

---

### Task 1: Vault `cache_epoch` Caching, Background Pre-Warm & Batched Folder Rename (`crates/workspace-core`)

**Files:**
- Modify: `crates/workspace-core/src/vault.rs`
- Modify: `crates/workspace-core/src/closed.rs`
- Modify: `crates/workspace-core/src/vault/notes.rs`
- Modify: `crates/workspace-core/src/vault/folders.rs`
- Create: `crates/workspace-core/tests/context_pack.rs`
- Modify: `crates/workspace-core/tests/all.rs`

**Interfaces:**
- Consumes: existing `WorkspaceVault`, `Shared`, `Files`, `Index::sync`, `Closed`.
- Produces:
  - `WorkspaceVault::overview_arc(&self, connected: bool) -> Arc<crate::VaultOverview>`
  - `WorkspaceVault::hindsight_graph_arc(&self) -> Arc<crate::HindsightGraphPayload>`
  - `WorkspaceVault::warm_background(&self)`
  - `pub(crate) fn bump_cache_epoch(&self)` and `pub(crate) fn cache_key(&self) -> CacheKey`
  - Batched `WorkspaceVault::rename_folder(&self, from: &str, to: &str) -> Result<Vec<String>>` (single vault refresh + single `sync_index()`).

- [ ] **Step 1: Write failing tests in `crates/workspace-core/tests/context_pack.rs` (registered in `crates/workspace-core/tests/all.rs`)**
  - `overview_and_hindsight_arc_caches_reuse_pointer_and_invalidate_on_mutations`: asserts `Arc::ptr_eq` on warm `overview_arc(false)` and `hindsight_graph_arc()`, immediate pointer change on `save_note`, and immediate assistant cache invalidation on `vault.set_note_closed(&note.id, true)`.
  - `batched_rename_folder_moves_fifty_notes_preserving_links_closed_and_locked_state`: creates 50 linked notes in `"Eng"`, closes note 0 (`set_note_closed(&ids[0].id, true)`), locks note 1, calls `rename_folder("Eng", "Platform")`, verifies all 50 moved, closed note stays hidden from `for_assistants()`, locked stays locked, and `vault.search("Spec 49", 5)` finds note 49.
- [ ] **Step 2: Run test to verify RED**
  - Run: `cargo test --offline -j 4 -p workspace-core --test all -- context_pack::`
- [ ] **Step 3: Implement `cache_epoch`, `SidecarFingerprint`, `overview_arc`, `hindsight_graph_arc`, `warm_background`, and batched `move_folder`**
  - Keep `Files::revision` semantics untouched; add `cache_epoch: AtomicU64`, `overview_cache`, `hindsight_cache` to `Shared` in `vault.rs`.
  - Bump `cache_epoch` in `reload()`, `forget()`, `put_through()`, `reflect_hindsight()`, `set_note_closed()`, `set_folder_closed()`, and external `self.files()` diffs.
  - Hash `(mtime_nanos, len)` for `.noura/workspace.yaml`, `.rain/{folders,smart_folders,closed,ontology_labels}.json`, `state_dir()/{reflected.txt,locked.json}` into `SidecarFingerprint`.
  - Extract lock-held `set_folder_batched` in `vault/notes.rs` so `move_folder` in `vault/folders.rs` runs 1 vault refresh + 1 `sync_index()`.
- [ ] **Step 4: Run tests to verify GREEN**
  - Run: `cargo test --offline -j 4 -p workspace-core --test all -- context_pack:: programs:: && cargo test --offline -j 4 -p workspace-core --lib`
- [ ] **Step 5: Commit**
  - `git commit -m "perf(workspace-core): add cache_epoch Arc vault caches, pre-warm, and batched folder rename"`

---

### Task 2: Codebase Symbol-Graph + Read-Only Repo Context, Hindsight 4-Way Recall + MMR Rerank + Reflect, & Quantitative Eval Suite (`crates/workspace-core`)

**Files:**
- Modify: `crates/workspace-core/src/search.rs`
- Create: `crates/workspace-core/src/repo_context.rs`
- Create: `crates/workspace-core/src/context_pack.rs`
- Modify: `crates/workspace-core/src/vault.rs`
- Modify: `crates/workspace-core/src/lib.rs`
- Modify: `crates/workspace-core/tests/context_pack.rs`
- Create: `crates/workspace-core/tests/recall_eval.rs`
- Modify: `crates/workspace-core/tests/all.rs`

**Interfaces:**
- Consumes: Task 1's `bump_cache_epoch()`, `cache_key()`, `Shared`, plus `search.rs`, `embed.rs`, `defense::scan_prompt_threats`, `scrub_secrets`, `Stamp`.
- Produces:
  - `Index::search_channels(&self, query: &str, limit: usize) -> ChannelResults`
  - `repo_context::{RepoSnapshot, RepoCommit, RepoDoc, CodeSymbol, inspect_repo(root: &Path) -> Option<RepoSnapshot>}` (extracts git branch, recent 25 commits via `git --no-optional-locks`, dirty files, architecture docs, AND lightweight pure-Rust source code symbols — structs, functions, traits, routes, exports with `file:line` across `.rs`/`.ts`/`.tsx`/`.js`/`.py`/`.go`, rejecting escaping symlinks & skipping `target/`/`node_modules/`/`.git/`).
  - `context_pack::{ContextPackRequest, ContextPack, ContradictionNote, PackedEntity, PackedModel, PackedEvidence, TemporalWindow, ReflectRequest, ReflectBrief, RecallMetricsSnapshot}`
  - `WorkspaceVault::context_pack(&self, req: ContextPackRequest) -> ContextPack`
  - `WorkspaceVault::context_pack_with_repos(&self, req: ContextPackRequest, repos: &[RepoSnapshot]) -> ContextPack`
  - `WorkspaceVault::reflect_context(&self, req: ReflectRequest, repos: &[RepoSnapshot]) -> ReflectBrief`
  - `WorkspaceVault::recall_metrics(&self) -> RecallMetricsSnapshot` (with `p50_recall_ms`, `p95_recall_ms`, `last_recall_ms`, `recent_ms`, `cache_hits`, `cache_misses`, `entity_count`, `observation_count`, `mental_model_count`, `edge_count`, `indexed_docs`, `engine`).

- [ ] **Step 1: Write failing tests in `crates/workspace-core/tests/context_pack.rs` and `crates/workspace-core/tests/recall_eval.rs` (registered in `tests/all.rs`)**
  - `context_pack.rs`: 1-hop wikilink ADR lift with zero shared keywords; bi-temporal supersession (`ADR-042 supersedes ADR-019`) + `contradictions`; epistemic `confidence` + `missing_entities`; `TemporalWindow` (`"last week"` without misparsing `ADR-042`); MMR diversity preventing 3 near-duplicate chunks from crowding out distinct sources; `reflect_context` grounded synthesis; `repo_context::inspect_repo` capturing commits + `AGENTS.md` + Rust/TS `CodeSymbol` (`file:line`) while rejecting escaping symlinks; `Stamp::at` immediate drop of externally deleted file within 2s `STALE`; 1,000-note hub-tag warm recall latency test (`elapsed_ms < 80.0` debug).
  - `recall_eval.rs`: Deterministic 12-case Hindsight accuracy & security evaluation benchmark (multi-hop engineering decisions, symbol-to-ADR linking, temporal filtering, contradiction ordering, unknown-entity abstention, locked-note & closed-note adversarial probes, prompt-injection quarantine, secret scrubbing) asserting `Recall@5 >= 0.90`, `ContradictionPrecision == 1.0`, and `ZeroLeakage == true`.
- [ ] **Step 2: Run tests to verify RED**
  - Run: `cargo test --offline -j 4 -p workspace-core --test all -- context_pack:: recall_eval::`
- [ ] **Step 3: Implement `search_channels`, `repo_context.rs`, `context_pack.rs` (with MMR diversity & exact phrase/field boost), and `vault.rs` integration**
  - `repo_context.rs`: `inspect_repo` with `git --no-optional-locks`, symlink-containment checks, bounded doc & symbol scanner (`.rs`/`.ts`/`.tsx`/`.js`/`.py`/`.go`, skipping `node_modules`/`target`/`dist`/`.git`, capped at 250 source files / 64 KB each for sub-50ms cold scan + mtime cache).
  - `context_pack.rs`: uncapped `O(N)` `RetrievalGraph` linking notes/meetings/tasks/skills/orbs + `RepoSnapshot` docs/commits/symbols; 4-way RRF + exact phrase boost + 2nd-stage MMR diversity reranker (`lambda = 0.72`) + `TemporalWindow` parser + bi-temporal supersession/contradictions + `Stamp::at` freshness + `defense::scan_prompt_threats` + `scrub_secrets` + greedy token-budget packer (`markdown`/`xml`) + `ReflectBrief` + `RecallMetrics`.
  - Update `vault.rs::warm_background()` to also warm `for_assistants().retrieval_graph_arc()`.
- [ ] **Step 4: Run tests to verify GREEN**
  - Run: `cargo test --offline -j 4 -p workspace-core --test all -- context_pack:: recall_eval:: programs:: && cargo test --offline -j 4 -p workspace-core --lib`
- [ ] **Step 5: Commit**
  - `git commit -m "feat(workspace-core): add Hindsight Recall+Reflect, symbol-graph repo memory, MMR rerank, and eval suite"`

---

### Task 3: Internal Agent `recall_context` / `reflect_context` Tools & Closed-Loop Auto-Distillation (`crates/crew-core`)

**Files:**
- Create: `crates/crew-core/src/distill.rs`
- Modify: `crates/crew-core/src/lib.rs`
- Modify: `crates/crew-core/src/module.rs`
- Modify: `crates/crew-core/src/retrieval.rs`
- Modify: `crates/crew-core/src/agent_tools.rs`
- Modify: `crates/crew-core/src/runner.rs`
- Create: `crates/crew-core/tests/recall_context.rs`
- Modify: `crates/crew-core/tests/all.rs`

**Interfaces:**
- Consumes: Task 2 (`context_pack_with_repos`, `reflect_context`, `RepoSnapshot`), existing `brain`, `readers`, `jobs`.
- Produces:
  - `crew_core::retrieval::pack_context(ctx: &Ctx, agent_id: &str, room_id: Option<&str>, vault: Option<&WorkspaceVault>, repos: &[RepoSnapshot], req: ContextPackRequest) -> Result<Value>`
  - `crew_core::retrieval::reflect_context(ctx: &Ctx, agent_id: &str, room_id: Option<&str>, vault: Option<&WorkspaceVault>, repos: &[RepoSnapshot], req: ReflectRequest) -> Result<Value>`
  - `crew_core::distill::distill_run(ctx: &Ctx, job_id: &str) -> Result<Value>` and action `brain.distill` (extracts structured candidate facts, decisions, and bug-prevention rules from completed/failed runs into Brain with `state: "review"` and `inferred: true` — NEVER auto-approving without human review, deduplicating by source job ID so retries never duplicate review cards!).
  - Pull-based read-only agent tools `recall_context` and `reflect_context` in `agent_tools.rs` + Hindsight entity/model enrichment in `search_brain` / `/search`.

- [ ] **Step 1: Write failing tests in `crates/crew-core/tests/recall_context.rs` (registered in `crates/crew-core/tests/all.rs`)**
  - `pack_and_reflect_merge_authorized_brain_and_vault_with_strict_agent_isolation`
  - `agent_recall_and_reflect_tools_are_read_only_pull_only_and_record_provenance`
  - `distill_run_creates_idempotent_review_candidates_and_never_auto_approves`: distills a completed engineering run containing `"Decision: use WAL mode"` and `"Lesson: never call sync_index inside loop"`; asserts candidates land in Brain with `state == "review"` & `inferred == true` (not `"approved"`), and calling `brain.distill` a second time on the same job returns existing IDs without duplicates.
- [ ] **Step 2: Run tests to verify RED**
  - Run: `cargo test --offline -j 4 -p crew-core --test all -- recall_context::`
- [ ] **Step 3: Implement `distill.rs`, `retrieval::pack_context` / `reflect_context`, and agent tools**
  - Implement `distill.rs` (`Module` registering `Action { name: "brain.distill", ... }`) extracting structured `Decision`, `Rule`/`Lesson`, and `Risk` items deterministically from completed/failed jobs into `state: "review"` (idempotent per `job.id`, scoped to `job.scope` / `job.room` / `job.agent`).
  - Implement `retrieval::pack_context` & `reflect_context` and pull-based `recall_context` / `reflect_context` tools in `agent_tools.rs` (recording `readers::seen_items` + `note_read`, enriching `search_brain` & `/search` cleanly).
- [ ] **Step 4: Run tests to verify GREEN**
  - Run: `cargo test --offline -j 4 -p crew-core --test all -- recall_context:: meeting_brief:: runs:: && cargo test --offline -j 4 -p workspace-core --test all -- programs::`
- [ ] **Step 5: Commit**
  - `git commit -m "feat(crew-core): add Hindsight agent recall/reflect tools and idempotent brain.distill review loop"`

---

### Task 4: External MCP `recall_context` / `reflect_context`, Dynamic `mercury://context/*` Resources, & Opt-In Auto-Context Hook Generator (`crates/mcp-server`)

**Files:**
- Modify: `crates/mcp-server/src/tools.rs`
- Modify: `crates/mcp-server/src/lib.rs`
- Modify: `crates/mcp-server/src/connect.rs`
- Modify: `crates/mcp-server/src/tests.rs`

**Interfaces:**
- Consumes: Task 2 (`context_pack`, `reflect_context`), `Company::known`.
- Produces:
  - Read-only MCP tools `recall_context` and `reflect_context` (NOT in `CHOSEN`).
  - Dynamic `resources/read` URIs: `mercury://context/active`, `mercury://context/engineering`, `mercury://context/decisions` (denied for `client.only` keys; omitted from `resources/list`).
  - `mcp_server::connect::context_hook_snippet(client: &str, binary_path: &str, vault_path: &str) -> Result<Value, String>` returning a safe, opt-in read-only hook config snippet (`claude-code`, `codex`, `cursor`, `windsurf`) that invokes `local-brain recall` — never auto-installing hooks without explicit user flag/confirmation.

- [ ] **Step 1: Write failing tests in `crates/mcp-server/src/tests.rs`**
  - `recall_and_reflect_mcp_tools_return_cited_packs_without_locked_disclosure`
  - `dynamic_context_resources_read_cleanly_and_block_chosen_only_keys`
  - `context_hook_snippet_generates_readonly_hook_configs_for_supported_clients`
- [ ] **Step 2: Run tests to verify RED**
  - Run: `cargo test --offline -j 4 -p mcp-server -- recall_and_reflect dynamic_context context_hook`
- [ ] **Step 3: Implement MCP tools, dynamic `resources/read` URIs, and `context_hook_snippet`**
  - Keep `prompts/list` returning `-32601` and `CHOSEN` unchanged.
- [ ] **Step 4: Run full `mcp-server` suite**
  - Run: `cargo test --offline -j 4 -p mcp-server`
- [ ] **Step 5: Commit**
  - `git commit -m "feat(mcp-server): add recall_context/reflect_context tools, mercury://context resources, and hook snippets"`

---

### Task 5: Incremental Workspace Delta Sync, HTTP Context Endpoints, CLI `recall`/`reflect`/`connect --hook-snippet`, Pre-Warm & Factory Telemetry (`crates/local-brain-server`)

**Files:**
- Create: `crates/local-brain-server/src/crew/context.rs`
- Modify: `crates/local-brain-server/src/crew/mod.rs`
- Modify: `crates/local-brain-server/src/crew/people.rs` (or `workspaces.rs` — add `GET /api/w/{wid}/delta?since=<rev>`)
- Modify: `crates/local-brain-server/src/crew/factory.rs`
- Modify: `crates/local-brain-server/src/routes_gateway.rs`
- Modify: `crates/local-brain-server/src/door/rules.rs`
- Modify: `crates/local-brain-server/src/main.rs`
- Modify: `crates/local-brain-server/tests/crew/factory.rs`

**Interfaces:**
- Consumes: Task 2 (`context_pack_with_repos`, `reflect_context`, `inspect_repo`, `recall_metrics`, `warm_background`), Task 3 (`retrieval::pack_context`, `retrieval::reflect_context`), Task 4 (`connect::context_hook_snippet`).
- Produces:
  - `GET /api/w/{wid}/delta?since=<rev>` (`shown("/api/w/{wid}/delta")` in `door/rules.rs`): returns `{ full: false, revision, userRevision, upserted: Entry[], ids: String[], inbox, notch }` when `since > 0 && since <= revision` (or `{ full: true, workspace }` if `since == 0` or `since > revision` or workspace metadata changed), strictly filtering entries to what the authenticated actor is authorized to view!
  - `POST /api/context/pack` & `POST /api/context/reflect` on `AppState` (`done(...)` in `door/rules.rs`)
  - `POST /api/w/{wid}/context/pack` & `POST /api/w/{wid}/context/reflect` on `CrewState` (`shown(...)` in `door/rules.rs`)
  - CLI `local-brain recall` (`--budget`, `--domain`, `--format markdown|xml|json`, `--repo`, `--out`, `--no-graph`, `--db`, `--workspace`), `local-brain reflect` (`--budget`, `--domain`, `--repo`, `--json`, `--db`, `--workspace`), and `--hook-snippet` option on `local-brain connect`.
  - Startup `vault.warm_background()` in `serve` / `crew`.
  - Enriched `GET /api/w/{wid}/factory`: `pipeline` (`stages` with `conversionPct`, `medianCycleMins`, `activeSlots`, `maxSlots`, `bottleneckStage`), `contextEngine` (`p50RecallMs`, `p95RecallMs`, `recentMs`, zero locked-note count), `knowledgeImpact` (`mostCited`, `reviewQueueCount`, `staleCount`), and `repos` (read-only approved git folder summaries).

- [ ] **Step 1: Write failing integration tests in `crates/local-brain-server/tests/crew/factory.rs`**
  - `workspace_delta_endpoint_returns_only_changed_authorized_entries_and_blocks_outsiders`
  - `context_pack_and_reflect_endpoints_enforce_auth_isolation_and_clamping`
  - `factory_returns_5_stage_pipeline_knowledge_impact_repos_and_context_engine`
  - `cli_recall_and_reflect_output_formats_and_write_out_file`
- [ ] **Step 2: Run tests to verify RED**
  - Run: `cargo test --offline -j 4 -p local-brain-server --test crew -- factory::`
- [ ] **Step 3: Implement Delta Sync, HTTP context routes, `door/rules.rs`, CLI subcommands, pre-warm, and `factory.rs` telemetry**
  - Ensure `GET /api/w/{wid}/delta` returns ONLY entries authorized for `actor` in `tid` (`tenant_pool.store_for_tenant(&tid)`), matching `GET /api/w/{wid}` visibility 1-to-1 (`upserted` = entries with `updated >= since` or version changed, plus `ids` of all visible entries so removals are detected accurately in O(N) without leaking hidden IDs!).
- [ ] **Step 4: Build binary and verify server + rules + security + isolation suites**
  - Run: `cargo build --offline -j 4 -p local-brain-server --bin local-brain && cargo check --offline -j 4 -p local-brain-server --no-default-features --bin local-brain && cargo test --offline -j 4 -p local-brain-server --test crew -- factory:: && cargo test --offline -j 4 -p local-brain-server --test all -- rules:: && cargo test --offline -j 4 -p local-brain-server --test security_pentest --test saas_live_isolation --test architecture_boundaries`
- [ ] **Step 5: Commit**
  - `git commit -m "feat(local-brain-server): add delta sync, Hindsight recall/reflect HTTP & CLI, pre-warm, and Factory telemetry"`

---

### Task 6: Pure-Rust Parallel Git Worktrees, Diff Engine, Streaming Terminal Output & `local-brain worktree` CLI (`crates/crew-core` + `crates/local-brain-server`)

**Files:**
- Create: `crates/crew-core/src/worktrees.rs`
- Modify: `crates/crew-core/src/lib.rs`
- Create: `crates/local-brain-server/src/crew/worktrees.rs`
- Modify: `crates/local-brain-server/src/crew/mod.rs`
- Modify: `crates/local-brain-server/src/door/rules.rs`
- Modify: `crates/local-brain-server/src/main.rs`
- Create: `crates/crew-core/tests/worktrees.rs`
- Modify: `crates/crew-core/tests/all.rs`
- Modify: `crates/local-brain-server/tests/crew/factory.rs`

**Interfaces:**
- Consumes: Task 2 (`context_pack_with_repos`, `inspect_repo`), `agent-engine` CLI discovery (`cli::Program`), `actions` audit ledger.
- Produces:
  - `crates/crew-core/src/worktrees.rs` (`#![forbid(unsafe_code)]`):
    - Strict branch/path validation (`validate_branch_name`, canonical containment inside repo + `.mercury-worktrees/<slug>`, forbidding leading `-`, `..`, shell metacharacters, symlink escapes).
    - `create_worktree(repo_root, branch, base_ref, context_prompt) -> Result<WorktreeInfo>` (creates isolated `git worktree add -b <branch> <path> <base>` and writes optional read-only `.mercury-context.md` ignored via `.git/info/exclude` so the repo stays clean!).
    - `list_worktrees(repo_root) -> Result<Vec<WorktreeInfo>>`
    - `diff_worktree(worktree_path) -> Result<WorktreeDiff>` (parses `git --no-optional-locks diff` + untracked file previews into structured `DiffFile { path, status, additions, deletions, hunks: Vec<DiffHunk { header, oldStart, newStart, lines }> }` for both unified and side-by-side rendering!).
    - `revert_file(worktree_path, rel_path)` (canonical containment check + `git checkout -- <rel_path>` or remove untracked file)
    - `commit_worktree(worktree_path, message, files)` (explicit user-triggered commit with `--` path separator, returning commit SHA)
    - `remove_worktree(repo_root, worktree_path, force)` (strictly constrained to paths inside `<repo_root>/.mercury-worktrees/`!)
    - `run_worktree_command(worktree_path, program, args, env_allowlist)` (runs allowlisted read-only/dev command or installed BYOS CLI `claude`/`codex`/`gemini`/`opencode` in that isolated worktree with timeout, streaming stdout/stderr lines captured into a durable terminal log ring buffer, with cancellation support!).
  - HTTP API (`crates/local-brain-server/src/crew/worktrees.rs`, registered in `door/rules.rs` as local-desk/member-scoped routes):
    - `GET /api/w/{wid}/worktrees` (list repos + active worktrees + available BYOS CLIs)
    - `POST /api/w/{wid}/worktrees` (create isolated worktree on an approved repo, optionally pre-injected with Hindsight Context Pack!)
    - `GET /api/w/{wid}/worktrees/{id}/diff` (structured hunks + unified/side-by-side lines + stats)
    - `GET /api/w/{wid}/worktrees/{id}/terminal` (recent stdout/stderr streaming log + running status)
    - `POST /api/w/{wid}/worktrees/{id}/run` (run an explicit command or installed BYOS coding CLI prompt inside the worktree — requires explicit user trigger; records audit receipt!)
    - `POST /api/w/{wid}/worktrees/{id}/stop` (cancel active worktree process cleanly)
    - `POST /api/w/{wid}/worktrees/{id}/revert` (revert a single file in the worktree)
    - `POST /api/w/{wid}/worktrees/{id}/commit` (stage + commit reviewed changes in the worktree; records audit receipt!)
    - `DELETE /api/w/{wid}/worktrees/{id}` (cleanly remove worktree)
  - CLI `local-brain worktree <list|create|diff|remove> --repo <PATH> ...` (Orca-style agent-callable CLI!).

- [ ] **Step 1: Write failing tests in `crates/crew-core/tests/worktrees.rs` (registered in `tests/all.rs`) and `crates/local-brain-server/tests/crew/factory.rs`**
  - `worktree_full_lifecycle_create_edit_diff_revert_commit_and_remove`: initializes a temp git repo, creates isolated worktree with Hindsight context injected cleanly (ignored by git status), edits two files, verifies structured `DiffFile` + `DiffHunk` parsing, reverts file 1, commits file 2, verifies commit SHA on isolated branch without mutating `main`, and removes worktree cleanly.
  - `worktree_rejects_flag_injection_path_traversal_and_foreign_removal`: asserts branch `"-c"`, path `"../escape"`, and removing a path outside `.mercury-worktrees/` are all rejected cleanly.
  - HTTP integration test in `local-brain-server/tests/crew/factory.rs`: verifies auth, outsider `403`, repo approval check (refuses unapproved arbitrary directories!), worktree create → diff → terminal run (`git status`) → commit → delete lifecycle, and `door/rules.rs` completeness.
- [ ] **Step 2: Run tests to verify RED**
  - Run: `cargo test --offline -j 4 -p crew-core --test all -- worktrees::`
- [ ] **Step 3: Implement `crew-core/src/worktrees.rs`, `local-brain-server/src/crew/worktrees.rs`, `door/rules.rs` rules, and `local-brain worktree` CLI**
  - Enforce fail-closed repo authorization: HTTP routes ONLY allow repo paths that are explicitly registered in the workspace's approved connected folders (`brain_folder` / workspace repo config) and ONLY in local desk mode (`tid == LOCAL_TENANT_ID && s.store.config.at_desk(&actor)`), returning `403` on multi-tenant SaaS or unapproved paths!
- [ ] **Step 4: Build binary and run tests + `rules::` + security + architecture suites**
  - Run: `cargo build --offline -j 4 -p local-brain-server --bin local-brain && cargo test --offline -j 4 -p crew-core --test all -- worktrees:: && cargo test --offline -j 4 -p local-brain-server --test crew -- factory:: && cargo test --offline -j 4 -p local-brain-server --test all -- rules:: && cargo test --offline -j 4 -p local-brain-server --test security_pentest --test architecture_boundaries`
- [ ] **Step 5: Commit**
  - `git commit -m "feat(worktrees): add pure-Rust parallel git worktrees, diff parser, terminal runner, HTTP API, and CLI"`

---

### Task 7: Instant-Feel Shell Core (`morph.js`, `O(1)` `s.byKind`, Delta Sync Consumer, `lazyOn` Splitting, List Windowing & `React.lazy` Mind Views) (`apps/desktop`)

**Files:**
- Create: `apps/desktop/src/shell/morph.js`
- Create: `apps/desktop/src/test/morph.test.ts`
- Modify: `apps/desktop/src/shell/ui.js`
- Modify: `apps/desktop/src/shell/state.js`
- Modify: `apps/desktop/src/shell/main.js`
- Modify: `apps/desktop/src/shell/style.css` & `chat.css` (add `content-visibility: auto; contain-intrinsic-size` on `.turn`, `.fac-card`, `.roster-row`)
- Modify: `apps/desktop/src/mercury/Section.tsx`
- Modify: `apps/desktop/vite.config.ts`

**Interfaces:**
- Consumes: Task 5's `GET /api/w/{wid}/delta?since=<rev>` (falling back seamlessly to full `GET /api/w/{wid}` whenever the server/mock doesn't implement `/delta` or returns `full: true`), existing `state.js`, `ui.js`, `main.js`, `Section.tsx`.
- Produces:
  - `morphChildren(fromParent, toParent)` in `morph.js`
  - `lazyOn(names, loader)` in `ui.js`
  - `O(1)` `s.byKind` + incremental delta merge + in-memory `workspaceCache` + `visibilitychange` polling backoff in `state.js`
  - Lazy dynamic loaders for standalone heavy shell modules (`factory.js`, `marketplace.js`, `code.js`) in `main.js` + `React.lazy` across all 14 Mind views in `Section.tsx` + `react-vendor` manual chunk in `vite.config.ts`.

- [ ] **Step 1: Write failing tests in `apps/desktop/src/test/morph.test.ts`**
  - `morphChildren` preserves unchanged DOM node identity, `[data-live]` React subtrees, focused `<input>`/`<textarea>` values & cursor selection, and updates siblings accurately.
  - `lazyOn` loads deferred command modules once on first `fire()` and invokes registered handlers cleanly without duplicate command errors.
  - `applyDelta` merges upserted entries and removes missing IDs cleanly while updating `s.objects` and `s.byKind` in `O(changed)` time.
- [ ] **Step 2: Run test to verify RED**
  - Run: `pnpm --dir apps/desktop exec vitest run src/test/morph.test.ts`
- [ ] **Step 3: Implement `morph.js`, `lazyOn`, `state.js` (`s.byKind` + delta sync + `workspaceCache` + hidden backoff), `main.js` lazy pages, CSS `content-visibility`, `Section.tsx` `React.lazy`, and `vite.config.ts` `manualChunks`**
- [ ] **Step 4: Run tests, typecheck, and production build**
  - Run: `pnpm --dir apps/desktop exec vitest run src/test/morph.test.ts src/test/shell.test.ts src/test/mercury.test.tsx src/test/factory.test.ts src/test/contrast.test.ts src/test/contrast-windows.test.tsx && pnpm --dir apps/desktop typecheck && pnpm --dir apps/desktop build`
- [ ] **Step 5: Commit**
  - `git commit -m "perf(desktop): add DOM morphing, O(1) entry index, delta sync, lazyOn splitting, and React.lazy Mind chunks"`

---

### Task 8: 10x Software Factory Pipeline Cockpit, Knowledge-Impact & Embedded Hindsight Recall/Reflect Inspector (`apps/desktop`)

**Files:**
- Modify: `apps/desktop/src/shell/factory.js`
- Modify: `apps/desktop/src/shell/factory.css`
- Modify: `apps/desktop/src/shell/shell.js` (`⌘K` `"Recall context"` + `"Worktrees & Diffs"` entries)
- Modify: `apps/desktop/src/test/factory.test.ts`

**Interfaces:**
- Consumes: Task 5's `GET /api/w/{wid}/factory` (`pipeline`, `contextEngine`, `knowledgeImpact`, `repos`), `POST /api/w/{wid}/context/pack`, `POST /api/w/{wid}/context/reflect`, `todo.create`, `brain.distill`.
- Produces:
  - Live **5-Stage Delivery Pipeline Strip** (`Intent & Brain → Queued → Building → Verifying & Proof → Shipped`) with conversion rates, bottleneck amber highlight, cycle-time & agent-concurrency (`X/3`) gauges, synchronized with Timeline Replay Scrubber & Slide Showcase mode.
  - Live **Hindsight Context Engine & Knowledge-Impact** bar (`p50`/`p95` ms sparkline, entity/model/edge counts, most-cited ADRs, review queue count, repo badges) + toggleable **Memory & Recall/Reflect Inspector** drawer (and global `⌘K` → `"Recall context"`) displaying confidence, channels (`BM25`, `Vector`, `Graph`, `Temporal`), **Supersession/Contradiction alerts**, missing-entity gaps, **`Copy for Claude / Codex / Cursor`**, **`Dispatch to Builder`** (`todo.create` with cited context), and **`Distill run`** button.

- [ ] **Step 1: Write failing tests in `apps/desktop/src/test/factory.test.ts`**
  - `renders 5-stage delivery pipeline with conversion rates, replay sync, knowledge impact, and stage filtering`
  - `runs embedded Hindsight Recall & Reflect inspector, shows contradiction alerts, and dispatches cited Builder ticket`
- [ ] **Step 2: Run test to verify RED**
  - Run: `pnpm --dir apps/desktop exec vitest run src/test/factory.test.ts`
- [ ] **Step 3: Implement Pipeline Strip, Context Engine sparkline, Knowledge-Impact strip, embedded Recall/Reflect Inspector, and `⌘K` entries**
- [ ] **Step 4: Run tests and verify WCAG contrast across all 5 looks**
  - Run: `pnpm --dir apps/desktop exec vitest run src/test/factory.test.ts src/test/contrast.test.ts src/test/contrast-windows.test.tsx src/test/phone-style.test.ts`
- [ ] **Step 5: Commit**
  - `git commit -m "feat(factory): add 5-stage software delivery pipeline cockpit and embedded Hindsight Recall/Reflect inspector"`

---

### Task 9: Orca + T3 Parallel Coding Workspace UI — Worktrees, Live Diff Viewer, Chat ↔ Terminal Toggle & Mobile Diff/Approval Polish (`apps/desktop`)

**Files:**
- Create: `apps/desktop/src/shell/code.js`
- Create: `apps/desktop/src/shell/code.css`
- Modify: `apps/desktop/src/shell/components.css` (import `./code.css` BEFORE `@import url('./phone.css');` — critical for `phone-style.test.ts`!)
- Modify: `apps/desktop/src/shell/phone.css` (responsive mobile diff review & approval cards)
- Modify: `apps/desktop/src/shell/shell.js` (add `Code` / `Worktrees` nav rail button cleanly using Lucide `GitBranch` icon)
- Modify: `apps/desktop/src/shell/main.js` (register lazy `code` route)
- Create: `apps/desktop/src/test/code.test.ts`

**Interfaces:**
- Consumes: Task 6's `/api/w/{wid}/worktrees*` endpoints and Task 5's `/api/w/{wid}/context/pack`.
- Produces:
  - Pitch-black `#code` **Parallel Coding Workspace** page (accessible via nav rail `GitBranch` button and `⌘K` → `"Code & Worktrees"`):
    - **Left sidebar:** Approved local repos + active parallel git worktrees (branch badge, `+add / -del` stats, running status dot, `+ New worktree` dialog allowing branch name, base ref, optional Hindsight Context Pack auto-injection).
    - **Main pane with `Diff | Terminal | Run Agent` segmented toggle (Chat ↔ Live Terminal + Diff!):**
      - **Live Diff Viewer:** Unified / Side-by-Side toggle, per-file tree with `+add / -del` counts, colored hunk lines, per-file **Revert** (with confirmation), and **Review & Commit** dialog (commit message + staged files list).
      - **Live Terminal View:** Monospace pitch-black terminal output log with auto-scroll, command runner input, BYOS CLI quick-launch (`Claude Code`, `Codex`, `Gemini CLI`, `OpenCode` where detected), and **Stop** button for running tasks.
    - **Mobile / narrow layout (`phone.css`):** Responsive single-column diff + commit/approval bar so remote/phone users can inspect diffs and approve/revert cleanly.

- [ ] **Step 1: Write failing Vitest tests in `apps/desktop/src/test/code.test.ts`**
  - `lists repos and parallel worktrees, creates a worktree with Hindsight context, inspects unified and side-by-side diffs, toggles live terminal, and commits reviewed changes`
  - `shows honest empty/unavailable state when no local git repos are connected or on server without local repos`
- [ ] **Step 2: Run test to verify RED**
  - Run: `pnpm --dir apps/desktop exec vitest run src/test/code.test.ts`
- [ ] **Step 3: Implement `code.js`, `code.css`, `phone.css` mobile diff rules, and wire `#code` nav rail + lazy route in `shell.js` & `main.js`**
  - Remember `phone-style.test.ts` invariant: `@import url('./phone.css');` MUST remain the FINAL line of `apps/desktop/src/shell/components.css`, and `:hover` opacity rules stay inside `@media (hover: hover) and (pointer: fine)`!
- [ ] **Step 4: Run desktop test suite + typecheck + build**
  - Run: `pnpm --dir apps/desktop exec vitest run src/test/code.test.ts src/test/phone-style.test.ts src/test/contrast.test.ts src/test/contrast-windows.test.tsx src/test/shell.test.ts && pnpm --dir apps/desktop typecheck && pnpm --dir apps/desktop build`
- [ ] **Step 5: Commit**
  - `git commit -m "feat(code): add Orca/T3 parallel git worktree workspace, live diff viewer, and terminal toggle"`

---

### Task 10: Final Whole-Branch Verification, Live Compiled Binary E2E, Relay Baton & PR #12 Update

**Files:**
- Modify: `_relay/HANDOFF.md`
- Create: `_relay/archive/<timestamp>-antigravity.md`

- [ ] **Step 1: Run complete verification matrix (zero skips!)**
  ```bash
  python3 scripts/outbound.py
  cargo clippy --offline -j 4 --workspace --all-targets -- -D warnings
  cargo build --offline -j 4 -p local-brain-server --bin local-brain
  cargo check --offline -j 4 -p local-brain-server --no-default-features --bin local-brain
  cargo test --offline -j 4 -p workspace-core --test all -- context_pack:: recall_eval:: programs::
  cargo test --offline -j 4 -p crew-core --test all -- recall_context:: worktrees:: meeting_brief:: runs::
  cargo test --offline -j 4 -p mcp-server
  cargo test --offline -j 4 -p local-brain-server --test crew -- factory::
  cargo test --offline -j 4 -p local-brain-server --test all -- rules::
  cargo test --offline -j 4 -p local-brain-server --test security_pentest --test saas_live_isolation --test architecture_boundaries
  pnpm --dir apps/desktop typecheck
  pnpm --dir apps/desktop test
  pnpm --dir apps/desktop build
  ```
- [ ] **Step 2: Run live compiled binary E2E check (`./target/debug/local-brain crew --ui-dir apps/desktop/dist`, `local-brain recall`, `local-brain reflect`, `local-brain worktree`)**
  - Verify live Hindsight recall (`< 5 ms` warm, supersession alert, zero locked leakage), live `reflect`, live `/api/w/{wid}/delta`, live `/api/w/{wid}/factory` 5-stage pipeline + `contextEngine`, and live `/api/w/{wid}/worktrees` create → edit → diff → commit → delete on a temporary git repo; clean up temp dirs & stop `local-brain`.
- [ ] **Step 3: Whole-branch fresh reviewer check (`references/final-review.md`)**
  - Dispatch fresh reviewer subagent over full diff `f15d287..HEAD` to confirm spec compliance, security invariants, and zero regressions; fix any Critical/Important finding.
- [ ] **Step 4: Archive Shift 18 baton, write Shift 19 `_relay/HANDOFF.md`, push ONLY to `origin/tony/join-next` (never merge `main`), and update PR #12**
