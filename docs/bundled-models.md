# Models carried in the release app

Decision, 30 December 2026. Tony approved bundling the speech and embedding models in the DMG so that
dictation, meeting transcription and recall work offline from the first launch, without a download.

## What is carried

| Model | File | Bytes | Source and revision | Licence |
|---|---|---|---|---|
| Whisper Tiny (speech) | `ggml-tiny.bin` | 77,691,713 | `huggingface.co/ggerganov/whisper.cpp` at `5359861c739e955e79d9a303bcbc70fb988958b1` | MIT |
| potion-base-8M (meaning search) | `potion-base-8M/model.safetensors` | 30,236,760 | `huggingface.co/minishlab/potion-base-8M` at `bf8b056651a2c21b8d2565580b8569da283cab23` | MIT |
| potion-base-8M (meaning search) | `potion-base-8M/tokenizer.json` | 683,666 | same | MIT |

The smallest speech model is Whisper Tiny, about 78 MB. There are two of that size: `tiny.en`, which knows
only English, and `tiny`, which knows every language Whisper knows. The app's default language is `auto`,
and meetings refuse an English-only model when the language is `auto`. So the app carries the multilingual
`tiny`, which is 13 KB smaller than `tiny.en` anyway. Larger speech models stay optional downloads.

Both licences are MIT, as the model cards at the pinned revisions say. MIT allows redistribution when the
copyright and permission notice goes with the copy. Both are listed, with the MIT text, in
`THIRD_PARTY_NOTICES.md` and in the licence list and component list made by `scripts/licences.py`.

## How they get into the app

- The model files are never committed. `.gitignore` keeps everything in `apps/desktop/src-tauri/models/`
  except a `README.md`, so the resource folder exists in every checkout.
- `scripts/bundle_models.py` fetches each file from its pinned revision, checks its size and SHA-256, and
  exits 1 on a mismatch, after removing the file. `.github/workflows/release.yml` runs it before the macOS
  build, for both Apple silicon and Intel.
- `tauri.conf.json` ships `models/` as the `models` resource. A development or CI build has only the note
  there, and the app then offers the usual downloads.

## How the app uses them

- At start, the desktop app resolves the `models` resource and tells the server where it is
  (`local_brain_server::use_bundled_models`).
- A carried file is used only when its size and SHA-256 match the pins in `crates/voice/src/models.rs` and
  `crates/workspace-core/src/embed.rs`. The result is kept until the file's size or change time differs.
- Carrying a model removes the download, not the person's choice. A carried speech model shows as
  "included in the app" with a Use button, and is used only after the person presses it, which is the same
  request the Download button made before. The carried search model is used only after the person agrees in
  "Set up meaning search", which still needs `{"agreed": true}`. The choice is kept in the person's state
  folder (`voice/models/bundled-use` and `Models/potion-base-8M.use`). Deleting or removing the model
  withdraws it.
- A model the person downloaded earlier is used as before and takes precedence.
