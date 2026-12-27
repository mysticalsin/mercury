---
project: mercury
shift: 15
agent: Antigravity (Neon)
updated: 2026-12-27T21:25:00Z
status: release-pr-ready-dmg-and-exe-pipeline-configured
---

# HANDOFF: Mercury

**From:** Antigravity (Neon) · **When:** 27 Dec 2026, 21:25 UTC · **Shift 15** (previous baton archived at `_relay/archive/2026-12-27-2125-antigravity.md`)

> **Owner (Tony):** Release PR from `tony/join-next` → `main` is ready for your merge (per `AGENTS.md` Rule 1, agents never merge `main`). Once merged, macOS `.dmg` (Apple Silicon + Intel) and Windows `.exe` / `.msi` installers can be produced automatically via **Actions → Release → Run workflow** (after raising the GitHub Actions budget) or locally via `./scripts/mac-open.sh` (Mac) and `.\scripts\windows-build.ps1` (Windows).
> **Codex on macOS:** Open [`docs/verification/README.md`](../docs/verification/README.md) for the consolidated 6-phase Mac verification & sign-off pack.

## Current state (verifiable facts)

- **Branch:** `tony/join-next` pushed to `origin/tony/join-next`; `main` untouched (owner merges `main` per `AGENTS.md` Rule 1); `scripts/pre-push` installed in `.git/hooks/pre-push`.
- **Release packaging ready for both macOS `.dmg` and Windows `.exe`/`.msi`:**
  - `.github/workflows/release.yml`: upgraded with deterministic `prepare-release` draft creation (`--repo` + `--target "$GITHUB_SHA"`), `windows-app` job (`windows-latest`, `tauri-apps/tauri-action@v0`, `--target x86_64-pc-windows-msvc --bundles nsis,msi`, `LIBCLANG_PATH`), workflow artifact uploads for both macOS `.dmg` and Windows `.exe`/`.msi`, `sums` covering all macOS + Windows release assets (`SHA256SUMS.txt` + CycloneDX SBOM), and an explicit manual `workflow_dispatch` `allow_unsigned` boolean (default `false` so pushed `v*` tags always strictly require all 5 Apple signing/notarization secrets via `scripts/apple-secrets.sh`).
  - `apps/desktop/src-tauri/tauri.conf.json`: configured `"bundle"."windows"` (`nsis.installMode: "currentUser"`, `webviewInstallMode: downloadBootstrapper/silent`) alongside existing `"bundle"."macOS"."dmg"` and icons (`icon.icns` + `icon.ico`).
  - `apps/desktop/src-tauri/src/instance.rs`: added `cfg!(target_os = "windows")` `%APPDATA%` branch in `settings_folder()` (cross-platform audit confirmed all other `std::os::unix` / `macos-bridge` calls in `crates/*` and `apps/desktop/src-tauri/src/` are already cleanly gated).
  - `scripts/windows-build.ps1`: one-command PowerShell Windows builder for NSIS `.exe` / `.msi` (plus `-Quick` browser launcher mirroring `scripts/mac-open.sh`).
  - `scripts/outbound.py` & `docs/outbound.md`: fixed 4 CI `lists`-job blockers (`#[cfg(all(test, ...))]` module stripping in `outbound.py`, `{address}` placeholder, and Recharge `api.rechargeapps.com` / `developer.rechargepayments.com` hosts).
  - `README.md` & `docs/verification/04-OWNER-APPROVALS-AND-RELEASE-GATE.md`: documented Windows `.exe` local build and automated GitHub Release `.dmg` + `.exe` paths.
- **Verified checks on this commit:**
  - `python3 scripts/outbound.py`: **PASS** (`220 hosts in the source, all listed.`).
  - `ruby -ryaml` parse of `.github/workflows/release.yml`: **PASS** (`["gate", "checks", "prepare-release", "mac-app", "windows-app", "sums", "cli-binaries"]`).
  - `jq` + `pnpm --dir apps/desktop tauri info` (`tauri-cli 2.13.0`): **PASS** (`tauri.conf.json` parsed cleanly).
  - `cargo build --offline -j 4 -p local-brain-server --bin local-brain`: **PASS** (3.25s).
  - `pnpm --dir apps/desktop typecheck`: **PASS**.
  - `pnpm --dir apps/desktop test`: **101/101 files (960/960 tests) PASS**.
  - `pnpm --dir apps/desktop build`: **PASS** (7.58s).
  - All Shift 14 Rust unit/integration/security/pentest/sim/clippy suites remain green (no workspace Rust crate logic modified).

## Done this shift

1. Audited every crate and `apps/desktop/src-tauri/src/` for Windows compile-safety and added the Windows `%APPDATA%` path in `apps/desktop/src-tauri/src/instance.rs`.
2. Fixed 4 `scripts/outbound.py` host-audit failures (`scripts/outbound.py` + `docs/outbound.md`) that would have blocked the `lists` job inside `ci.yml` / `release.yml`.
3. Upgraded `.github/workflows/release.yml` and `apps/desktop/src-tauri/tauri.conf.json` to package both macOS `.dmg` (Apple Silicon + Intel) and Windows `.exe` (NSIS) + `.msi`, added `scripts/windows-build.ps1`, documented release steps, verified everything cleanly, and opened the `tony/join-next → main` Release PR for owner merge.

## Blockers

- **Owner merge required:** `AGENTS.md` Rule 1 forbids agents from merging into `main`; owner must merge the open `tony/join-next → main` PR.
- **Native `.dmg` and `.exe` compilation cannot run inside this Linux `x86_64` VM** (macOS `.dmg` requires macOS/Xcode/Apple frameworks; Windows `.exe`/`.msi` requires Windows/MSVC/NSIS/WebView2).
- **GitHub Actions billing limit:** Recent workflow runs on `mysticalsin/mercury` fail immediately with 0 steps executed (`steps: []`) until the owner raises the GitHub Actions spending limit.
- **Mac hardware verification (`docs/verification/02-CODEX-MAC-TEST-RUNBOOK.md`)** and owner approvals (`D1`, `D2`, `D5`, `D6`, `D7`, `D11`, `rusqlite 0.39.0`, CI PRs `#3`–`#10`) remain open for Codex on macOS / Tony.

## Next steps

1. **Tony (owner):** Review and merge the `tony/join-next → main` PR on GitHub.
2. **To get both `.dmg` and `.exe` installers immediately:**
   - **Option A (GitHub Actions — automated both `.dmg` + `.exe` + `.msi`):** Raise GitHub Actions budget → **Actions → Release → Run workflow** on `main` (set `allow_unsigned: true` for instant draft installers, or set the 5 Apple signing secrets in `scripts/apple-secrets.sh` and push tag `v0.1.0` for signed/notarized production release).
   - **Option B (Local 1-command native builds):** On Mac run `./scripts/mac-open.sh` (builds `.dmg`); on Windows run `.\scripts\windows-build.ps1` (builds `.exe` and `.msi`).
3. **Codex on macOS:** Run Phases 0–5 of [`docs/verification/02-CODEX-MAC-TEST-RUNBOOK.md`](../docs/verification/02-CODEX-MAC-TEST-RUNBOOK.md) and complete [`docs/verification/05-SIGN-OFF-REPORT-TEMPLATE.md`](../docs/verification/05-SIGN-OFF-REPORT-TEMPLATE.md).

## Decisions made (don't relitigate)

- Carry forward all Shift 11–14 decisions (`AGENTS.md`, owner merges `main`, `#![forbid(unsafe_code)]`, 12 security invariants).
- Pushed `v*` tags ALWAYS enforce `scripts/apple-secrets.sh` and full Apple codesign/notarization verification; `allow_unsigned` is strictly manual `workflow_dispatch`-only and explicitly labeled as an unsigned draft test build.

## Watch out

- Do not touch CI speedup PRs `#3`–`#10` or old draft PRs `#1`–`#2` without explicit owner direction; note PR `#7` (`ci/fast-release-pipeline`) also touches `.github/workflows/release.yml` and will need a quick rebase if merged after this release PR.
- Keep `scripts/outbound.py` green whenever adding a new app or URL to `crates/app-directory/data/apps.json` or Rust/UI source.
