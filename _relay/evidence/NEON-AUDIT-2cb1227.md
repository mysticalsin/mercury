# Relay Execution, Agently 0.1.65 Parity & Mercury 0.2.0 Verification Report (`2cb1227` -> `neon/relay-exec`)

> **Correction, 29 Dec 2026.** This report describes the side branch `neon/relay-exec`, not `main`. Merge `a5a6145d` (26 Dec 2026) kept the other side and dropped most of the work below, so nothing here proves what `main` contains. The table that follows says what is true on `main` (`f3caa539`) and what branch `restore/agently-0.1.65` brings back. The original text is kept unchanged underneath as a record.

## What `main` has, and what the restore brings back

| Feature claimed below | On `main` f3caa539 | After `restore/agently-0.1.65` |
| --- | --- | --- |
| Websites, monitoring, browsing, imports | `main` has its own implementation | Unchanged |
| Command safety and `alwaysAllow` rules | Absent. `main` has fingerprinted allowances in `computer/allow.rs`; commands are off in what ships | `command_safety.rs` restored as a library. Rules can be added only where commands are on, run nothing by themselves, and have no settings screen |
| Taint tracking | Absent. `main` has `readOutside`, `outsideWords` and `computer::outside` | `mark_tainted` and `thread_tainted` restored. The mark lasts for the chat; it is not cleared on the next user turn |
| One-press Just do it, "On it", `failureDetail` | Absent | Restored. Just do it is limited to plain local saves in an owned private chat |
| Sticky model | Present, as a member setting | `main`'s version kept, test restored |
| 64 KiB tool output | Absent (50,000 and 12,000 characters) | Restored at 65,536 characters |
| Grok Build and Antigravity CLI adapters | Absent | Not restored: the adapters relied on commands such as `auth status` and `--no-tools` that those programs do not offer |
| `/api/models/providers` | Absent. `main` uses `/api/model-setup` | Not restored: a second write path would bypass `main`'s model setup |
| Command secrets vault | Absent. `main` has Settings, Secrets | Not restored: nothing outside its tests used a stored value |
| 20 languages and RTL | Absent | Restored for main navigation and Settings names, English by default, with `main`'s Undo |
| Liquid Glass and Rain logo | `main` has its own Rain mark and translucent window | `main`'s look kept |
| Cortex brain and grouped sidebar | `main` keeps its own Living brain and navigation | `main`'s version kept |
| Today, Recall, Drop Orb, Writing style, temporary shares, spoken answers | Absent | Restored as tabs in the existing places. Shares are desktop only; speech uses local voices only |
| Transcript import | Present in `transcript.rs` | `main`'s version kept |
| Tidy folders and vault split | `main` has `tidy.rs` and its own `vault/` layout | `main`'s version kept |

The test counts in section 3 belong to that side branch only.

---

- **Base commit:** `origin/tony/mercury-finish` (`2cb1227`, "Update the handoff after the first push")
- **Execution branch (isolated local Linux VM):** `neon/relay-exec` (local commits only — no push, no merge, no reset, no rebase, no deploy; `_relay/HANDOFF.md` untouched while Claude Code session holds `status: in-progress`; `claude/vibrant-rubin-t84tr2` `365aab8` untouched)
- **Environment:** Remote Ubuntu 24.04 Linux devbox, Rust 1.100, Node 22 / pnpm.
- **Agently Reference Audited:** Official Agently changelog & release notes up through **`0.1.65` (Dec 20, 2026)** (`0.1.61`–`0.1.65` features inventoried via live web inspection of `agently.dev/changelog` and `agently.dev`; native macOS `.dmg`/`.app` binary cannot execute on Linux).

---

## 1. Complete Commit Series on `neon/relay-exec` (above `2cb1227`)
1. `9f8416e` — `feat(workspace-core): add standalone Tidy Folders path engine (places.rs)`
2. `cf8a00f` — `fix(security,folders): enforce no_proxy in SSRF client, fix overlayfs scan, sweep stale .part files, and refresh todo version`
3. `e2c5262` — `chore(clippy): resolve Rust 1.100 workspace Clippy lints on Linux and macOS`
4. `816b023` — `docs(relay): record 2cb1227 audit, verification counts, and conflict-free Step 3/4 progress`
5. `930ef76` — `security: resolve all 6 Step 2 secret, broker, config, and remote-address items`
6. `e002b4a` — `feat(vault): wire Tidy Folders end-to-end across vault, HTTP, UI, and tests`
7. `646a66b` — `refactor(workspace-core): split vault.rs into note, folder, parse, and test modules`
8. `3be4a80` — `docs(relay): update NEON-AUDIT-2cb1227 with final Step 2-4, vault split, and full gate results`
9. `5203a06` — `feat(web): implement site_policy, sites, updates, browsing, imports, and HTTP routes; remove links.rs`
10. `e6a3460` — `feat(crew): add Agently 0.1.61-0.1.65 command safety, taint reset, just_do_it, sticky model, ack, and 64 KiB MCP outputs`
11. `5e7a928` — `feat(models,vault): add Grok Build & Antigravity CLI, live /api/models/providers UI, and encrypted Command Secrets Vault`
12. `82bc355` — `feat(ui): add 20-language RTL localization, Liquid Glass dark chrome, and authentic Rain logo branding`
13. `1dc794b` — `feat(mercury): integrate 0.2.0 Cortex Brain, Today, Recall, Drop Orb, Writing Style, G-Listen, G-Share, and H-Speak`
14. *(final polish & report commit)* — DropOrb clearance in MeetingsView + this final verification report.

---

## 2. Agently `0.1.65` + Mercury `0.2.0` Feature & Evidence Matrix

| Area / Feature | Reference Provenance | Mercury Implementation | Automated & Live Verification |
| --- | --- | --- | --- |
| **Websites, Monitoring, Browsing & Imports** (`site_policy`, `sites`, `updates`, `browsing`, `imports`) | Opus `FINISH-PLAN` + Agently Sites/Browser | `crates/crew-core/src/{site_policy.rs,sites.rs,updates.rs,browsing.rs,imports.rs}`, `crates/local-brain-server/src/crew/web.rs` (`WebMonitor`), deleted legacy `links.rs`, `apps/desktop/src/shell/websites.js` | `crew-core --lib` 33/33, `local-brain-server --test crew` 51/51 (incl. 3 new E2E web tests) |
| **Safe Read-Only Shell & `alwaysAllow` Rules** | Agently `0.1.61`–`0.1.65` | `crates/crew-core/src/command_safety.rs` (rejects `git`, redirects, substitutions, `..` traversal, `env`/`printenv`, sensitive paths `.ssh`/`.aws`/`.env`/`Keychains`/etc.), `extract_project_script`, `always_allow.add`/`remove`, Privacy settings UI | `crew-core --lib` + `decisions` 12/12 + live browser verified Privacy UI |
| **Untrusted-Content Taint Tracking** | Agently `0.1.63`–`0.1.65` | `command_safety::{mark_tainted,thread_tainted}` wired across `browsing.rs`, `agent_tools.rs`, `local_tools.rs`, `runner.rs` (forces confirmation after untrusted web/tool data; cleared on user turn) | `crew-core` + `decisions` tests PASS |
| **One-Press `"Just do it"`, Immediate Ack, & `failureDetail`** | Agently `0.1.64`–`0.1.65` | `crates/crew-core/src/jobs.rs` (`choice: "just_do_it"` scoped strictly to owned private standard approvals, refused in rooms/destructive tools/email/folder targets; immediate `"On it"` ack; `failureDetail` persisted after `ROLLBACK TO phase`) | `decisions` 12/12 PASS |
| **Sticky Model Selection & 64 KiB MCP/Tool Outputs** | Agently `0.1.64`–`0.1.65` | `personal.lastModel` saved on `thread.change` & prefilled on `thread.new`; `Limits::result` & MCP reply cap raised to `65_536` chars | `models` 14/14 + `tools` 22/22 PASS |
| **Grok Build & Antigravity CLI Adapters** | Agently `0.1.63`–`0.1.65` | `crates/agent-engine/src/{cli.rs,registry.rs}` (`Program::GrokBuild`, `Program::AntigravityCli`, `GROK_HOME`/`ANTIGRAVITY_HOME`, streaming/auth/own-tool-kill) + `/api/models/providers*` + `Settings -> Plans and keys` (honest `"Usage not available yet"`) | `agent-engine --lib` 17/17 + `models_providers_and_command_secrets_vault_seal_and_never_leak_values` + live browser verified |
| **Encrypted Command Secrets Vault** | Agently `0.1.65` | `crates/local-brain-server/src/command_vault.rs` (`guard::secrets::seal_purpose`, `0600` atomic write-sync-rename, names-only listing, `scrub_command_secrets`), `/api/vault/command-secrets*`, `Settings -> Vault` | Unit & HTTP integration tests + live browser create/verify-masked/delete PASS |
| **20-Language Localization + RTL + Undo Toasts** | Agently `0.1.63`–`0.1.64` | `crates/crew-core/src/settings.rs` (`LANGUAGES`), `apps/desktop/src/shell/{i18n.js,settings.js,shell.js,ui.js}` (20 languages + Automatic, instant `<html lang dir="rtl|ltr">` for Arabic/Hebrew, `⌘K` searchable, actionable Undo toast) | `i18n.test.ts` + live browser Arabic RTL <-> LTR toggle PASS |
| **Liquid Glass Dark Chrome & Authentic Rain Logo** | Agently `0.1.64` + Rain Brand (`image.png`) | `apps/desktop/src/shell/{icons.js,shell.css,style.css}` (authentic `#16232A` squircle + 3 `#C7DF4E` bars + `#FF9A62` coral dot; translucent dark chrome with `prefers-reduced-transparency` & Light fallback; silver animated Mercury orb) | `contrast.test.ts` PASS + live browser visual verification PASS |
| **Mercury 0.2.0 Cortex Brain & Grouped Mind Sidebar** | User reference `image.png` + `365aab8` | `NeuralBrainCanvas.tsx`, `BrainStudioView.tsx` (nullable `health.score` preserved), `shell.js` (`mindViews`), `mind.js` (grouped sidebar + legacy aliases + Whisper `speechSetup` preserved), `mind.css`, `rain.css` | `shell.test.ts` 16/16 + `mercury.test.tsx` 47/47 + live browser screenshot matched `image.png` |
| **Mercury 0.2.0 Today, Recall, Drop Orb (`G-Orb`), Writing Style (`G-Style`), Transcript Review (`G-Listen`), Scoped Note Shares (`G-Share`), Spoken Answers (`H-Speak`)** | `365aab8` Field Guide + Opus `2cb1227` | `crates/workspace-core/src/{style.rs,meetings.rs}`, `crates/local-brain-server/src/{share.rs,vault_routes.rs}`, `TodayView.tsx`, `RecallView.tsx`, `WritingStyleView.tsx`, `DropOrb.tsx`, `speech.ts`, `MeetingsView.tsx` (preserving Whisper `listen` + `onSetupSpeech` + honest `durationMinutes`), `ConnectionsView.tsx`, `MindHomeView.tsx`, `NotesStudio.tsx` (preserving optimistic `version` + attachment lightbox) | `workspace-core --lib` 130/130, `local-brain-server --test field_guide` 1/1, `field_guide.test.tsx` 5/5, live browser verified every screen |
| **Step 2 Security Hardening & Step 3 Tidy Folders** | Opus `FINISH-PLAN` | `places.rs`, `vault/` 5-module split, `BOUND_V2` origin-bound secret sealing, `.no_proxy()` SSRF client, unapproved OAuth broker guard, machine-local remote address approval, MCP path-token sealing, overlayfs + `.part` sweep | `tidy_folders` + `guard` + `local-brain-server` + `mercury.test.tsx` PASS |

---

## 3. Final Verification Gate Results (`neon/relay-exec`)

| Command | Result |
| --- | --- |
| `JOBS=4 PAR=4 python3 _relay/tools/fast.py --workspace` | **1,218 passed**, 3 failed (pre-existing sandbox DNS `api.anthropic.com -> 192.168.0.6` only), 20 ignored (55 binaries, 240s) |
| `cargo clippy --offline -j 4 --workspace --all-targets -- -D warnings` | **PASS** (0 warnings, 0 errors across all workspace crates & test targets) |
| `cargo build --offline -j 4 -p local-brain-server --bin local-brain` | **PASS** |
| `cd apps/desktop && ./node_modules/.bin/tsc --noEmit` | **PASS** (0 errors) |
| `cd apps/desktop && ./node_modules/.bin/vitest run` | **12/12 test files, 119/119 tests passed** |
| `cd apps/desktop && ./node_modules/.bin/vite build` | **PASS** |
| **Live Browser E2E Verification (`local-brain serve` on `127.0.0.1:47211`)** | **PASS** — 0 console errors, 0 failed network requests across Workspace creation, Rain logo, Liquid Glass chrome, Agents/Canvas/Brain/Artifacts/Marketplace, Settings (`Appearance` 20-language Arabic RTL toggle, `Plans and keys` live providers + honest usage copy, `Vault` save/mask/delete secret, `Privacy` always-allowed rules), Mercury Mind grouped sidebar (`Today`, `Mercury Brain` 3D Cortex + `Studio visit` inspector, `Recall` sliders, `Writing Style` voice fingerprint, `Connections` `G-Share`, `Meetings` `G-Listen`, `DropOrb`). Screenshot evidence: `final_step_124.png`. Minor Meetings `Drop` button overlap caught during live walkthrough and fixed via `.mind .meetings-split > section { padding-bottom: 72px; }`. |

### Sandbox-DNS Failures (Environment-Only, Identical to Baseline `2cb1227`)
This remote Linux VM resolves `api.anthropic.com` to RFC1918 `192.168.0.6`, which `guard::net::validate_outbound_url_ssrf` intentionally blocks (fail-closed):
- `crates/agent-engine/tests/engine/registry.rs` — `registry::on_device_only_refuses_every_remote_provider`
- `crates/local-brain-server/tests/models.rs` — `a_remote_model_is_refused_in_on_device_only_mode_and_its_key_is_sealed`
- `crates/local-brain-server/src/agent.rs` — `agent::tests::agent_creates_notes_parses_reminders_quarantines_injections_and_enforces_local_lock`

---

## 4. Honest Platform, Unverified & Approval-Gated Boundaries
- **macOS Native App & Hardware Features (not runnable on Linux VM):**
  - Tauri v2 macOS `.app` / `.dmg` bundle (`pnpm --dir apps/desktop tauri build`), `apps/desktop/src-tauri` Cargo tests/Clippy, `/Applications/Mercury.app` install, and `_relay/plans/LIVE-TEST-PLAN.md` must be verified on macOS.
  - Native macOS APIs (`ScreenCaptureKit` / CoreAudio dual-channel capture, `LAContext` Touch ID, `NSPanel` floating notch/dock across multiple macOS displays, macOS Keychain live daemon, Apple Intelligence / Foundation Models on macOS 26+ Apple Silicon; Apple Private Cloud Compute has no direct third-party developer API).
  - Native Agently macOS `.app` binary execution (Agently `0.1.65` parity was verified from official Agently docs/changelogs, prior reference captures, and Mercury's live build, not by executing the macOS binary inside Linux).
- **Speech Model Download (6 ignored tests):** Require downloading `ggml-tiny.en.bin` (78 MB), which remains intentionally not downloaded without explicit user approval.
- **Mac-Local Worktrees & Ship Gate:** Local Mac worktrees (`target/swarm/*`) are not on GitHub; `_relay/HANDOFF.md` was left untouched for the active Claude Code session; no `git push`, merge, PR, or deploy was performed.
