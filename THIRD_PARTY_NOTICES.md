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

## whisper.cpp and ggml (`ggml-org/whisper.cpp`)
- **Repository:** https://github.com/ggml-org/whisper.cpp
- **License:** MIT License, Copyright (c) 2023-2024 The ggml authors
- **Use:** Compiled into Mercury as its speech recognition engine.

## whisper-rs (`tazz4843/whisper-rs`)
- **Repository:** https://codeberg.org/tazz4843/whisper-rs
- **License:** The Unlicense
- **Use:** Rust interface to whisper.cpp.

## Whisper speech models (OpenAI)
- **Source:** https://huggingface.co/ggerganov/whisper.cpp
- **License:** MIT License, Copyright (c) 2022 OpenAI
- **Use:** Not included. Mercury downloads a model only when a person asks for it.

## Test recording `crates/voice/tests/data/jfk.wav`
- **Source:** Inaugural address of John F. Kennedy, 20 January 1961, as distributed with whisper.cpp
- **License:** Public domain, a work of the United States government
