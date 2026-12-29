# Mercury

A Mac app in which AI agents work with you: a second brain made of your notes, meetings, files and mail, and a team of
agents that use it and ask before they change anything. It runs on your own computer. If you want it for a company, the
same program runs on a server and people use it in a browser, on a phone or from their Mac.

Everything that thinks is Rust. The window is Tauri v2 with React and plain JavaScript. Nothing is sent to the makers of
Mercury.

## Start here

| You want to | Read |
| :--- | :--- |
| use Mercury on your Mac | [Using Mercury](docs/user.md). Needs macOS 14 or later. |
| run it for your company, without having run a server before | [Running Mercury on a server](docs/hosting/README.md) |
| manage it on many Macs | [Managing Mercury](docs/admin.md) |
| judge its security | [Security](docs/security.md) and [every address it can contact](docs/outbound.md) |
| check the licenses of its parts | [Open source parts](THIRD_PARTY_NOTICES.md) |
| verify everything remaining on Mac (Codex & release sign-off) | [Verification & Codex Sign-Off Pack](docs/verification/README.md) |

## Build it on a Mac

You need Rust, Node with pnpm, the Xcode command line tools and CMake (`brew install cmake`).

```bash
git clone https://github.com/mysticalsin/mercury.git && cd mercury
./scripts/mac-open.sh
```

This builds `Mercury.app` and the macOS `.dmg`, puts `Mercury.app` into `/Applications`, and opens it. `./scripts/mac-open.sh --quick` opens it without
packaging. `./scripts/mac-try.sh <folder>` starts a second copy with data of its own, for trying things without touching
your real Mercury.

## Build it on Windows (`.exe` / `.msi`)

You need Rust (MSVC toolchain), Visual Studio Build Tools 2022 (C++), Node 22 with pnpm, CMake, and LLVM (`winget install Kitware.CMake LLVM.LLVM`).

```powershell
git clone https://github.com/mysticalsin/mercury.git; cd mercury
.\scripts\windows-build.ps1
```

This builds the NSIS installer (`Mercury_*_x64-setup.exe`) and enterprise MSI (`Mercury_*_x64_en-US.msi`) under `apps/desktop/src-tauri/target/release/bundle/`. Pass `-Quick` to run `local-brain.exe serve` immediately in your browser without bundling.

To produce both macOS `.dmg` (Apple Silicon & Intel) and Windows `.exe`/`.msi` installers automatically in GitHub Releases, run the **Release** workflow (`.github/workflows/release.yml`) from GitHub Actions (or push tag `v0.1.0` once Apple Developer secrets are configured).

## Where things are

| Folder | What it does |
| :--- | :--- |
| `crates/crew-core` | Agents, runs, rooms, schedules, the Brain, files, approvals and backups, on one database |
| `crates/workspace-core` | Notes, meetings, tasks, search, locked notes, sources on this Mac, notes kept in step with a server |
| `crates/local-brain-server` | The one program behind the app, the company server and the console commands |
| `crates/agent-engine` | The models: cloud providers, local ones, and the coding programs a person already has |
| `crates/app-directory` | Connected apps, their sign-ins and remote MCP servers |
| `crates/mcp-server` | Mercury as a server for other AI tools (MCP) |
| `crates/guard` | The one way out: which addresses may be called, and how secrets are kept |
| `crates/voice`, `crates/macos-bridge` | Speech on this computer, and everything that calls macOS |
| `crates/orbs-runtime`, `crates/hover` | Automations in the notes, and the helper that floats above other apps |
| `apps/desktop` | The window: `src/shell` (chats, rooms, settings), `src/mercury` (notes, meetings, the mind) and `src-tauri` (the Mac app) |
| `deploy` | Container, hosts and the start script of a server |
| `docs/rebuild` | How it is built: [folders](docs/rebuild/FOLDERS.md), [contracts between the parts](docs/rebuild/CONTRACTS.md), [design](docs/rebuild/DESIGN.md), [what has to work](docs/rebuild/ACCEPTANCE.md) |
| `_relay` | Where the work stands, for the next person or AI tool: start with [HANDOFF.md](_relay/HANDOFF.md) |

## Before you commit

```bash
cargo build -p local-brain-server --bin local-brain
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
pnpm --dir apps/desktop typecheck
pnpm --dir apps/desktop test
pnpm --dir apps/desktop build
```

The Mac app in `apps/desktop/src-tauri` is a Cargo workspace of its own: run `cargo test` there too when you change it or
something it uses. The rules of the code are in [AGENTS.md](AGENTS.md).
