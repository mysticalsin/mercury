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
- Each pack is listed as `tinyasr-<pack>` and stored in `models/tinyasr/`. The 38 packs come after every Whisper model
  in the list.
- A pack also needs two shared files, `silero_vad.onnx.gz` and `tinylid.bin.gz`. Downloading a pack fetches the ones
  missing or damaged. One lock file, `models/tinyasr/.shared.lock`, lets one download or deletion touch them at a time.
  Deleting a pack keeps them while another pack is installed or downloading, and removes them with the last pack.
- Every file is checked against its published size and SHA-256 before use, and again when it is loaded. Unpacking a
  gzip file stops at 256 MiB and refuses anything larger.
- Which model hears, when no model is named (dictation from `listen()`, meetings and files on "Best installed"):
  - No pack installed: exactly as before, the best installed Whisper model.
  - A language is named: an installed pack that knows it, otherwise the Whisper model the old rules choose.
  - `auto`: the choice is `tinyasr-route`, which is not a model and is never listed. For each piece of speech,
    tinylid names the language across all the languages it knows (79 labels), independently of any pack. If it is
    at least half sure and an installed pack covers that language, that pack writes the piece in that language.
    Otherwise the piece goes to Whisper when a Whisper model is installed, and to the first installed pack if not.
    Each piece is routed on its own audio, so nothing is held back, drafts included, and a conversation that
    switches between English and French is routed piece by piece. A piece too short to identify falls back to Whisper.
    When tinylid tells dialects apart, as it does for Kurdish (Sorani and Kurmanji), the dialect it names is passed
    on, so the Kurdish pack writes with that dialect rather than its first one.
  - A model named explicitly always wins.
- A meeting stores the choice it started with. A stored `tinyasr-route` is routed again when the recording is
  recovered, or becomes the Whisper choice if every pack was deleted.
- Back to Whisper: delete the pack in the speech model dialog (Delete beside an installed pack). With no pack
  installed, everything is as before. Naming a Whisper model in the meeting's Speech model list also keeps Whisper.
- A pack listener that picks the language itself keeps its own language detection, so another pack failing to load
  or replacing the cached pack does not stop it.
- The recorder's language list and the language sent for recordings and files use the same rule. A stored language
  that only a deleted pack offered, such as Kurdish, goes back to Automatic in both places.
- Language: a pack reads only its own languages. `auto` on a pack the person picked lets `tinylid` pick among that
  pack's own languages.
- The desktop speech model dialog lists the Whisper models first and folds the packs under "TinyASR language packs".
  The meeting language list adds the languages of installed packs to its six languages.
  Languages only TinyASR knows, such as Kurdish (`ku`), Odia (`or`) and Cantonese (`yue`), pass the language check
  of dictation, meetings and file transcription. The chosen model still refuses a language it does not know.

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

`tests/tinyasr_choice.rs` runs everywhere, hosted CI included. With `MERCURY_TEST_MODELS` set, it reads the pinned
files from that folder: `ggml-tiny.en.bin` at its root and, in `tinyasr/`, `en-es-it-pt.tzf.gz`, `fr-de.tzf.gz`,
`silero_vad.onnx.gz` and `tinylid.bin.gz`. If one of them is missing, the tests fail. Without that variable, it
fetches the same files with Mercury's own downloader into `CARGO_TARGET_TMPDIR`, and a failed download fails the
tests. The French clip is `crates/voice/tests/data/fleurs-fr.wav`, from FLEURS `fr_fr` dev (CC-BY-4.0).

```bash
MERCURY_TEST_MODELS=<folder> timeout 1500 cargo test -p voice -- --test-threads=2
```

`tests/tinyasr_downloads.rs` downloads packs from a local server. It reads the packs at the root of
`MERCURY_TEST_MODELS`. Its tests that need those files are `#[ignore]`d, so a normal run does not count them
as passed. CI fetches the pinned files, checks their SHA-256 (`scripts/tinyasr_test_models.py`), and runs them
with `--ignored`; a missing folder or file fails them. `scripts/no_fixture_skip.py` fails CI when a test reads
`MERCURY_TEST_MODELS` and can pass without its files. The vendored `crates/tinyasr` tests run in CI too, with
its own committed `Cargo.lock`.
