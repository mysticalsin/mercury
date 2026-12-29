# Mercury Verification & Codex Sign-Off Pack

This folder is the single, clean handoff and verification kit for **Codex** (and the repository owner) to test everything remaining on macOS hardware, verify every automated and live gate, and sign off Mercury (`tony/join-next`) for release and `main` merge.

> **Branch:** `tony/join-next` (never push to Azure; never merge `main` yourself — the owner merges `main`).  
> **Live relay baton:** [`_relay/HANDOFF.md`](../../_relay/HANDOFF.md) (always read first at shift start and archive/update at shift end).

---

## Folder Map

| File | Purpose | Who Uses It |
| :--- | :--- | :--- |
| [`01-STATUS-AND-PROOF-LEDGER.md`](01-STATUS-AND-PROOF-LEDGER.md) | Complete verified-vs-remaining matrix across Agently parity, Mercury Second Brain, Meetings/Voice, Enterprise Multi-Tenant SaaS/On-Prem, Security (14 pen-test fixes), and Container/DR | Codex & Owner |
| [`02-CODEX-MAC-TEST-RUNBOOK.md`](02-CODEX-MAC-TEST-RUNBOOK.md) | Ordered, executable Mac verification runbook (Phase 0 automated workspace & Tauri gates -> Phase 5 live native Mac, Hover, MCP, Ollama & Docker restore checks) | Codex on macOS |
| [`03-REMAINING-ITEMS-AND-GAPS.md`](03-REMAINING-ITEMS-AND-GAPS.md) | Honest register of every remaining non-blocking edge case, intentional scope boundary, and unverified external dependency (Section 1 user-facing faults = **0 open**) | Codex & Owner |
| [`04-OWNER-APPROVALS-AND-RELEASE-GATE.md`](04-OWNER-APPROVALS-AND-RELEASE-GATE.md) | Pending owner decisions (D1/D2/D5/D6/D7/D11, `rusqlite 0.39.0`, CI PRs `#3`–`#10`, Apple signing cert) and final `tony/join-next → main` merge gate | Owner |
| [`05-SIGN-OFF-REPORT-TEMPLATE.md`](05-SIGN-OFF-REPORT-TEMPLATE.md) | Structured PASS / FAIL / BLOCKED evidence sheet for Codex to record Mac run results and defect fixes | Codex on macOS |

---

## Codex 60-Second Quickstart (on macOS)

1. **Sync the integration branch cleanly:**
   ```bash
   git fetch origin +refs/heads/tony/join-next:refs/remotes/origin/tony/join-next
   git checkout tony/join-next && git pull --ff-only origin tony/join-next
   ```
2. **Verify pre-push safety hook is installed:**
   ```bash
   cp scripts/pre-push .git/hooks/pre-push && chmod +x .git/hooks/pre-push
   ```
3. **Run Phase 0 (all automated Rust, Tauri, Clippy, and Desktop checks)** in [`02-CODEX-MAC-TEST-RUNBOOK.md`](02-CODEX-MAC-TEST-RUNBOOK.md).
4. **Launch an isolated test copy (NEVER touch Tony's live `~/Mercury` vault):**
   ```bash
   ./scripts/mac-try.sh "$HOME/Mercury-Test"
   ```
5. **Execute Phases 1–5** in [`02-CODEX-MAC-TEST-RUNBOOK.md`](02-CODEX-MAC-TEST-RUNBOOK.md), fix any real defect found (failing test first, then fix and re-run), and record reproducible evidence in a copy of [`05-SIGN-OFF-REPORT-TEMPLATE.md`](05-SIGN-OFF-REPORT-TEMPLATE.md) (or `_relay/evidence/RESULTS.md`).
6. **Hard Rules (Never Violate):**
   - Never run against `~/Mercury` or `~/RainLocalBrain`; always verify Settings → Storage shows `$HOME/Mercury-Test` before writing.
   - Never use real user accounts, send real messages/emails, create persistent credentials, or click Sync/Import on Tony's live Apple Notes/Messages/Mail databases.
   - Never claim "passed" on untested hardware or mocked vendor integrations — mark them `BLOCKED` with the exact reason.
   - Push only to GitHub `mysticalsin/mercury` work branches (`tony/join-next` or a branch targeting it); never merge `main`.
