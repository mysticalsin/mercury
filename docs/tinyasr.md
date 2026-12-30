# TinyASR language packs

Mercury offers Telegram's TinyASR language packs beside the Whisper speech models. A pack is one speech model in the
same list, downloaded only when a person asks, with the same download consent as a Whisper model.

## Source and licence

- Weights: https://huggingface.co/TelegramMessenger/TinyASR at revision `0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239`, Apache-2.0.
  The model card says the quantized models in `models/`, which include `tinylid`, are Apache-2.0, and that Silero VAD is MIT.
- Runtime: https://github.com/dkaraush/tinyasr at `c2e03f26442ab2e4b9e14c3919a85eede2f86d84`, Apache-2.0, vendored in `crates/tinyasr`.
- Pavel Durov announced the Apache-2.0 release on 29 December 2026 and pointed to both addresses above.

## How it fits

- `Voice::open` uses `tinyasr::Speech`. It reads a pack with TinyASR and every other model with Whisper, so dictation,
  meetings and file transcription all reach TinyASR through the same engine.
- Each pack is listed as `tinyasr-<pack>` and stored in `models/tinyasr/`. The 38 packs come after every Whisper model,
  so "Best installed" stays a Whisper model whenever one is installed.
- A pack also needs two shared files, `silero_vad.onnx.gz` and `tinylid.bin.gz`. Downloading a pack fetches the ones
  missing or damaged. One lock file, `models/tinyasr/.shared.lock`, lets one download or deletion touch them at a time.
  Deleting a pack keeps them while another pack is installed or downloading, and removes them with the last pack.
- Every file is checked against its published size and SHA-256 before use, and again when it is loaded. Unpacking a
  gzip file stops at 256 MiB and refuses anything larger.
- Language: a pack reads only its own languages. With no model picked, the best installed pack gives way to an
  installed pack that knows the chosen language. `auto` lets `tinylid` pick among the pack's own languages.
- The desktop speech model dialog lists the Whisper models first and folds the packs under "TinyASR language packs".

## Small local sample

Measured on the shared Linux box with an optimized build, one clip in English (`crates/voice/tests/data/jfk.wav`,
11 s) and six French clips from FLEURS `fr_fr` dev (CC-BY-4.0, 58 s). Word error rate ignores case and punctuation.
Both engines ran in one optimized binary (`--release`), with the same thread count: half the cores, at most 4, which is
4 on this 8-core box. Speeds are from a rerun while the box load average was about 5 to 6. The first run, at a load
average above 120, gave the same word error rates but 7 to 15 times slower speeds for both engines.

| Clip | Model | Language | Word error rate | Seconds of work per second of sound |
| --- | --- | --- | --- | --- |
| English, jfk.wav | Whisper tiny | en | 0.0% (0/22) | 0.074 |
| English, jfk.wav | Whisper tiny.en | en | 0.0% (0/22) | 0.072 |
| English, jfk.wav | TinyASR en-es-it-pt | en | 0.0% (0/22) | 0.014 |
| English, jfk.wav | TinyASR en-es-it-pt | auto | 0.0% (0/22) | 0.029 |
| French, 6 FLEURS clips | Whisper tiny | fr | 46.4% (64/138) | 0.089 |
| French, 6 FLEURS clips | TinyASR fr-de | fr | 5.8% (8/138) | 0.026 |
| French, 6 FLEURS clips | TinyASR fr-de | auto | 5.8% (8/138) | 0.036 |

The French clips were converted from FLEURS 32-bit float WAV to 16-bit WAV; the samples match the originals
(correlation 1.0). The scores were recomputed with a separate word error counter and agree. Whisper tiny's 46.4% on
French is close to the 45.45% its publisher's benchmark table lists for Whisper Tiny on FLEURS French.

A pack used with `auto` on a language it does not cover writes little or nothing: the French clips through the
en-es-it-pt pack scored 100%.

## Bundling

No TinyASR pack is bundled. A pack covers only its own languages, while the bundled Whisper tiny hears every language
with `auto`. Revisit if the app learns the person's language before the first dictation.

## Tests

```bash
# Put the pinned files, fetched with curl and checked by SHA-256, in one folder:
# ggml-tiny.en.bin, en-es-it-pt.tzf.gz, fr-de.tzf.gz, silero_vad.onnx.gz, tinylid.bin.gz
MERCURY_TEST_MODELS=<folder> timeout 1500 cargo test -p voice -- --test-threads=2
```

`tests/tinyasr_downloads.rs` downloads packs from a local server, because this box cannot reach the publisher through
Mercury's downloader.
