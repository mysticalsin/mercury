# 01 — Verification Status & Proof Ledger

Last updated: **26 Dec 2026** · Integration branch: **`tony/join-next`**  
Merges Opus `tony/join-next` (`b9895f6`, 536 commits) + Neon Enterprise Multi-Tenant & Security (`73ae1da`, 31 commits) + Pen-Test Hardening (`19abb37`, PR #11 `bb891db`) + E2E UX Polish (`97db91b`) + All Section-1 Open Repairs.

---

## 1. Subsystem Verification Matrix

| Subsystem | Proven on Linux (Automated + Live E2E) | Needs Codex on macOS | Needs Real Vendor / Owner |
| :--- | :--- | :--- | :--- |
| **Agently 1:1 Shell & Agents** | Lead + 15 specialists + 6 teams; persistent main/side chats; editable approval cards (`save_page`, `save_draft`, `add_note`, `add_task`, `remember`); clickable `ask_user` choice buttons; cancel/retry/redirect; right rail (`Agent`, `Files`, `Memory`, `Schedules`, `Browser`, `Computer`, `Apps`, `Skills`, `Drafts`); floating orb dock | Native Mac floating `NSPanel` dock over full-screen apps, notch hover/Option-Space, `Cmd+Shift+Space` Quick Ask on multi-display | Real cloud LLM / local Ollama model streaming check (`B13`) |
| **Canvas & Today** | Live widgets (`Needs you`, `Working now`, `Handled`, `Site health`, `Today`, `Schedules`, `Brain`, `Ask`), drag/add/remove customization persisted across reload, Today promises/decisions/schedules | Real 60 Hz vs 120 Hz visual orb check, App Nap schedule check with window closed (`A6`) | None |
| **Brain & Artifacts** | Sources (`Folders`, `Websites`, `Memory`), review queue, provenance/citations, 6 categories, Pages (`v2` versions), Search & Preview modal, folder snapshot import with `Select all` / `Select none` | Connected folder live FSEvents watcher + macOS folder picker + real QuickLook of exported `.xlsx`/`.docx`/`.pdf` (`B1`, `B2`, `B7`) | Optional semantic embedding model download (D5) |
| **Mercury Second Brain (Notes, Tasks, Graph, Meetings)** | Plain Markdown notes, Obsidian YAML frontmatter properties displayed when unlocked (redacted when locked), `.md` double-extension fix, AES-256-GCM lock/unlock excluding locked bodies & metadata from search/FTS5/MCP/graph, task extraction (`#mind/tasks`), Mind graph, Meetings CRUD & typed minutes | Real microphone + system audio (`ScreenCaptureKit` / `CoreAudio`) dual-channel recording, Whisper transcription, Touch ID confirmation (`MAC-CHECK` steps 17–23) | Whisper / diarization model downloads (D5) |
| **First-Run Setup & Marketplace** | 7-step resumable setup, `#mind/enterprise` non-interruption guard, Outlook/Salesforce/LinkedIn/Microsoft Teams app-kind specialist recommendations, all 111 marketplace apps (`App01`–`App111`) with honest availability | Native Mac permissions step (`Microphone`, `Screen Recording`, `Accessibility`, `Full Disk Access`, `Notifications`) | Real OAuth app registrations for 1-click vendor sign-in (D6) |
| **Multi-Workspace & In-Step Server Sync** | Multi-workspace strict isolation, non-blocking first sync round (`Sending, N of M` + live polling), 67.2M-round random sync fuzzer, two-person server + 10-hour unattended endurance test, password-reset form without redundant Name field | Two-computer sync + Mac app connecting to hosted server (`C1`–`C6`) + real `docker compose` restore verification | Hosted server region & budget decision (D1, D2) |
| **Enterprise Multi-Tenant Control Plane (SaaS & On-Prem)** | 19-point PlanningRoom matrix: Pooled/Bridged/Silo isolation, `TenantId`/`TenantContext` refinement types, RBAC (`owner`/`admin`/`compliance_auditor`/`member`/`viewer`), `merc_pat_` scoped API tokens (mint/revoke/one-time), Legal Holds (`BEFORE DELETE` trigger + posture badge), WORM SHA-256 audit ledger (`Verify Chain`, NDJSON/CSV SIEM export), Selective Backup/Restore, DEK Rotation (`v1 → v2`), Financial DLP (Luhn PAN, SSN, mod-97 IBAN, SWIFT/BIC), Live Air-Gap Egress Lock | Run full Enterprise suite & CLI DR against APFS macOS binary; verify `deploy/onprem/docker-compose.yml` restore commands | Phase 2 OIDC/SAML JWKS & external HSM/KMS (documented boundary) |
| **Security & Penetration Testing** | 12 AGENTS.md fail-closed invariants; 102 Opus server security findings closed; **14/14 live pen-test findings remediated** (`security_pentest.rs` 7/7); `door` 159/159 route-isolation tests; `adversarial_swarm.rs` 7/7; `architecture_boundaries.rs` 4/4 | Re-run the 3 cloud-Anthropic SSRF tests on public DNS + `crew::folders` on APFS (blocked only by Linux VM proxy DNS & overlayfs `/tmp`) | Independent external pen-test before production banking rollout |
| **Hover (Mac Screen Control)** | Library integrated (`off` by default), `/api/hover/*` auth + gate + safety blocklists (password managers, banking sites, concealed clipboard, prompt injection) tested with stand-ins | 8 open native Mac checks (`docs/rebuild/HOVER.md` rows N03, N04, N05, N06, N11, multi-step, pointer overlay, Escape twice) | None |
| **Packaging, Signing & Container** | 118 MB Distroless non-root (`UID 65532`) Docker image built and live-probed (`/healthz`, `/readyz`, `/metrics`, `audit-verify`); headless `--no-default-features` pure-Rust check passes with 0 warnings | `apps/desktop/src-tauri` Cargo tests & Clippy, `crates/macos-bridge` check, `tauri build --bundles app`, DMG notarization check | Apple Developer signing cert (D7), License file (D11), GitHub Actions budget for CI PRs `#3`–`#10` |

---

## 2. All 14 Pen-Test Findings Remediated (`19abb37` / `bb891db`)

| # | Vulnerability / Vector | Fix Location | Automated Regression Test |
|---|---|---|---|
| **#1** | IBAN DLP false-negative boundary | `crates/workspace-core/src/defense.rs` | `defense::tests`, `security_pentest` |
| **#2** | Host/Origin userinfo `@` & path-suffix bypass | `crates/local-brain-server/src/security.rs` | `security_pentest::pentest_7` |
| **#3** | Non-constant-time `Token::matches` | `crates/local-brain-server/src/crew/guard.rs` | `guard::ct_eq` unit tests |
| **#4** | NFKC fullwidth, zero-width & chat-template smuggling | `crates/workspace-core/src/defense.rs` | `defense::tests`, `adversarial_swarm` |
| **#5** | Stored XSS via inline SVG/HTML file downloads | `crates/local-brain-server/src/crew/files.rs` | `security_pentest::pentest_6` |
| **#6** | Unbounded MCP JSON-RPC batch & stdio DoS | `crates/mcp-server/src/lib.rs` | `mcp-server` 38/38 |
| **#7** | Fail-open fallback in tenant store resolution | `crates/local-brain-server/src/enterprise_admin.rs`, `crew/people.rs` | `security_pentest::pentest_2` |
| **#8** | Critical: Non-owner `door` session admin elevation | `crates/local-brain-server/src/enterprise_admin.rs` (`RequestIdentity`) | `security_pentest::pentest_3` |
| **#9** | Stale Air-Gap egress policy until restart | `enterprise_admin.rs::update_config`, `crew/web.rs::read` | `security_pentest::pentest_5` |
| **#10** | OWASP CSV formula injection (`=`, `+`, `-`, `@`) | `crates/crew-core/src/tenancy.rs::export_audit_csv` | `security_pentest::pentest_6` |
| **#11** | Loose `X-Tenant-Id` validation on launch token | `crates/local-brain-server/src/auth.rs` | `security_pentest::pentest_2` |
| **#12** | Launch vs `merc_pat_` cookie separation, `Secure` behind HTTPS proxy, `Cache-Control: no-store` | `crew/guard.rs`, `enterprise_admin.rs` | `security_pentest::pentest_1`, `pentest_2` |
| **#13** | Missing per-tenant Air-Gap check on outside agent calls | `crates/local-brain-server/src/crew/people.rs::ask_outside` | `security_pentest::pentest_5` |
| **#14** | Non-constant-time & unbounded OAuth return map | `crates/local-brain-server/src/door/returns.rs` | `door` 159/159 |

---

## 3. Section-1 Open Repairs Closed (This Milestone)

Every single user-facing fault in `_relay/plans/open-repairs/README.md` Section 1 is now **implemented and tested**:

1. **Editable agent approval cards (`save_page`, `save_draft`, `add_note`, `add_task`, `remember`)**: `crates/crew-core/src/{own_cards.rs,agent_run.rs,jobs.rs}` + `apps/desktop/src/shell/decisions.js` (non-editable/binary/MCP/secret cards remain strictly uneditable with HTTP 422).
2. **Clickable choice buttons on `ask_user` cards**: `crates/agent-engine/src/run.rs` + `crates/crew-core/src/{model_run.rs,agent_run.rs,jobs.rs}` + `apps/desktop/src/shell/decisions.js`.
3. **Non-blocking first sync round with `"Sending, N of M"` progress & live polling**: `crates/workspace-core/src/sync.rs` + `crates/local-brain-server/src/company_link/step.rs` + `apps/desktop/src/shell/in-step.js`.
4. **Setup app-kind matching (`Outlook`, `Salesforce`, `LinkedIn`, `Microsoft Teams`)**: `crates/crew-core/data/apps.tsv` + `docs/rebuild/PARITY.md` (`App111`) + `crates/crew-core/src/catalog.rs` + `apps/desktop/src/shell/first-run.js`.
5. **All 4 smaller Section-1 polish items**:
   - Browser folder snapshot import `"Select all"` / `"Select none"` (`apps/desktop/src/shell/add-knowledge.js`).
   - `.md.md` double-extension prevention (`crates/workspace-core/src/places.rs::note_stem`).
   - Password-reset page no longer asks for `"Your name"` (`apps/desktop/src/shell/join.js`).
   - Unlocked Obsidian YAML frontmatter properties rendered in Notes Studio and strictly cleared when locked (`crates/workspace-core/src/{format.rs,vault/parsing.rs,vault/notes.rs,lock.rs}`, `apps/desktop/src/mercury/views/NotesStudio.tsx`).
