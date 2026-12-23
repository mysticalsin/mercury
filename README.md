# Mercury (by Rain)

**Sovereign Pure-Rust macOS Mind, Apple Notes Studio & Rain Enterprise Department Gateway.**

Mercury is a local-first macOS desktop application built in **pure Rust + Tauri v2** that unifies all **Halos (Free + Pro)** capabilities with an **Apple Notes 3-Pane Studio** and a fail-closed, Privacy-Firewalled **Enterprise Department Brain Gateway** into `mysticalsin/secondary` on Cloudflare.

---

## Not a developer? Start here

Mercury is a Mac app in which AI agents work for you. Your notes and chats stay on your Mac unless you connect a
service, and agents ask before they change anything. Needs macOS 14 or later.

- [Using Mercury](docs/user.md): the first hour, everyday use, what is off until you turn it on
- [Security](docs/security.md): for IT and security teams
- [Outside addresses](docs/outbound.md): every address the app can contact, and how to block it
- [Open source parts](THIRD_PARTY_NOTICES.md): for legal

---

## Quick Start on Mac

```bash
git clone https://github.com/mysticalsin/mercury.git && cd mercury
./scripts/mac-open.sh
```

Or double-click **`open-mac.command`** in Finder. That compiles **`Mercury.app`** and **`.dmg`** via Tauri v2, installs `Mercury.app` to `/Applications`, clears local quarantine, and opens it. For a 30-second instant local preview without packaging, run `./scripts/mac-open.sh --quick`.

---

## Architecture (Separate from `mysticalsin/secondary` by Design)

Mercury is intentionally split from `mysticalsin/secondary` (your Cloudflare Workers Enterprise Control Plane) to maintain a strict security boundary between a user's personal Mac data and company Department Brains. They communicate exclusively through the narrow, PAT-authenticated Cloudflare Edge Bridge (`https://secondary-mcp-dev.tony-walteur.workers.dev/bridge/v1/*`).

| Crate / App | Responsibility |
| :--- | :--- |
| `crates/workspace-core` | Persistent SQLite WAL + 256MB `mmap` Porter Unicode61 FTS5 index (`search.rs`), all 8 read-only macOS connectors (`connectors/databases.rs`), `ring` AES-256-GCM + PBKDF2 Locked Notes (`crypto.rs`), Meetings Intelligence (`meetings.rs`), Department Routing Rules & Smart Folders (`gateway.rs`), Proactive Insights (`insights.rs`), GenUI compiler, Knowledge Graph, Memory Defense, Noura v1 `.zip`. |
| `crates/orbs-runtime` | Autonomous Orbs / Automations runtime with explicit tool allowlists, `>= 5m` cron floor, anti-loop guards, bounded memory, and immutable Markdown receipts. |
| `crates/mcp-server` | Native Rust `stdio` + Streamable HTTP `/mcp` server exposing 18 tools + 1-click config installers for Claude Desktop, Claude Code, Cursor, and Windsurf. |
| `crates/local-brain-server` | Hardened loopback Axum server (`security.rs` DNS-rebinding + Origin/CSRF + SSRF IP guards, `guard/src/secrets.rs` native macOS Keychain secret sealing, `agent.rs` Personal Agent Harness, `custom_mcp.rs`, `privacy.rs`, `enterprise.rs` live Cloudflare Edge Bridge). |
| `crates/voice` | Speech recognition on this computer with whisper.cpp (Metal on a Mac): model downloads with checksums, dictation, and two-channel meeting recordings that survive a crash. Building it needs CMake (`brew install cmake`). |
| `apps/desktop` | Rain-branded React + TypeScript + Tauri v2 desktop app (`Mind & Ask`, `Notes Studio`, `Meetings`, `Connections`, `Enterprise Gateway`, `GenUI Canvas`, `Knowledge Graph`, `Tasks`, `Automations`). |

---

## Connect Mercury to Rain Enterprise on Cloudflare

1. Sign in at `https://secondary-api-dev.tony-walteur.workers.dev/` (Rain Enterprise Second Brain, `mysticalsin/secondary`)
2. Click **Connect Mercury -> Generate Mercury Token (30d)** (also available under **Connectors** and **Settings -> Security**)
3. Open **Mercury -> Enterprise Gateway**, keep `https://secondary-mcp-dev.tony-walteur.workers.dev/bridge`, paste your `sec_pat_...` token, and click **Sign In** (stored in macOS Keychain under `dev.rain.mercury`).

---

## Verification

```bash
cargo test --workspace
pnpm --dir apps/desktop typecheck
pnpm --dir apps/desktop test
pnpm --dir apps/desktop build
```

See **`AGENTS.md`** for Codex performance SLOs, macOS native roadmap, and the 12 mandatory security invariants.
