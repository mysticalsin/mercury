# 02 — Codex Executable Mac Verification Runbook

Run these 6 phases in order on macOS (macOS 14+ Apple Silicon, MacBook with notch + optional second display recommended).  
Record every PASS / FAIL / BLOCKED result with evidence in [`05-SIGN-OFF-REPORT-TEMPLATE.md`](05-SIGN-OFF-REPORT-TEMPLATE.md).  
For any **FAIL**, write a failing automated test first, fix the root cause, re-run the suite, and re-verify the failed step.

---

## Phase 0 — Clean Workspace, Native Mac Crates & Linux-Blocked Tests (10–15 min)

Run from the repository root on `tony/join-next`:

```bash
# 1. Confirm clean checkout & git pre-push safety hook
git status -sb
git log --oneline -n 5
cp scripts/pre-push .git/hooks/pre-push && chmod +x .git/hooks/pre-push

# 2. Build the subprocess file-reader binary FIRST (required by AGENTS.md Rule 12)
cargo build -p local-brain-server --bin local-brain

# 3. Full Rust workspace test & strict Clippy (includes the 3 public-DNS SSRF tests & APFS crew::folders test)
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# 4. Headless server pure-Rust check (no voice / C++ deps)
cargo check -p local-brain-server --no-default-features --bin local-brain

# 5. macOS-only Tauri shell & native macOS bridge (never runnable on Linux!)
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml
cargo clippy --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test -p macos-bridge
cargo clippy -p macos-bridge --all-targets -- -D warnings

# 6. Extreme timezone schedule sanity checks
TZ=Pacific/Kiritimati cargo test -p crew-core --test all -- schedules::
TZ=Pacific/Pago_Pago cargo test -p crew-core --test all -- schedules::

# 7. Desktop TypeScript, full Vitest suite, and production bundle
pnpm --dir apps/desktop typecheck
pnpm --dir apps/desktop test
pnpm --dir apps/desktop build
```

**Expected Phase 0 Gate:** Zero failures across all 7 commands (including `agent::tests::agent_creates_notes...`, `call_help::with_on_device_only...`, `models::a_remote_model_is_refused...`, `agent-engine::registry::on_device_only_refuses_every_remote_provider`, and `crew::folders::the_listing_shows_only_a_configured_folder_to_its_own_identity` which were only blocked by the Linux VM's RFC1918 DNS proxy and overlayfs `/tmp`).

---

## Phase 1 — Build `Mercury.app` & Launch Safe Test Copy (5 min)

```bash
# Build app bundle (note: use --bundles app if Finder DMG automation fails in headless/SSH sessions)
pnpm --dir apps/desktop tauri build --bundles app

# Start an isolated test copy (NEVER touches Tony's ~/Mercury)
./scripts/mac-try.sh "$HOME/Mercury-Test"
```

**Verify immediately before writing anything:**
- Open **Settings → Storage**: confirm the displayed path is inside `$HOME/Mercury-Test` (never `~/Mercury` or `~/RainLocalBrain`).
- Check Keychain isolation (`crates/guard/src/secrets.rs` scopes service per `state::own_dir()`) before saving any test secret.
- Start `./scripts/mac-try.sh "$HOME/Mercury-Test"` a second time in another terminal: confirm the second copy exits cleanly and focuses the first window (`S5`).

---

## Phase 2 — Native macOS Window, Dock, Notch, Permissions, Audio & Touch ID (10 min)

Execute all **26 steps** of [`docs/MAC-CHECK.md`](../MAC-CHECK.md) on the real Mac window (note: macOS permission dialogs, Touch ID, Login Items, and Dock badge require the installed app launched by macOS, not via Terminal inheritance; coordinate with Tony on those prompts):

| Group | MAC-CHECK Steps | Key Checks |
| :--- | :--- | :--- |
| **Window & Title Bar** | Steps 1–4 | Traffic lights sit inside 40 pt top bar level with search; drag/zoom works; window bounds survive Quit & reopen |
| **Menu Bar & Quit Guard** | Steps 5–8 | Red close keeps menu bar icon readable in Light/Dark; Dock icon restores window; single-instance check; Quit during active task asks confirmation |
| **Floating Agent Dock** | Steps 9–12 | Floats over other apps, Spaces, and full-screen apps; hover highlights without activating Mercury; click opens chat & accepts typing while menu bar stays on front app; click-through beside dock |
| **Notch & Quick Ask** | Steps 13–16 | Notch opens on hover over camera housing (or capsule on non-notch display); `Option+Space` opens & `Escape` returns focus; completion card drops; `Cmd+Shift+Space` Quick Ask follows cursor across second display |
| **macOS Permissions** | Steps 17–20 | Microphone, Screen Recording, Accessibility, Full Disk Access, Notifications banners + click-through to task |
| **Audio, Power & Touch ID** | Steps 21–23 | `pmset -g assertions \| grep Mercury` holds awake during long task & clears after; hidden `ps -o pri=` stays > 20 (no App Nap throttle); Login Items uses *Allow in the Background*; `cargo run -p macos-bridge --example check` prompts Touch ID and captures 5 s system audio (`peak > 0`) + enumerates displays/notches |
| **OS Links, Downloads & MCP** | Steps 24–26 | External link opens default browser; download offers *Show in Finder*; optional Claude Desktop MCP check (only with Tony's explicit approval and backup of Claude Desktop config) |

---

## Phase 3 — Live App End-to-End Workflows + Newly Landed Fixes (15 min)

Using invented data labeled `"Test"` inside `$HOME/Mercury-Test`:

### 3A. Verify Newly Landed Section-1 Fixes Live
1. **Editable Approval Cards:** Trigger a `save_page` (or `add_note`/`add_task`/`remember`) proposal with a local/scripted model -> click **Edit** -> change Title & Contents -> **Save edits** -> confirm old card version is replaced -> click **Save page** -> verify the artifact holds the edited title and edited text **exactly once**.
2. **Clickable `ask_user` Choices:** Trigger `ask_user` with `options: ["Monday", "Tuesday"]` -> confirm both choice buttons appear beside **Answer** -> click **Tuesday** -> confirm the agent resumes with `"Tuesday"`.
3. **Non-Blocking Sync Progress (`in-step`):** Connect test copy to a local test server (`local-brain server`), enable **Notes in step** on a folder with 50+ synthetic notes -> confirm the dialog returns immediately and displays `Sending, N of M` (never freezing grey) until `In step since ...`.
4. **Setup App-Kind Recommendations:** In first-run setup (**Settings → Run setup again**), search and check **Outlook**, **Salesforce**, **LinkedIn**, and **Microsoft Teams** -> confirm step *Your first agents* ranks matching specialists first with `Uses Outlook`, `Uses Salesforce`, `Uses LinkedIn, Microsoft Teams` (and Marketplace marks `Microsoft Teams` honestly as *Not available yet*).
5. **Obsidian Frontmatter Properties & `.md.md` Fix:**
   - Create a note titled `"Plan.md"` -> verify file on disk is `Notes/Plan.md` (not `Plan.md.md`).
   - Drop an Obsidian `.md` file with YAML frontmatter (`client: Test`, `status: active`) -> open in **Notes** -> verify `2 properties` appears in the properties bar -> lock the note with a passphrase -> confirm properties vanish completely -> unlock -> confirm properties return.
6. **Folder Snapshot Import `Select all`:** Open **Brain → Sources → Add a folder of files** -> choose a synthetic test folder -> verify **Select all** and **Select none** toggle all eligible files cleanly.
7. **Enterprise Onboarding Non-Interruption:** Open `#mind/enterprise` -> click **+ Onboard Tenant** -> create a Bridged test tenant -> confirm the personal `"About you"` setup dialog does **not** pop over the Enterprise tabs, and Legal Hold / API Token inputs have clean unclipped placeholders at 1280px.

### 3B. Core Live-Test-Plan Mac Rows (`_relay/plans/LIVE-TEST-PLAN.md`)
- **Start resilience (`S1`–`S5`):** Vault switch across quit/reopen, renamed-folder recovery dialog, corrupted `device.json` recovery (`device.damaged`), read-only state folder clear error, single-instance guard.
- **Files, Folders & Office Exports (`B1`, `B2`, `B4`, `B5`, `B7`, `B10`):** Import txt/md/csv/docx/xlsx/pdf/html/zip (twice -> no duplicates; corrupt/encrypted refused cleanly); connected folder external edit/rename watcher; QuickLook exported `.docx`, `.xlsx`, `.pptx`, `.pdf`; Tidy folders preview/move/undo.
- **On-Device Lock & Crash Recovery (`B8`, `B9`, `A6`):** With `on_device_only` enabled, verify local HTTP listener receives **0** outbound requests; kill/quit mid-run -> restart -> honest state with zero duplicate execution; recurring schedule fires once per slot with window closed for 10+ minutes.
- **MCP & Local Tooling (`C1`–`C6`):** Stdio MCP (`mercury-desktop mcp --vault "$HOME/Mercury-Test/vault"`), HTTP MCP with token revocation, Mercury as MCP client against local test server, edited-URL secret protection (`C4`), stdio program tool clean teardown (`C5`).

---

## Phase 4 — Hover Native Mac Verification & Mac Suspicions Audit (10 min)

### 4A. Open Hover Mac Rows (`docs/rebuild/HOVER.md`)
Test inside **Settings → Hover** (explicitly toggled ON for the test copy, then toggled OFF after):
1. `N03` / `N04`: Typed request for safe Mac action (e.g. volume or opening Calculator) -> confirm explicit approval card shows exact app/window/control, respects 0.7 s anti-accidental-click delay, executes only after approval.
2. `N05`: Multi-step (3–5 step) plan renders live steps and asks per step (never standing yes).
3. `N06`: Moving mouse or typing while Hover works pauses immediately; pressing `Escape` twice or clicking **Stop** terminates cleanly and removes input monitor.
4. `N07` / `N08`: Confirm Hover refuses Keychain Access, System Settings → Passwords, Terminal, Mercury's own window, private browser windows, and banking/payment pages.
5. `N11`: Window move/resize action behind gate + verify pointer overlay is click-through, excluded from captures, and respects *Reduce Motion*.

### 4B. Resolve All 9 Open Mac Suspicions (`_relay/plans/LIVE-TEST-PLAN.md`)

| # | Suspicion | Exact Check | Fix Guidance If Confirmed |
|---|---|---|---|
| **MS-1** | `tauri build` DMG Finder scripting fails headless | Inspect end of `mac-open.sh` / `tauri build` output | Use `--bundles app` or `CI=true` |
| **MS-2** | Dock / notch hidden over full-screen macOS apps | `MAC-CHECK` step 9 over a full-screen window | Switch activation policy to Accessory while main window hidden |
| **MS-3** | Quit from Dock icon skips active-task prompt | `MAC-CHECK` step 8; check `mercury.log` for `"will not ask first"` | Wire native `applicationShouldTerminate:` delegate cleanly |
| **MS-4** | App Nap delays schedules when only in menu bar | Close main window (keep-awake OFF), run `A6` for 10 min | Hold `NSProcessInfo beginActivity` while schedules/runs active |
| **MS-5** | Notch mispositioned when external display is main | Set external monitor as main, enable notch on MacBook screen | Compute `auxiliaryTopLeftArea` relative to screen origin |
| **MS-6** | Empty Touch ID reason raises ObjC exception | Verify guard in `macos-bridge` rejects empty reason string | Refuse empty reason before calling `LAContext` |
| **MS-7** | Browser mic blocked on `http://127.0.0.1` inside WebView | `MAC-CHECK` step 17 voice recording | Inspect WebKit media-capture entitlement/delegate error |
| **MS-8** | `Escape` after `Option+Space` or cold-start focus steal | `MAC-CHECK` step 14 without clicking; start Mercury & switch away | Check `show` in `crates/macos-bridge/src/mac/windows.rs` |
| **MS-9** | Dock badge requires notification permission grant | Allow notifications, trigger waiting approval card, check Dock badge | Document/verify badge request flow |

---

## Phase 5 — Real Local Model, Hosted Docker Restore & Enterprise DR (10 min)

1. **Live Local Model (`B13`):** Start `ollama serve` with an already-installed local model (do **not** pull models without owner approval). Run a real agent chat, tool call + approval card edit, and Ask-with-citations query. If no model is installed locally, mark `BLOCKED` and note available models.
2. **Docker Compose On-Prem Restore (`docs/hosting/what-to-do.md`):** Test the two `docker compose` restore commands in `docs/hosting/what-to-do.md` against a disposable test backup in `/tmp`, verify `/healthz`, `/readyz`, `/metrics`, and `local-brain audit-verify`, then tear down containers and volumes cleanly.
3. **Real Vendor Accounts (`C7`):** Only if Tony signs in interactively; otherwise mark `BLOCKED (requires owner sign-in)` — never create accounts or credentials autonomously.
4. **Clean Up:** Stop all test daemons/containers (`pkill -x local-brain` only if started by you, or Ctrl-C `mac-try.sh`). Ask Tony before deleting `$HOME/Mercury-Test`.
