---
project: mercury
shift: 12
agent: Antigravity (Neon)
updated: 2026-12-26T12:05:00Z
status: merged-and-pentested-ready-for-owner-review
---

# HANDOFF: Mercury

**From:** Antigravity (Neon) · **When:** 26 Dec 2026, 12:05 UTC · **Shift 12** (previous baton archived at `_relay/archive/2026-12-26-1205-antigravity.md`)

## Current state (verifiable facts)

- **Branch:** `neon/opus-enterprise-merge` (local; NOT pushed, NOT merged to `main`; `origin/tony/join-next` untouched at `b9895f6`; `neon/relay-exec` untouched at `73ae1da`; PRs `#3`–`#10` untouched).
- **2-parent merge commit:** `a5a6145` (`parents: b9895f6 73ae1da`), verified by `git merge-base --is-ancestor origin/tony/join-next HEAD` and `git merge-base --is-ancestor neon/relay-exec HEAD`.
- **Follow-up security commit:** immediately on top of `a5a6145` on `neon/opus-enterprise-merge`, containing pen-test fixes `#7`–`#14` and the permanent 7-vector live pen-test suite `crates/local-brain-server/tests/security_pentest.rs`.
- **Verified checks on this branch:**
  - `cargo build --offline -j 4 -p local-brain-server --bin local-brain`: **PASS** (0 crate warnings).
  - `cargo check --offline -j 4 -p local-brain-server --no-default-features --bin local-brain`: **PASS** (0 warnings).
  - `cargo clippy --offline -j 4 --no-deps -p guard -p workspace-core -p crew-core -p mcp-server -p local-brain-server --all-targets -- -D warnings -A clippy::chunks-exact-to-as-chunks -A clippy::some-filter`: **PASS** (0 warnings).
  - `local-brain-server --test security_pentest`: **7/7 PASS** (JWT forgery/key-confusion/exp/nbf/iss/kid, `X-Tenant-Id` injection & `merc_pat_` cookie isolation, `door` non-owner escalation block, RBAC + Legal Hold, live Air-Gap toggle without restart, SVG/HTML stored XSS + CSV formula neutralization, DNS rebinding/CSRF/chunked/idempotency/lockout/WORM tamper).
  - `local-brain-server --test saas_live_isolation`: **1/1 PASS**.
  - `local-brain-server --test adversarial_swarm`: **7/7 PASS**.
  - `local-brain-server --test architecture_boundaries`: **4/4 PASS**.
  - `local-brain-server --test door`: **159/159 PASS** (including full 332-route + 100+ action `isolation::nobody_reaches_what_is_somebody_elses`).
  - `local-brain-server --test all -- rules`: **8/8 PASS**; `hostile_files`/`reading_limits`/`meeting_notes`: **18/18 PASS**.
  - `local-brain-server --lib`: **205/206 PASS** (1 env-only failure: VM DNS resolves `api.anthropic.com` to RFC1918 `192.168.0.6`, which SSRF guard rightly blocks).
  - `local-brain-server --test crew`: **181/182 PASS** (1 env-only failure: Linux overlayfs `/tmp` `st_dev` quirk in `folders::the_listing_shows_only_a_configured_folder_to_its_own_identity`).
  - `crew-core --features sim --lib --test deterministic_sim --test sql_query_plans`: **96/96 PASS** (93 lib + 2 sim + 1 SQL plan).
  - `guard`: **36/36 PASS** (28 lib + 8 floor).
  - `mcp-server`: **38/38 PASS**.
  - `workspace-core --lib` (`ulimit -n 4096`): **192/192 PASS**.
  - `apps/desktop`: `pnpm typecheck` **PASS**, `pnpm test` **101/101 files, 956/956 tests PASS**, `pnpm build` **PASS** (9.12s).
  - CLI DR commands (`audit-verify`, `audit-export --format csv`, `tenant-backup`, `tenant-restore`): **PASS**.
  - Distroless Docker (`DOCKER_BUILDKIT=1 docker build -t mercury-enterprise:merged .`): **118 MB** non-root (`UID 65532`) image built cleanly; live container verified `/healthz`, `/readyz`, `/metrics`, `audit-verify`, JSON logs without launch token; container & image cleaned up.
  - Live Browser E2E on merged `local-brain serve` (`127.0.0.1:47288`): **PASS**, 0 console errors, 0 page errors, 0 5xx; verified `?k=` redirect, Opus shell/Canvas/Brain/Artifacts/Notes/Settings, persistent posture badge, live Bridged tenant onboarding, Legal Hold place/release, and WORM audit persistence across reload.

## Done this shift

1. Completed clean 2-parent Git merge `a5a6145` uniting Opus `origin/tony/join-next` (`b9895f6`, 536 commits) with Neon Wave 1–9 Enterprise Multi-Tenant (`neon/relay-exec`, `73ae1da`, 31 commits).
2. Fixed workspace quota enforcement in `crates/crew-core/src/workspaces.rs::create_workspace_for_tenant`, lead-agent init in `crates/crew-core/src/tenant_pool.rs::ensure_bridged_workspace`, Cargo `build-dir` sibling `local-brain` discovery in `crates/workspace-core/src/reading/mod.rs`, `TenantStorePool` `tnt_local`/cached fast-path, and `Dockerfile` `join.html`/`sign-in.html`/`docs/` inputs.
3. Completed full white-box + live-endpoint penetration test of the merged codebase and remediated **14 findings**:
   - `#1` IBAN DLP boundary fix (`workspace-core/src/defense.rs`)
   - `#2` Host/Origin userinfo & path-suffix bypass (`local-brain-server/src/security.rs`)
   - `#3` Constant-time `Token::matches` via `guard::ct_eq` (`local-brain-server/src/crew/guard.rs`)
   - `#4` NFKC fullwidth, zero-width word splitting, chat-template smuggling, `IBAN:`/`SSN:` boundaries (`workspace-core/src/defense.rs`)
   - `#5` Stored XSS SVG/HTML inline download prevention (`local-brain-server/src/crew/files.rs`)
   - `#6` MCP batch cap aligned to `limit::PER_MINUTE` (120) + 128 KiB bounded stdio reader (`mcp-server/src/lib.rs`)
   - `#7` Fail-closed `store_for_tenant` in `backup_tenant`/`restore_tenant`/`rotate_key`/`tenant_usage`/`storage_usage` (`enterprise_admin.rs`, `crew/people.rs`)
   - `#8` Fail-closed `FromRequestParts` `RequestIdentity` inspecting `door::Visit` owner flag so non-owner door sessions never elevate to platform admin (`enterprise_admin.rs`)
   - `#9` Live Air-Gap/egress policy sync in `update_config` + per-tenant egress check in `crew/web.rs::read` (`enterprise_admin.rs`, `crew/web.rs`)
   - `#10` OWASP CSV Formula Injection neutralization in `export_audit_csv` (`crew-core/src/tenancy.rs`)
   - `#11` Fail-closed `TenantId::parse` on launch-token `X-Tenant-Id` (`local-brain-server/src/auth.rs`)
   - `#12` Strict separation of `Entered::Launch` vs `Entered::Principal` + `Secure` cookie flag behind HTTPS proxies + `Cache-Control: no-store` on token minting & audit exports (`crew/guard.rs`, `enterprise_admin.rs`)
   - `#13` Per-tenant Air-Gap/egress check + `request_actor()` in `crew/people.rs::ask_outside`
   - `#14` Constant-time `guard::ct_eq` + 1024-entry DoS cap in `door/returns.rs`
4. Added permanent live defensive pen-test suite `crates/local-brain-server/tests/security_pentest.rs` (7 tests, all passing).

## Blockers

- None in code. Three Linux sandbox environment limitations (not code defects):
  - VM DNS resolves `api.anthropic.com` -> `192.168.0.6` (RFC1918), so the 3 tests calling real `api.anthropic.com` (`agent::tests::agent_creates_notes...`, `call_help::with_on_device_only...`, `models::a_remote_model_is_refused...`) are rightly blocked by the SSRF guard on this VM.
  - Linux overlayfs `/tmp` returns different `st_dev` for files vs directories (`crew/folders::the_listing_shows_only_a_configured_folder_to_its_own_identity`).
  - macOS-only Tauri bundle (`apps/desktop/src-tauri`, `macos-bridge`, `scripts/mac-try.sh`) must be run on macOS hardware.

## Next steps (for owner / Mac shift)

1. Review `neon/opus-enterprise-merge` (`git log --oneline -n 5` and `git diff origin/tony/join-next..HEAD --stat`) and, when approved, push `neon/opus-enterprise-merge` to GitHub `mysticalsin/mercury` (never Azure; owner merges to `main`).
2. On macOS with public DNS and ext4/APFS disk, run the full verification suite including `apps/desktop/src-tauri` Clippy/tests, `call_help`, `models`, `crew::folders`, `TZ=Pacific/Kiritimati`, `TZ=Pacific/Pago_Pago`, and `tauri build --bundles app`.
3. Owner decisions still open from Shift 11: D1/D2 server location & model limits, `rusqlite` 0.39.0 upgrade approval (SQLite 3.51.3 WAL-reset fix), Apple signing cert, and GitHub Actions runner/budget approval for PRs `#3`–`#10`.

## Decisions made (don't relitigate)

- Carry forward all Shift 11 decisions: passwords in personal notes remain saved locally and are scrubbed on every outbound path; restored servers rest schedules/automations until explicitly resumed.
- Keep Opus's `door/rules.rs` single-table route discipline (`every_route_of_the_server_has_a_rule`), zero `config.user` in `crew-core`/`local-brain-server` (`hosts.rs`), and `#![forbid(unsafe_code)]` across core crates (only `workspace-core/src/reading/memory.rs` audited allocator).
- Enterprise Governance & Multi-Tenant Control Plane integrates directly into `EnterpriseGatewayView` and the shell footer posture badge (`[data-testid="shell-posture-badge"]`), sharing the same authoritative backend state and `X-Tenant-Id` header.

## Watch out

- On Linux hosts with default soft `ulimit -n 1024`, run large parallel Rust suites (`--test door`, `-p workspace-core`) with `ulimit -n 4096` and bounded `--test-threads`.
- Never run `pkill -f` with patterns matching the current shell command; use `pkill -x <binary>`.
- Always run `cargo build -p local-brain-server --bin local-brain` before running tests that read PDF/Office/ZIP files via the subprocess reader.
