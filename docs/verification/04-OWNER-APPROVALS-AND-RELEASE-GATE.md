# 04 — Owner Approvals & Final Release Gate

No agent may create credentials, download paid/large third-party binaries/models without approval, modify billing/CI runners, or merge into `main`. This checklist isolates every decision that requires **Tony's explicit sign-off**.

---

## 1. Pending Owner Decisions

| ID | Decision Needed | Impact | Recommended Default | Status |
| :--- | :--- | :--- | :--- | :--- |
| **SQLite / `rusqlite`** | Approve upgrading `rusqlite` to **`0.39.0`** (~5.3 MB from crates.io, bundles SQLite `3.51.3`) | Fixes upstream SQLite `3.50.2` WAL-reset fault | **Approve upgrade** on a dedicated PR | Open |
| **D1** | Where should the first hosted company server run (data residency)? | Needed before deploying first live server (`S13`) | Try on Mac first; then Render (Frankfurt) or Fly.io (Toronto for Canada residency) | Open |
| **D2** | Which AI model & monthly spend cap for the company server? | Required before turning on shared company agents | One company API key with a low monthly cap | Open |
| **D5** | Approve in-app opt-in model downloads (embeddings ~30 MB, Whisper speech ~574 MB, speaker diarization ~40 MB + library) | Enables local semantic search, high-accuracy offline transcription, and `M8` speaker separation | Opt-in per feature with size shown before download | Open |
| **D6** | Register Mercury OAuth apps with Google, Microsoft, Slack, Notion, Zoom | Enables 1-click vendor sign-in instead of manual keys/stand-ins | Register Google & Microsoft first | Open |
| **D7** | Apple Developer Program (`\$99/yr`) & 5 signing/notarization secrets (`scripts/apple-secrets.sh`) | Unblocks signed/notarized `.dmg` (`R1`), auto-updater (`R2`), and stops macOS re-prompting permissions every build | Configure Keychain signing identity + GitHub release secrets | Open |
| **D11** | Choose repository license (`LICENSE` file) | Currently private repo with MIT package metadata and `THIRD_PARTY_NOTICES.md` | Confirm proprietary vs MIT with counsel before external distribution | Open |
| **CI PRs `#3`–`#10`** | Approve GitHub Actions runner budget / Blacksmith migration & merge order for CI speedup PRs `#3`–`#10` | Cuts CI time ~4x and enables automated PR checks on GitHub | Enable Actions budget, review & merge low-risk CI PRs first | Open |

---

## 2. Final `tony/join-next → main` Merge Checklist

Before merging `tony/join-next` into `main` (owner merges `main` per `AGENTS.md` Rule 1):

- [ ] **Phase 0 (macOS Automated Gate):** All Rust workspace tests, `apps/desktop/src-tauri` tests, `macos-bridge` tests, strict Clippy, `pnpm typecheck`, `pnpm test`, and `pnpm build` pass with **0 failures and 0 warnings** on macOS.
- [ ] **Phase 1–2 (Native Mac UI & `MAC-CHECK.md`):** All 26 steps of `docs/MAC-CHECK.md` verified in [`05-SIGN-OFF-REPORT-TEMPLATE.md`](05-SIGN-OFF-REPORT-TEMPLATE.md), or any failing Mac suspicion (`MS-1`–`MS-9`) fixed and re-verified.
- [ ] **Phase 3 (Live End-to-End Workflows):** Newly landed Section-1 fixes (editable approval cards, clickable `ask_user` options, non-blocking `"Sending, N of M"` sync progress, Outlook/Salesforce/LinkedIn/Teams setup mapping, Obsidian properties, `.md.md` fix, folder import `Select all`, Enterprise non-interruption) and core `LIVE-TEST-PLAN` rows verified live.
- [ ] **Phase 4 (Hover Native Mac Gate):** All 8 open native Mac Hover checks (`N03`–`N08`, `N11`, click-through pointer & Escape-twice stop) verified.
- [ ] **Phase 5 (Container & DR):** `docker compose` on-prem restore verified end to end; `local-brain audit-verify` passes cleanly.
- [ ] **Security & Compliance Posture:** All 12 `AGENTS.md` invariants green, `security_pentest` 7/7 green, `door` 159/159 green, `saas_live_isolation` green, zero plaintext secrets on disk or in logs.
- [ ] **Relay Baton Updated:** Codex archives the prior `_relay/HANDOFF.md` and records the completed Mac verification commit SHA & report path.
- [ ] **Owner Reviews Diff & Merges `tony/join-next` -> `main` on GitHub (`mysticalsin/mercury`).**

---

## 3. Producing the macOS `.dmg` and Windows `.exe` Installers

Because macOS `.dmg` bundles require macOS/Xcode/Apple frameworks and Windows NSIS `.exe`/`.msi` installers require Windows/MSVC/WebView2/NSIS, they cannot be natively compiled on Linux VMs. Once `tony/join-next` is merged into `main`, produce both installers via either path:

1. **Automated GitHub Release (`.dmg` Apple Silicon + Intel AND `.exe`/`.msi` Windows x64 + `SHA256SUMS.txt` + CycloneDX SBOM):**
   - Raise the GitHub Actions spending/budget limit on the repository account (currently Actions runs fail with 0 steps executed).
   - **Draft internal test installers (before Apple Developer secrets `D7`):** Open **Actions → Release → Run workflow** on `main` with `allow_unsigned: true`.
   - **Signed & notarized production release:** Configure the 5 Apple signing secrets (`scripts/apple-secrets.sh`) and push tag `v0.1.0` (`git tag v0.1.0 && git push origin v0.1.0`).
2. **Local 1-command native builds:**
   - **macOS `.dmg`:** `./scripts/mac-open.sh` → outputs `apps/desktop/src-tauri/target/release/bundle/dmg/Mercury_*.dmg`
   - **Windows `.exe` & `.msi`:** `.\scripts\windows-build.ps1` → outputs `apps/desktop/src-tauri/target/release/bundle/nsis/Mercury_*_x64-setup.exe` and `.../msi/Mercury_*_x64_en-US.msi`

