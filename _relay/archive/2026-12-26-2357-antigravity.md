---
project: mercury
shift: 13
agent: Antigravity (Neon)
updated: 2026-12-26T23:19:00Z
status: merged-pentested-e2e-verified-ready-for-mac-and-main-review
---

# HANDOFF: Mercury

**From:** Antigravity (Neon) · **When:** 26 Dec 2026, 23:19 UTC · **Shift 13** (previous baton archived at `_relay/archive/2026-12-26-2315-antigravity.md`)

## Current state (verifiable facts)

- **Branch:** `tony/join-next` (synced with `origin/tony/join-next`; `main` untouched per AGENTS.md Rule 1 — owner merges).
- **Merged PR #11:** `https://github.com/mysticalsin/mercury/pull/11` merged `neon/opus-enterprise-merge` (`19abb37`, built on 2-parent merge `a5a6145` uniting Opus `b9895f6` and Neon Wave 1–9 `73ae1da`) into `tony/join-next` via merge commit `bb891dba52833d1911c4c756a370016f8aa7fd95`.
- **Follow-up E2E polish commit on `tony/join-next`:** fixes two UX rough edges caught during live 7-pillar Browser E2E plus regression test and Shift 13 handoff:
  - `apps/desktop/src/shell/first-run.js`: suppresses auto-opening the personal `"About you"` first-run modal while on `#mind/enterprise` (checking both shell state and `location.hash` against async `hashchange` transitions), so provisioning a new tenant never occludes Enterprise Governance tabs.
  - `apps/desktop/src/mercury/views/EnterpriseGatewayView.tsx` & `apps/desktop/src/mercury/views/EnterpriseTenantControlPlane.tsx`: added `minWidth: 0` and concise placeholders on Legal Hold and API Token label inputs to eliminate clipping at 1280px viewports.
  - `apps/desktop/src/test/first-run.test.ts`: added regression test covering both immediate post-`navigate("mind/enterprise")` and post-`applyRoute()` states.
- **Verified checks on `tony/join-next`:**
  - `cargo build --offline -j 4 -p local-brain-server --bin local-brain`: **PASS** (0 crate warnings).
  - `cargo check --offline -j 4 -p local-brain-server --no-default-features --bin local-brain`: **PASS** (0 warnings).
  - `cargo clippy --offline -j 4 --no-deps -p guard -p workspace-core -p crew-core -p mcp-server -p local-brain-server --all-targets -- -D warnings -A clippy::chunks-exact-to-as-chunks -A clippy::some-filter`: **PASS** (0 warnings).
  - `local-brain-server --test security_pentest`: **7/7 PASS** (all 14 pen-test findings verified remediated).
  - `local-brain-server --test saas_live_isolation`: **1/1 PASS**.
  - `local-brain-server --test adversarial_swarm`: **7/7 PASS**.
  - `local-brain-server --test architecture_boundaries`: **4/4 PASS**.
  - `local-brain-server --test door`: **159/159 PASS** (full 332-route + 100+ action `isolation::nobody_reaches_what_is_somebody_elses`).
  - `local-brain-server --test all -- rules`: **8/8 PASS**; `hostile_files`/`reading_limits`/`meeting_notes`: **18/18 PASS**.
  - `local-brain-server --lib`: **205/206 PASS** (1 env-only failure: VM DNS resolves `api.anthropic.com` to RFC1918 `192.168.0.6`, rightly blocked by SSRF guard).
  - `local-brain-server --test crew`: **181/182 PASS** (1 env-only failure: Linux overlayfs `/tmp` `st_dev` quirk in `folders::the_listing_shows_only_a_configured_folder_to_its_own_identity`).
  - `crew-core --features sim --lib --test deterministic_sim --test sql_query_plans`: **96/96 PASS**.
  - `guard`: **36/36 PASS**; `mcp-server`: **38/38 PASS**; `workspace-core --lib` (`ulimit -n 4096`): **192/192 PASS**.
  - `apps/desktop`: `pnpm typecheck` **PASS**, `pnpm test` **101/101 files, 957/957 tests PASS**, `pnpm build` **PASS** (7.23s).
  - CLI DR E2E (`init`, `doctor`, `audit-verify`, `tenant-backup`, `tenant-restore`, `audit-export --format csv`): **PASS** (verified hash-chained rows `#1 tenant.snapshot.export` -> `#2 tenant.snapshot.restore`).
  - Distroless Docker (`mercury-enterprise:merged`, **118 MB**, `UID 65532`): live `/healthz`, `/readyz`, `/metrics`, `audit-verify`, redacted JSON logs **PASS** (cleaned up after verification).
  - Live 7-Pillar Interactive Browser E2E on `bb891db` (`http://127.0.0.1:47291/`): **7/7 PILLARS PASS**, 0 Mercury app console errors, 0 page errors, 0 HTTP 5xx:
    1. Launch `?k=` redirect stripped cleanly + initial workspace `"Mercury E2E HQ"` + posture badge (`Local · Air-Gapped · local · Audit ✓`).
    2. Agents shell (`Mercury / Chief of staff`, prompt composer), right-rail tabs (`Agent`, `Files`, `Memory`), and floating right-edge orb dock open/close sharing state.
    3. Canvas layout customization (`+Sources`, `-Site health`) persisted across `page.reload()`.
    4. Brain (`Sources`, `What it knows`, `Agents`) and Artifacts Page creation (`"Q4 Compliance Memo"`, `v2`), search, and preview modal.
    5. Mercury Second Brain: note `"Vault E2E Secret"` with `[[Mercury E2E HQ]]`, `OMEGA-9942`, and checkbox task extracted to `#mind/tasks`; AES-256-GCM lock hides body from note filter and `⌘K` search; unlock restores body; `#mind/graph` and `#mind/meetings` render cleanly.
    6. Multi-Workspace isolation (`"Isolated Desk B"` sees zero artifacts from `"Mercury E2E HQ"`) plus `#marketplace` (`6` teams, `15` agents) and `#settings`.
    7. Enterprise Governance full lifecycle (`tnt_zurich-e2e` Bridged onboard -> Air-Gap + `3650` day retention policy save -> `compliance_auditor` RBAC grant + `merc_pat_` token mint & revoke -> Legal Hold `"FINMA Audit 2026"` place (`1 Hold`) & release (`Audit ✓`) -> selective backup snapshot + DEK key rotation `v1 -> v2` + `Verify Chain` (`10 events`, `Seq #10`) -> hard `page.reload()` confirmed all state persisted).
- **Environment cleanliness:** zero running `local-brain` daemons, zero temporary `/tmp/mercury-final-e2e.*` directories, `scripts/pre-push` installed in `.git/hooks/pre-push`.

## Done this shift

1. Completed full 7-pillar live interactive Browser E2E verification against merged `tony/join-next` (`bb891db`), confirming every core Agently + Mercury + Enterprise Multi-Tenant workflow end to end with zero app errors.
2. Remediated both subtle UX defects found during the E2E (personal `"About you"` setup dialog occluding `#mind/enterprise` during new-tenant onboarding, and input placeholder clipping at 1280px in Legal Hold and API Token forms) and added a regression test in `apps/desktop/src/test/first-run.test.ts`.
3. Re-verified `pnpm --dir apps/desktop typecheck`, full `pnpm --dir apps/desktop test` (**101/101 files, 957/957 tests PASS**), and `pnpm --dir apps/desktop build`, archived Shift 12 handoff, and cleaned up all temporary servers and `/tmp` artifacts.

## Blockers

- None in code. Environment-only items remaining outside this Linux VM:
  - VM proxy DNS resolves `api.anthropic.com -> 192.168.0.6` (RFC1918), rightly blocked by the SSRF guard on the 3 cloud-Anthropic unit tests.
  - Linux overlayfs `/tmp` `st_dev` quirk affects `crew::folders::the_listing_shows_only_a_configured_folder_to_its_own_identity`.
  - macOS-only Tauri bundle (`apps/desktop/src-tauri`, `crates/macos-bridge`, `scripts/mac-try.sh`) requires macOS hardware.

## Next steps (for owner / Mac shift)

1. On macOS (public DNS + APFS), pull `tony/join-next` and run:
   - `cargo build -p local-brain-server --bin local-brain && cargo test --workspace`
   - `cargo clippy --manifest-path apps/desktop/src-tauri/Cargo.toml -- -D warnings`
   - `TZ=Pacific/Kiritimati` / `TZ=Pacific/Pago_Pago` schedule sanity & `scripts/mac-try.sh` / `tauri build --bundles app`.
2. When satisfied with the Mac check, open/merge `tony/join-next` into `main` (owner merges `main`).
3. Open owner decisions carried forward: D1/D2 server deployment location & model limits, `rusqlite` 0.39.0 upgrade approval, Apple signing certificate, and GitHub Actions runner/budget approval for CI PRs `#3`–`#10`.

## Decisions made (don't relitigate)

- Carry forward all Shift 11 & Shift 12 decisions: passwords in personal notes remain local-only and are scrubbed on every outbound path; restored servers keep schedules/automations resting until resumed; Opus's `door/rules.rs` route table, zero `config.user` in `crew-core`/`local-brain-server`, and `#![forbid(unsafe_code)]` across core crates remain mandatory.
- The personal first-run setup dialog (`first-run.js`) must never auto-open over `#mind/enterprise` so Enterprise tenant provisioning stays uninterrupted.

## Watch out

- On Linux hosts with soft `ulimit -n 1024`, run large parallel Rust test suites (`--test door`, `-p workspace-core`) with `ulimit -n 4096`.
- Never run `pkill -f` with patterns matching the current shell command; use `pkill -x <binary>`.
- Always run `cargo build -p local-brain-server --bin local-brain` before running tests that invoke the subprocess file reader.
