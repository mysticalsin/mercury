# Third-Party Open-Source Notices

This file says what Mercury takes from others. The full list of every Rust crate and npm package with its
licence and licence texts is [apps/desktop/public/licences.txt](apps/desktop/public/licences.txt). The app shows it
under Settings, About, Licences. `scripts/licences.py` makes it from the lock files and the sources, and CI fails
on an unknown or a forbidden licence. Each release also carries a CycloneDX component list.

Licences allowed without a new decision: MIT, MIT-0, Apache-2.0 (also with the LLVM exception), BSD-2-Clause,
BSD-3-Clause, ISC, Zlib, 0BSD, Unlicense, CC0-1.0, BSL-1.0, Unicode-3.0, CDLA-Permissive-2.0, OFL-1.1,
BlueOak-1.0.0, CC-BY-4.0 and MPL-2.0. MPL-2.0 asks that changes to its own files are published. The MPL-2.0 crates
are `cssparser`, `cssparser-macros`, `dtoa-short`, `option-ext` and `selectors`, used unchanged.

## Code inside other packages

- **whisper.cpp and ggml** (MIT, The ggml authors), built into the app from the `whisper-rs-sys` crate
- **SQLite** (public domain), built into the app from the `libsqlite3-sys` crate

## Models carried in the release app

The release app for Mac carries two models, so dictation, meeting transcription and meaning search can
work without a download. They are fetched at release build time from pinned revisions and checked
against pinned SHA-256 sums by `scripts/bundle_models.py`. Carrying a model does not use it: the app
uses it only after the person asks, as before.

- **Whisper Tiny** speech model, `ggml-tiny.bin`, 77,691,713 bytes, from `huggingface.co/ggerganov/whisper.cpp` at revision `5359861c739e955e79d9a303bcbc70fb988958b1` (OpenAI Whisper, MIT)
- **potion-base-8M** search model, `model.safetensors` and `tokenizer.json`, 30,920,426 bytes, from `huggingface.co/minishlab/potion-base-8M` at revision `bf8b056651a2c21b8d2565580b8569da283cab23` (MIT)

## Models downloaded on request

Larger speech models are not part of the app. Mercury downloads one only after a person asks for it.

- **Whisper speech models** from `huggingface.co/ggerganov/whisper.cpp` (OpenAI Whisper, published under MIT)
- **potion-base-8M** search model from `huggingface.co/minishlab/potion-base-8M` (MIT), when the app does not carry it
- **TinyASR language packs**, with the shared Silero VAD and `tinylid` files, from `huggingface.co/TelegramMessenger/TinyASR` (Telegram, Apache-2.0; Silero VAD is MIT)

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
- **In Mercury:** the Rust and Objective-C engine in `crates/hover/src-rust`. Hover's own interface, its fonts, its
  icons and its npm packages are in this repository but are not built into Mercury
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
- **Use:** Whisper Tiny is carried in the release app. Larger models are downloaded only when a person asks for them.

## Test recording `crates/voice/tests/data/jfk.wav`
- **Source:** Inaugural address of John F. Kennedy, 20 January 1961, as distributed with whisper.cpp
- **License:** Public domain, a work of the United States government

## TinyASR runtime (`dkaraush/tinyasr`)
- **Repository:** https://github.com/dkaraush/tinyasr at `c2e03f26442ab2e4b9e14c3919a85eede2f86d84`
- **License:** Apache License 2.0. It was GPL-3.0 until 29 December 2026; the Apache-2.0 source is vendored in `crates/tinyasr`, not taken from crates.io, where 0.1.0 is still GPL-3.0-or-later.
- **Use:** Built into the app to read TinyASR language packs. See `crates/tinyasr/VENDORED.md` and `crates/tinyasr/LICENSE`.

## TinyASR language packs (Telegram)
- **Source:** https://huggingface.co/TelegramMessenger/TinyASR at `0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239`
- **License:** Apache License 2.0, including the quantized packs and `tinylid`. Silero VAD (`silero_vad.onnx`) is MIT, from https://github.com/snakers4/silero-vad.
- **Use:** Not included. Mercury downloads a pack, and the shared files, only when a person asks for it.

## Test recordings

- **`crates/voice/tests/data/fleurs-fr.wav`**: FLEURS, `fr_fr` dev split, clip `9932118623900859329.wav`, from Google
  (https://huggingface.co/datasets/google/fleurs). Licence: CC-BY-4.0 (https://creativecommons.org/licenses/by/4.0/).
  Changed: converted from 32-bit float WAV to 16-bit WAV. Used only by tests, not built into the app.
- **`crates/voice/tests/data/jfk.wav`**: President Kennedy, 1961, a recording by the US government, in the public domain.
