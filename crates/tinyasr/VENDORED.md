# Vendored tinyasr runtime

`src/` and `include/` are copied unchanged from https://github.com/dkaraush/tinyasr at commit
`c2e03f26442ab2e4b9e14c3919a85eede2f86d84` (29 December 2026), the runtime that the official model card
`huggingface.co/TelegramMessenger/TinyASR` links as "GitHub Repository (Rust / C API / WebAssembly)".

Licence: Apache-2.0 (`LICENSE`). The runtime was GPL-3.0 until commit `ded454f` (29 December 2026), which
relicensed it to Apache-2.0. The only crates.io release, `tinyasr` 0.1.0, is still GPL-3.0-or-later, so Mercury
vendors the Apache-2.0 source instead of depending on crates.io.

Changes from upstream: `Cargo.toml` builds only the `rlib` (no `staticlib`), and the model files in upstream
`models/` are not copied. Mercury downloads language packs on request instead.

To update: copy `src/` and `include/` from a newer upstream commit, record the commit here, and re-run the
TinyASR tests and the jfk.wav comparison in `docs/tinyasr.md`.
