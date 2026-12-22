# Third-Party Open-Source Notices

Rain Local Brain builds cleanly on open standards and MIT/Apache-2.0 ecosystems:

## Noura (`lobbystack/noura`)
- **Repository:** https://github.com/lobbystack/noura
- **License:** MIT License
- **Open Specifications & Principles Adopted:**
  - Noura Workspace Format v1 (`.noura/workspace.yaml`, Managed Markdown notes, tasks, orbs, and immutable orb-run receipts on plain local files)
  - Autonomous Orbs specification (explicit tool allowlist, `>= 5m` schedule cadence guard, anti-loop guard, bounded `Memory.md`, quiet `HEARTBEAT_OK` runs, idempotent `trigger_key`)
  - Prose-only unlinked mention scanning semantics (skipping YAML frontmatter, fenced/inline code, existing wikilinks, URLs, tags, and HTML)
  - Local-first Rust architecture with zero-config stdio/HTTP MCP interoperability

## hover (`promptadvisers/hover`)
- **Repository:** https://github.com/promptadvisers/hover, version 0.9.0, commit `b25bccc`
- **License:** MIT License, Copyright (c) 2026 Prompt Advisers. Full text in `crates/hover/LICENSE`
- **Used for:** voice, desktop control, research, studio and workflows (`crates/hover`)
- **Shipped with its interface:** Geist, Geist Mono and Newsreader fonts (SIL Open Font License 1.1), Phosphor icons (MIT), and the npm packages listed in `crates/hover/package-lock.json`. The interface build bundles their licence texts
- **Not included:** the Firecrawl logo
