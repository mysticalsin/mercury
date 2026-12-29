# 03 — Remaining Items, Edge Cases & Explicit Scope Boundaries

This file gives Codex and the owner an honest, single-screen view of everything that is **not** yet closed or is **intentionally out of scope** for v1, so nothing is buried across 60+ legacy planning docs.

> **Section 1 User-Facing Faults (`_relay/plans/open-repairs/README.md`):** **0 open** (all 4 primary faults + all 4 smaller polish items were fixed and tested on `tony/join-next`).

---

## 1. Non-Blocking Edge Cases Carried from Builders (Priority-Ordered)

None of these block normal desktop, team-server, or enterprise governance operation; Codex may close high-value ones if time permits during Mac verification (always write a failing test first):

### Medium Priority (Worth Hardening Before Broad Rollout)
1. **Large Vault Performance (`Notes`):** On a 20 MB vault in debug builds, initial overview took ~9.4 s and renaming a folder with 20 × 1 MB notes re-read the vault per move. Measure in `--release` on Apple Silicon; batch folder rename re-indexing if still > 1 s.
2. **Disk-Full Server Protection (`< 200 MB` free):** Background worker does not auto-pause under 200 MB free, and administrative actions (lowering a role, closing a folder) can fail on write. Add a free-space circuit breaker that pauses worker intake while preserving admin/remediation endpoints.
3. **Concurrent Large Uploads:** One member with two slow uploads can occupy both large-upload slots; concurrent attachments can briefly overshoot per-person quota before final accounting. Enforce per-actor slot cap + reservation ledger.
4. **Foreign-File Subprocess Isolation Coverage:** Health-export ZIPs, Mercury archive imports, and Apple Notes embedded bodies/images still parse in the main process rather than the isolated `local-brain` reader subprocess.
5. **Restore Upload Timeout > 1 hr:** A very large `.mercurybackup` restore upload exceeding the 1-hour first-owner link TTL can fail at completion. Extend token validity while upload bytes are actively streaming.
6. **Non-UTF-8 / Semicolon CSV & CJK/Vietnamese PDF Font Embedding:** Latin-1/Windows-1252 text and semicolon/decimal-comma CSVs are currently refused cleanly with a message; PDF export refuses CJK/Vietnamese cleanly and offers Word (`.docx`) instead (embedded font pack deferred to avoid binary bloat).

### Low Priority / Edge Cases
7. **Sync (`in-step`):** Plain file without frontmatter `id` simultaneously renamed + edited in one round still creates delete + add (keeping copy in trash); case-only renames on Linux race if another file appears between list and rename; old frontmatter properties are not preserved in version history on remote replace.
8. **Server Admin & Permissions:** Admin cannot cancel/renew a member-created invite from the combined list; `"Forget for everybody"` by a manager can remove later edits in rooms the manager is not in; deleted person's notes folder stays on disk until cleaned via `local-brain admin people` (`docs/hosting/what-to-do.md`).
9. **Brain & Records:** `"Forget"` with a surname-only merged alias matches others sharing that surname; meeting day without timestamp stored at noon UTC (verify `UTC+13/+14` display in Phase 0); re-adding a modified web page moves approved facts back to review (intentional safety default, worth confirming UX copy).
10. **Rooms, Chats & Meetings:** Editing an agent's model/instructions/tools cancels a waiting run without a confirmation prompt; Teams transcripts with one space before timestamps aren't parsed as timed; single-mic recording attributes another speaker's `"I will"` to the local user (requires speaker diarization `M8` / D5); French relative time words in schedule sentences aren't parsed yet.
11. **Small UI Polish:** Tasks on the board cannot be manually drag-reordered; other workspace member photos aren't displayed; in a standard browser tab `Cmd+N` is owned by the browser; Escape in first-run setup skips setup; `"Check"` on a stopped stdio MCP program starts it immediately.
12. **Minor Test Coverage Gaps:** Automated tests still missing for: room check on meeting audio, failed-backup alert, pre-update backup pruning, `503` on post-request session check failure, resting of connected-account copies after restore, and single-concurrent archive-import limit.

---

## 2. Intentional v1 Boundaries & Phase-2 Enterprise Roadmap

These are **not bugs** — they are explicitly documented design boundaries (honestly labeled in UI and docs):

| Feature | Current State | Where Documented |
| :--- | :--- | :--- |
| **Enterprise OIDC / SAML IdP & Hardware HSM/KMS** | `TenantConfig.oidcIssuer` schema is persisted; runtime auth uses scoped `merc_pat_` PATs, HS256/HMAC tokens, and launch/session cookies. Hardware AWS/GCP/Vault KMS envelope signing is Phase 2. | `docs/enterprise/ARCHITECTURE-AND-AUDIT.md` (O-14) |
| **Apple Private Cloud Compute (PCC)** | Not directly exposed to third-party macOS apps by Apple; Mercury honestly uses local on-device models (Ollama/LM Studio/CLI) and opt-in BYO cloud providers only. | `AGENTS.md`, `docs/user.md` |
| **Hover Excluded Capabilities** | Voice wake-word (`"Hey Mercury"`), phone companion, Browser Guard extension, sending screen pictures to models, outside MCP desktop control, Hover workflows UI. | `docs/rebuild/HOVER.md` |
| **Vendor 1-Click OAuth & Slack/Meeting Bots** | `M8` (speaker diarization, D5), `M11` (external meetings without audio, D6), `M12` (visible call-joining bot), `S14` (company SSO/SAML), `S15` (ask Mercury from Slack, D6), `App111` Microsoft Teams (`coming`). | `_relay/plans/brain-and-backend/README.md`, `docs/rebuild/PARITY.md` |
| **Interface Localization** | English UI only today (multilingual note/meeting content supported; French/English promises & search tested). | `REMAINING-WORK.md` (Q04 / D8) |
| **Signed DMG & Auto-Updater (`R1`, `R2`)** | Release workflow ready; requires owner's Apple Developer Program signing secrets (D7) and GitHub Releases verification. | `docs/MAC-CHECK.md`, `04-OWNER-APPROVALS-AND-RELEASE-GATE.md` |
