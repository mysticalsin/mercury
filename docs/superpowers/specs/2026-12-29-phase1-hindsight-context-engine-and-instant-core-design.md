# Phase 1 Design: Pure-Rust Hindsight Engine (Recall + Reflect + Repo Memory), Instant-Feel Core & Software Delivery Pipeline

**Date:** 2026-12-29
**Status:** Upgraded v2 — Pending Owner Confirmation
**Program Position:** Phase 1 of 3 (Phase 1: Pure-Rust Hindsight Engine + Instant-Feel Core + Live Software Pipeline Cockpit → Phase 2: Orca/T3 Parallel Git Worktrees, Live Diff Viewer & Terminal → Phase 3: Agently Composer Polish & Remote Companion)
**Chosen Architecture:** Approach 1 — Unified Pure-Rust Core + Incremental Shell Upgrade

---

## 1. Intent & Why

Mercury combines an Agently-foundation desktop shell, pitch-black Rain visual identity, pure-Rust Second Brain (`workspace-core`), enterprise multi-tenant governance, and a live Software Factory (`#factory`). To make Mercury **genuinely 10x better** for both everyday thinking and serious software development, Phase 1 delivers three breakthroughs in pure Rust and lean shell JS:

1. **True Hindsight-Grade Second Brain for ANY LLM (`< 5 ms` warm):** Not just flat keyword search — a pure-Rust **4-Network Hindsight Engine** (`World` facts, `Experiences`/episodes, `Observations`, `Mental Models`) supporting **both `recall_context` and `reflect_context`**:
   - **4-Way Retrieval + Temporal Window Parsing:** In-memory BM25 + `int8` Model2Vec vectors + uncapped 1–2 hop graph traversal (`Wikilink`, `Causal`, `Entity`, `Temporal`) + deterministic natural-language temporal windows (`"yesterday"`, `"last week"`, `"last 30 days"`, `"Q3"`, `"2026-12"`, `"latest"`).
   - **Bi-Temporal Supersession, Contradictions & Epistemic Calibration:** Automatically detects when a newer ADR/Decision/note supersedes an older fact on the same entity, surfaces `contradictions[]`, scores `confidence` (`high | medium | low`), and reports `missingEntities[]` so LLMs stop hallucinating stale or nonexistent facts.
   - **Read-Only Git Repo & Architecture Memory:** Indexes approved local git repositories (branch, recent 25 commits via `git --no-optional-locks`, dirty files, `AGENTS.md`/`CLAUDE.md`/`README.md`/`docs/**/ADR*`) straight into the same `< 5 ms` `RetrievalGraph` so software-dev LLMs get unified Second Brain + Codebase context in one call.
   - **Zero-Friction Universal Exposure:** MCP `recall_context` + `reflect_context` tools + dynamic `mercury://context/{active,engineering,decisions}` MCP resources; CLI `local-brain recall` (with `--format markdown|xml|json`, `--out <file>`, `--repo <path>`) + `local-brain reflect`; HTTP `POST /api/context/{pack,reflect}` & `POST /api/w/{wid}/context/{pack,reflect}`; and pull-based Mercury internal agent tools.
2. **Real Instant-Feel Speed Across Rust + Desktop:**
   - Background pre-warming of `Index` + `RetrievalGraph` on startup so the *first* recall is `< 5 ms`.
   - Separate internal `cache_epoch` + sidecar stat fingerprints caching `Arc<VaultOverview>`, `Arc<HindsightGraphPayload>`, and `Arc<RetrievalGraph>` (leaving `Files::revision` intact); batched `rename_folder` (1 SQLite sync instead of N).
   - `O(1)` `s.byKind` index, targeted DOM morphing (`morph.js`) replacing `#app.innerHTML` wipes, in-memory stale-while-revalidate workspace LRU cache, hidden-tab polling backoff, `ui.js::lazyOn` splitting heavy standalone shell modules (`factory.js`, `marketplace.js`, `import-reader.js`), and `React.lazy` splitting all 14 Mind views + `react-vendor` manual chunk.
3. **10x Software Delivery Pipeline Cockpit (`#factory` — matching the X video showcase):**
   - Live **5-Stage Delivery Pipeline Strip** (`Intent & Brain → Queued → Building → Verifying & Proof → Shipped`) with stage flow connectors, conversion rates, bottleneck highlight, cycle-time & agent-concurrency (`X/3`) gauges, live Hindsight Recall SLO sparkline (`p50`/`p95` ms), synchronized **Timeline Replay Scrubber**, and **Slide Showcase** mode.
   - Embedded **Hindsight Memory & Recall Inspector** inside `#factory` (and globally via `⌘K` → `"Recall context"`) displaying live channels, confidence, supersession/contradiction alerts, **`Copy for Claude / Codex / Cursor`**, and **`Dispatch to Builder`** (creating a real scoped Factory ticket pre-loaded with the cited context pack!).

---

## 2. Goals, Non-Goals & Anti-Goals

### Goals
- `< 5 ms` warm 4-way Hindsight recall on 1,000+ engineering notes (with deterministic benchmark gate in tests).
- Bi-temporal supersession/contradiction alerts, temporal window parsing, and epistemic confidence/gaps on every `ContextPack` and `ReflectBrief`.
- Read-only git repo context indexing for approved local folders (laying the exact repo metadata foundation for Phase 2's parallel git worktrees & diff viewer).
- Universal LLM access via MCP tools + dynamic `mercury://context/*` resources, CLI `local-brain recall` / `local-brain reflect`, HTTP endpoints, and Mercury internal pull-based agent tools.
- Measurable shell speed & bundle reduction (DOM morphing, `O(1)` `s.byKind`, `lazyOn` shell route splitting, `React.lazy` Mind views, cached workspace switch, hidden-tab backoff) with zero broken Vitest suites.
- Full-fidelity Software Delivery Pipeline + embedded Hindsight Memory Inspector in `#factory` synchronized with Timeline Replay and Slide Showcase.

### Non-Goals (Deferred to Phases 2 & 3)
- Spawning parallel `git worktree` sandboxes, interactive unified/side-by-side git Diff Viewer with hunk revert/commit/PR, PTY terminal toggle, and BYOS CLI repo execution (**Phase 2**).
- Inline voice dictation across every composer, macOS TCC System Settings deep-link banners, unreviewed MCP tool confirmation UI, and remote phone diff review (**Phase 3**).
- Downloading new ML weights or GPU runtimes (keeps opt-in pure-Rust Model2Vec `potion-base-8M` + zero-dependency BM25/graph).
- Changing `mcp-server`'s `prompts/list` `-32601` behavior or `CHOSEN` 3-tool boundary for `client.only` keys.

### Anti-Goals (Must Never Happen)
- **Zero Locked-Note / `Closed`-Note Disclosure:** Locked AES-256-GCM notes and agent-closed (`Closed`) notes NEVER enter `RetrievalGraph`, `ContextPack`, `ReflectBrief`, MCP tools/resources, CLI output, HTTP responses, or `#factory` `contextEngine`. External responses **omit locked-note counts entirely** (`mcp-server/src/tests.rs:180`). Human UI `GET /api/hindsight/graph` keeps showing the user's own agent-closed notes (`agents: false`) while excluding locked notes.
- **Zero Stale Locked/Deleted Reads:** Warm `context_pack()` validates every selected file-backed hit with `Stamp::at` (dropping externally deleted or newly locked notes immediately without full directory scans).
- **Zero Git Mutations or Sandbox Escapes:** Read-only repo indexing runs strictly with `git --no-optional-locks` read-only commands (`rev-parse`, `status --porcelain`, `log`) inside explicitly user-approved local folder roots, never on non-desk SaaS tenants.
- **Zero Regressions / Zero Fake Telemetry:** All 12 `AGENTS.md` invariants, `#![forbid(unsafe_code)]`, all 969 desktop tests, all Rust workspace tests, `scripts/outbound.py`, and `cargo clippy --workspace --all-targets -- -D warnings` stay 100% green.

---

## 3. Architectural Constraints

1. **Pure Rust Core (`#![forbid(unsafe_code)]`):** All indexing, temporal parsing, supersession detection, `RetrievalGraph`, `repo_context`, `ContextPack`, `ReflectBrief`, MCP, CLI, and HTTP live in Rust (`crates/*`).
2. **Strict Crate DAG (`architecture_boundaries.rs`):**
   - `crates/workspace-core`: `Shared` caches (`cache_epoch`, `SidecarFingerprint`, `overview_arc`, `hindsight_graph_arc`, `retrieval_graph_arc`, background pre-warm), batched `move_folder`, `search_channels`, `repo_context.rs` (read-only git metadata + architecture doc extraction), `context_pack.rs` (temporal parser, supersession/contradiction detector, uncapped `O(N)` `RetrievalGraph`, 4-way RRF `ContextPack`, `ReflectBrief`, `RecallMetrics`).
   - `crates/crew-core`: pull-based `recall_context` & `reflect_context` internal agent tools (`agent_tools.rs`), `retrieval::pack_context` & `retrieval::reflect_context` merging Brain + `vault.for_assistants()` + approved connected repo folders, recording `readers::seen` + `note_read`.
   - `crates/mcp-server`: `recall_context` + `reflect_context` read-only tools (excluded from `CHOSEN`) + dynamic `resources/read` URIs (`mercury://context/active`, `mercury://context/engineering`, `mercury://context/decisions`) without altering `resources/list` for empty/chosen-only vaults.
   - `crates/local-brain-server`: `POST /api/context/pack` & `POST /api/context/reflect` on `AppState` (`done(...)` in `door/rules.rs`), `POST /api/w/{wid}/context/pack` & `POST /api/w/{wid}/context/reflect` on `CrewState` (`shown(...)` in `door/rules.rs`), CLI `local-brain recall` & `local-brain reflect`, startup background pre-warm hook, and enriched `GET /api/w/{wid}/factory` (`pipeline`, `cycleMetrics`, `contextEngine`, `repos`).
3. **Security Invariants:** Prompt-injection quarantine (`defense::scan_prompt_threats`) + secret scrubbing (`scrub_secrets`) on every packed excerpt; fail-closed auth, DNS-rebinding, origin allowlist, `door/rules.rs`, and tenant isolation.

---

## 4. Approaches Considered

| Approach | Summary | Trade-offs | Decision |
| :--- | :--- | :--- | :--- |
| **1. Unified Pure-Rust Core + Incremental Shell Upgrade** | Build Hindsight Recall + Reflect + Read-Only Repo Context + `Shared` caches in `workspace-core`, expose via MCP/CLI/HTTP/agents, upgrade `#factory` cockpit, and optimize `state.js`/`ui.js`/`Section.tsx` in place. | Requires careful DOM morphing & `lazyOn` extraction, but preserves single-binary pure-Rust speed, all 12 security invariants, all 969 tests, and zero duplicate state. | **Selected** |
| **2. Separate Context/Search Sidecar Daemon** | Run a second indexing/context process beside `local-brain`. | Duplicates auth/tenant/closed-note enforcement, adds IPC latency, breaks single-binary local-first packaging. | Rejected |
| **3. Full React Rewrite of Shell** | Rewrite all 110 vanilla JS shell modules into React. | Massive regression risk across 103 desktop test files and breaks parity with `agently-copy`'s lean shell. | Rejected |

---

## 5. Detailed Design

### 5.1 Pure-Rust Hindsight Engine (`crates/workspace-core`)

#### A. `Shared` Caching, Background Pre-Warm & Batched Folder Rename (`vault.rs`, `closed.rs`, `vault/notes.rs`, `vault/folders.rs`)
- Keep `Files::revision` semantics untouched; add internal `cache_epoch: AtomicU64` bumped on every in-memory mutation (`reload`, `forget`, `put_through`, `reflect_hindsight`, `set_note_closed`, `set_folder_closed`) and external `self.files()` diffs.
- Add `SidecarFingerprint` hashing `(mtime_nanos, len)` across `.noura/workspace.yaml`, `.rain/{folders,smart_folders,closed,ontology_labels}.json`, `state_dir()/{reflected.txt,locked.json}`.
- Cache `Arc<VaultOverview>`, `Arc<HindsightGraphPayload>`, and `Arc<RetrievalGraph>` keyed by `(cache_epoch, today, for_assistants, agents, only_hash, sidecar_fp)` plus `RecallMetrics` (64-sample ring buffer with `p50_ms`, `p95_ms`, `last_recall_ms`, `cache_hits`, `cache_misses`, recent sparkline points).
- Add `WorkspaceVault::warm_background(&self)` spawned on `local-brain` startup (non-blocking thread warming `Index` + `for_assistants().retrieval_graph_arc()` so the very first LLM recall is `< 5 ms`).
- Batch `move_folder()` via lock-held `set_folder_batched` so renaming a 50-note folder runs 1 vault refresh + 1 SQLite `sync_index()`.

#### B. Read-Only Git Repo Context (`crates/workspace-core/src/repo_context.rs`)
- Pure-Rust read-only inspector `inspect_repo(root: &Path) -> Option<RepoSnapshot>`:
  - Checks `root.join(".git").exists()` (fast stat, zero subprocess when not a git repo).
  - Runs `git --no-optional-locks` with tight 2-second timeout: `rev-parse --abbrev-ref HEAD`, `status --porcelain=v1` (capped at 50 paths), `log -n 25 --date=short --pretty=format:%h%x1f%ad%x1f%an%x1f%s`.
  - Reads bounded architecture docs if present (`AGENTS.md`, `CLAUDE.md`, `README.md`, and up to 20 `docs/**/*.md` files matching `adr|rfc|architecture|design|runbook`, capped at 16 KB each, strictly rejecting symlinks escaping `root`).
  - Cached per `(repo_root, head_ref_mtime, index_mtime)` so repeated queries cost `< 0.1 ms`.

#### C. Uncapped `RetrievalGraph`, Temporal Parser, Supersession Detection, 4-Way `ContextPack` & `ReflectBrief` (`crates/workspace-core/src/context_pack.rs`)
- **Uncapped `O(N)` `RetrievalGraph`:** Indexes 100% of visible unlocked/open notes, meetings, tasks, skills, orbs (and optionally attached `RepoSnapshot` commits/docs) with zero `O(N²)` layout/Jaccard:
  - Entities include `Person | Account | Project | Department | Decision | Risk | Directive | Skill | Topic | Repo | Service | Ticket | Rule` (extracting backticked crate/file paths, `ADR-\d+`, `RFC-\d+`, `PR #\d+`, `[A-Z]{2,}-\d+`, engineering tags, and normalized aliases).
  - Typed adjacency: `Wikilink` (`1.0`), `Causal` (`0.95`, task↔meeting↔note), `Entity` (`0.75`, skipping hub entities in `> 25%` of docs), `Temporal` (`0.45`).
- **Deterministic `TemporalWindow` Parser:** Extracts explicit date bounds from query text (`today`, `yesterday`, `last week` / `past 7 days`, `last month` / `past 30 days`, `this year`, `Q1..Q4 [YYYY]`, `YYYY-MM`, `YYYY`, `latest`/`most recent`) relative to `vault.today()`, boosting in-window items (`1.35x`) and penalizing out-of-window items (`0.55x`) while recording `temporalWindow` in the response.
- **Bi-Temporal Supersession & Contradiction Detection:**
  - Recognizes explicit supersession markers (`supersedes [[X]]`, `replaces ADR-019`, `deprecated`, `superseded by`) AND compares dated decisions/ADRs sharing the same canonical entity: marks older entries `supersededBy: Some(newer_title)`, demotes them below the newer truth, and emits structured `contradictions: Vec<ContradictionNote>` (`entity`, `olderTitle`, `olderDate`, `newerTitle`, `newerDate`, `reason`).
- **4-Way RRF Fusion + Epistemic Calibration (`ContextPack`):**
  - Fuses BM25 (`search_channels`, `1.0`), `int8` Model2Vec Vector (`1.0`), 1–2 hop `RetrievalGraph` (`0.9`, hop decay `1.0 / 0.65 / 0.35`), and Temporal/Domain Authority (`0.45`, `1.20x` domain boost).
  - Runs per-hit `Stamp::at` freshness check (dropping externally deleted/locked notes immediately), `defense::scan_prompt_threats`, `scrub_secrets`, and greedy token-budget packing (`256..=16_000`, `chars.div_ceil(4)`).
  - Computes `confidence` (`"high" | "medium" | "low"` from top RRF score + multi-channel agreement + entity coverage) and `missingEntities: Vec<String>` (named capitalized/backticked/ticket query terms absent from memory).
  - Formats `formattedPrompt` in model-agnostic Markdown or XML (`format: "markdown" | "xml"`, default `"markdown"`) framed with `<mercury_context>` untrusted-data boundaries and `[1..N]` citations.
- **Hindsight `ReflectBrief` (`vault.reflect_context(ReflectRequest)`):**
  - Synthesizes a grounded, structured brief on a topic/entity/domain from all matching `World` facts, `Experiences` (meetings/commits), `Observations`, `Mental Models`, `decisions`, `openRisks`, `contradictions`, and `missingEntities`, with full `[1..N]` citations and `formattedPrompt`.

#### D. Universal LLM Entrypoints
1. **MCP (`crates/mcp-server`):**
   - Tools (both `Access::Read`, omitted from `CHOSEN`): `recall_context` and `reflect_context` (merging `vault.for_assistants()` + authorized `Company::known`).
   - Dynamic resources readable via `resources/read` (not added to `resources/list` so empty/chosen-only list tests remain intact): `mercury://context/active`, `mercury://context/engineering`, `mercury://context/decisions` (blocked for `client.only` keys).
2. **CLI (`local-brain`):**
   - `local-brain recall <QUERY> [--budget 2400] [--domain engineering] [--format markdown|xml|json] [--repo PATH] [--no-graph] [--out FILE] [--db PATH] [--workspace ID]`
   - `local-brain reflect <TOPIC> [--budget 2400] [--domain engineering] [--repo PATH] [--json] [--db PATH] [--workspace ID]`
3. **HTTP (`local-brain-server` + `door/rules.rs`):**
   - `AppState`: `POST /api/context/pack` (`done`), `POST /api/context/reflect` (`done`).
   - `CrewState`: `POST /api/w/{wid}/context/pack` (`shown`), `POST /api/w/{wid}/context/reflect` (`shown`) merging workspace Brain + actor vault (`notes_of(&actor)`) + approved workspace repo snapshots.
4. **Internal Mercury Agents (`crates/crew-core`):**
   - Pull-based read-only tools `recall_context` and `reflect_context` in `agent_tools.rs` (recording `readers::seen_items` + `note_read`, keeping normal chat turns pull-only with zero `computer::outside` auto-tainting) + Hindsight entity/model enrichment in `search_brain` / `/search`.

---

### 5.2 Software Delivery Pipeline Cockpit & Memory Inspector (`#factory`)

1. **Backend (`GET /api/w/{wid}/factory`):**
   - `pipeline`: `{ stages: [{ id, label, count, active, conversionPct }], medianCycleMins, activeSlots, maxSlots, bottleneckStage }` across `intent`, `queued`, `building`, `verifying`, `shipped`.
   - `contextEngine`: `{ available, engine, indexedDocs, entityCount, observationCount, mentalModelCount, edgeCount, lastRecallMs, p50RecallMs, p95RecallMs, cacheHits, cacheMisses, recentMs: Vec<f64> }` (strictly zero locked-note count).
   - `repos`: read-only summaries of approved workspace folders containing `.git` (`name`, `branch`, `dirtyCount`, `recentCommits`).
2. **Frontend (`factory.js`, `factory.css`, `shell.js` `⌘K`):**
   - Live **5-Stage Delivery Pipeline Strip** with flow chevrons, conversion rates, bottleneck amber highlight, cycle-time & agent-concurrency gauge (`X/3`), synchronized with **Timeline Replay Scrubber** and **Slide Showcase** mode (`1440×900`).
   - Live **Hindsight Context Engine** bar with real-time `p95` ms sparkline + toggleable **Memory & Recall Inspector** drawer (and global `⌘K` → `"Recall context"` command) showing channels (`BM25`, `Vector`, `Graph`, `Temporal`), confidence badge, **Supersession/Contradiction alerts**, missing-entity gaps, **`Copy for Claude / Codex / Cursor`**, and **`Dispatch to Builder`** (creating a real Factory ticket pre-loaded with the cited context pack!).

---

### 5.3 Instant-Feel Performance Core (`apps/desktop`)

1. **`O(1)` `s.byKind` index** in `state.js` (with direct-mutation length guard for test compatibility).
2. **Targeted DOM Morphing (`apps/desktop/src/shell/morph.js`)** in `state.js::paint`, preserving `[data-live]` React subtrees, matched element identities, focused `<input>`/`<textarea>` values & selections, and scroll positions.
3. **In-Memory Workspace LRU Cache & Hidden-Tab Polling Backoff** in `state.js` (`0 ms` perceived workspace switching while revalidating in background; zero secrets/locked bodies persisted to `localStorage`).
4. **Measured Code Splitting (Zero Broken Tests):**
   - `lazyOn(cmd, loader)` in `apps/desktop/src/shell/ui.js` (leveraging `fire()` already being `async`) + lazy dynamic loading of standalone heavy shell modules (`factory.js`, `marketplace.js`, `import-reader.js`) with synchronous module-cache fast path.
   - `React.lazy` + `<Suspense>` across all 14 Mind views in `apps/desktop/src/mercury/Section.tsx` + `react-vendor` manual chunk in `apps/desktop/vite.config.ts`.

---

## 6. Verification & Performance Gates

- **1,000-Note + 200-Meeting + 200-Task Rust Benchmark Test:** Proves warm `recall_context` `< 5 ms` (`--release`; `< 80 ms` debug), warm `overview_arc()` `< 1 ms`, and 50-note batched `rename_folder` executes in 1 index sync.
- **Accuracy & Calibration Tests:** Proves 1-hop/2-hop graph lift with zero shared keywords, natural-language `TemporalWindow` filtering, `ADR-042 supersedes ADR-019` contradiction detection, epistemic `confidence` + `missingEntities`, and `reflect_context` grounded synthesis.
- **Security & Isolation Tests:** Locked + `Closed` invisibility, zero locked-count disclosure in `ContextPack`/`contextEngine`/MCP, per-hit `Stamp::at` external deletion/lock rejection, prompt-injection quarantine, secret scrubbing, `client.only` denial, read-only git symlink escape rejection, cross-tenant `403`, and `door/rules.rs` completeness.
- **Desktop & E2E Gates:** `morph.test.ts`, expanded `factory.test.ts`, full `pnpm --dir apps/desktop typecheck && test && build`, `python3 scripts/outbound.py`, `cargo clippy --workspace --all-targets -- -D warnings`, and live `local-brain crew` + `local-brain recall` + `local-brain reflect` binary E2E check.
