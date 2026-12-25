# AGENTS.md (the rules for everybody who changes Mercury, people and AI tools)

This repository (`mysticalsin/mercury`) is the standalone, pure-Rust + Tauri v2 macOS Mind, Apple Notes Studio, and Enterprise Department Brain Gateway. It is intentionally split from `mysticalsin/secondary` (Cloudflare Workers Enterprise Control Plane).

## 1. Non-Negotiable Architecture Rules
- **Pure Rust Core:** All indexing, search, cryptography, connector parsing, meeting extraction, Privacy Firewall checks, MCP protocol handling, and HTTP APIs MUST live in Rust (`crates/*`). Never introduce Electron, Node sidecars, or Python helpers.
- **Isolate Native macOS FFI:** Keep `#![forbid(unsafe_code)]` in core crates; isolate any Swift / Objective-C / CoreAudio / ScreenCaptureKit / EventKit / Touch ID (`LAContext`) bindings in one dedicated `crates/macos-bridge` crate.
- **Zero Fake Features / Zero Telemetry:** Every connector, model adapter, MCP tool, and Enterprise Gateway button must execute real logic and have an automated test. Never emit third-party telemetry.
- **Single Narrow Cloud Contract:** Talk to Rain Enterprise ONLY via `https://secondary-mcp-dev.tony-walteur.workers.dev/bridge/v1/*` (`personal/hub`, `personal/push-to-enterprise`, `skills/registry`, `ontologies`, `brains/:id/ontology/overview`, `memory/recall`, `memory/reflect`) using a scoped `sec_pat_...` Bearer token.
- **One place to push:** Push only to GitHub, `mysticalsin/mercury`. Never to Azure or any other place, and never merge into `main` yourself: the owner merges. `scripts/pre-push` refuses every other address; install it once per clone (the command is in the file) and never go around it.

## 2. Performance Targets (Apple Silicon SLOs)
- **< 1 ms** FTS5 search at 10,000+ docs (`crates/workspace-core/src/search.rs`: SQLite WAL + 256MB `mmap_size` + `porter unicode61` + incremental `(mtime, size)` diffing).
- **< 5 ms** Hybrid Semantic Recall (next upgrade for Codex): add `sqlite-vec` or `usearch` HNSW int8 vectors with local Apple Silicon Metal embeddings (`candle` / `fastembed`) fused via Reciprocal Rank Fusion (`1/(60+r_bm25) + 1/(60+r_vec)`).
- **Watermark-Only Connector Sync (next upgrade for Codex):** persist per-connector high watermarks (`ZMODIFICATIONDATE` for Apple Notes, `ROWID` for iMessage `chat.db`, `Z_PK` for WhatsApp, `notify` FSEvents debouncer for Obsidian & Local Folders) so incremental sync touches only changed rows.
- **Native Metal Meeting Audio (next upgrade for Codex):** macOS ScreenCaptureKit + CoreAudio dual-channel capture into lock-free ring buffer -> `whisper-rs` with Metal GPU (zero cloud audio upload).
- **Spotlight-Speed Global Overlay (next upgrade for Codex):** pre-warmed menu bar daemon + `Cmd + Shift + Space` floating `NSPanel` Quick Ask / Quick Capture.

## 3. Twelve Mandatory Security Invariants (Fail-Closed)
1. **No Wildcard CORS:** Never use `CorsLayer::allow_origin(Any)`. Enforce strict loopback/Tauri origin allowlist (`crates/local-brain-server/src/security.rs`). That holds for the Mac's door; the server's door (`crates/local-brain-server/src/door/`) allows exactly the public host and its https address, with a session in place of the launch token.
2. **DNS-Rebinding Defense:** Reject any non-loopback `Host` header (`localhost`, `127.0.0.1`, `[::1]`) with `403` (`security.rs`). That holds for the Mac's door; the server's door allows exactly the public host (only `/healthz` answers any name).
3. **Hardened Response Headers:** Always emit `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`.
4. **Zero Plaintext Secrets on Disk:** Store Rain PATs, Custom MCP tokens, and BYO LLM API keys in macOS Keychain (`dev.rain.mercury`) with `ring` AES-256-GCM fallback (`crates/guard/src/secrets.rs`).
5. **AES-256-GCM Locked Notes:** Encrypt at rest (`crates/workspace-core/src/crypto.rs`); locked note bodies MUST NEVER enter FTS5, vector indexes, MCP responses, or Enterprise pushes.
6. **SSRF DNS + IP Guard:** Resolve DNS on all outbound URLs (Custom MCP, BYO LLMs, Enterprise) and block RFC1918, `169.254.0.0/16` metadata, CGNAT, IPv6 ULA/link-local, IPv4-mapped IPv6, userinfo `@`, and redirects (`security.rs`).
7. **Server-Enforced On-Device Model Lock:** When `privacy.model_mode == "on_device_only"`, refuse outbound cloud LLM calls at the Rust layer (`crates/local-brain-server/src/agent.rs`).
8. **Safe Append-Only MCP Guard:** External MCP clients can search, read unlocked notes, and save new notes, but cannot overwrite or delete existing notes when enabled (`crates/mcp-server/src/clients.rs`).
9. **Read-Only macOS Database Snapshots:** Always copy WAL-backed macOS SQLite DBs to a temp snapshot and open `SQLITE_OPEN_READ_ONLY` (`crates/workspace-core/src/connectors/databases.rs`). Never mutate Apple app databases.
10. **Indirect Prompt-Injection Quarantine:** Scan and quarantine untrusted imported messages/emails/notes before LLM prompt assembly (`crates/workspace-core/src/defense.rs`).
11. **Per-Department Isolation:** Routing rules and pushes strictly filter against ONLY the signed-in principal's authorized Enterprise department brain IDs (`crates/workspace-core/src/gateway.rs`).
12. **Verify Before Commit:** Every change MUST pass:
    ```bash
    cargo build -p local-brain-server --bin local-brain
    cargo test --workspace
    pnpm --dir apps/desktop typecheck
    pnpm --dir apps/desktop test
    pnpm --dir apps/desktop build
    ```
    A new Rust test file in `crew-core`, `workspace-core` or `local-brain-server` is listed in that crate's `tests/all.rs`, else it never runs.
    Files are read by a process of their own, the program `local-brain`. Tests that read files fail until it was built once (the first line above), also when you test only one crate.

## Relay Baton: shift handoff (MANDATORY)

This project uses `_relay/HANDOFF.md` as shared memory between AI tools (Claude Code, Codex, Antigravity, Xcode). Treat every session as a shift:

1. **Shift start:** Read `_relay/HANDOFF.md` BEFORE anything else. It is the freshest ground truth. Honor the "Decisions made" section. Do not relitigate settled decisions. Tell the user in one line what you're resuming.
2. **During:** Update `HANDOFF.md` at milestones and the moment you hit a blocker.
3. **Shift end:** Archive the current baton to `_relay/archive/<YYYY-MM-DD-HHMM>-<your-tool-name>.md`, then rewrite `HANDOFF.md` as a fresh snapshot: frontmatter (project, shift n+1, agent, updated, status) + sections: **Current state** (verifiable facts), **Done this shift**, **Blockers** (exact errors), **Next steps** (ordered, executable without conversation context), **Decisions made (don't relitigate)**, **Watch out**.

Rules: facts over narrative; name files/commands/errors; never delete `archive/`; no secrets in `_relay/`; commit `_relay/` to git.
