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

## Lucide icons
- **Repository:** https://github.com/lucide-icons/lucide
- **Where:** `apps/desktop/public/symbols.svg` and the icons of the Mercury section

```text
ISC License

Copyright (c) 2026 Lucide Icons and Contributors

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.

---

The following Lucide icons are derived from the Feather project:

airplay, alert-circle, alert-octagon, alert-triangle, aperture, arrow-down-circle, arrow-down-left, arrow-down-right, arrow-down, arrow-left-circle, arrow-left, arrow-right-circle, arrow-right, arrow-up-circle, arrow-up-left, arrow-up-right, arrow-up, at-sign, calendar, cast, check, chevron-down, chevron-left, chevron-right, chevron-up, chevrons-down, chevrons-left, chevrons-right, chevrons-up, circle, clipboard, clock, code, columns, command, compass, corner-down-left, corner-down-right, corner-left-down, corner-left-up, corner-right-down, corner-right-up, corner-up-left, corner-up-right, crosshair, database, divide-circle, divide-square, dollar-sign, download, external-link, feather, frown, hash, headphones, help-circle, info, italic, key, layout, life-buoy, link-2, link, loader, lock, log-in, log-out, maximize, meh, minimize, minimize-2, minus-circle, minus-square, minus, monitor, moon, more-horizontal, more-vertical, move, music, navigation-2, navigation, octagon, pause-circle, percent, plus-circle, plus-square, plus, power, radio, rss, search, server, share, shopping-bag, sidebar, smartphone, smile, square, table-2, tablet, target, terminal, trash-2, trash, triangle, tv, type, upload, x-circle, x-octagon, x-square, x, zoom-in, zoom-out

The MIT License (MIT) (for the icons listed above)

Copyright (c) 2013-present Cole Bemis

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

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
