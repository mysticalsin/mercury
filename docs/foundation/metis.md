# Métis (mysticalsin/asktoto-mantu @ 044b962): voice, listening, answering

Scope: static reading only. Nothing was run, no test was executed, no latency was measured. "Observed" = I read the code or a constant at that line; a number quoted from a doc or a code comment is "Documented".
Root LICENSE is MIT, (c) 2026 Tony Walteur. Paths are relative to the repo root. Short forms: `S/`=src/shared, `M/`=src/main, `R/`=src/renderer/src, `H`=native/mac-helper/main.swift.

## 1. Feature inventory

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| MT001 | Chord | Hold opens a turn only after 250 ms; a shorter press does nothing | hold, release early: no mic turn | S/voice/hold-chord.ts:26 | Observed | local |
| MT002 | Chord | Chord must be pressed from clean and held exactly; another key, click, scroll or modifier cancels; stays blocked until all modifiers are up | type a shortcut with the chord: nothing / turn aborted | S/voice/hold-chord.ts:180 | Observed | local |
| MT003 | Chord | Double press within 400 ms latches hands-free listening; next press, other input or 15 s ends it | tap, press again | S/voice/hold-chord.ts:27 | Observed | local |
| MT004 | Chord | Ctrl+Option chords are suspended while a screen reader is on | VoiceOver running | S/voice/hold-chord.ts:86 | Observed | mac |
| MT005 | Chord | Two separate holds: voice command (default Right Command) and dictation (default Left Control+Fn); if they collide dictation's is switched off | Settings | S/voice/modifier-mask.ts:50; S/dictation-options.ts:36 | Observed | mac |
| MT006 | Chord | Permission-free key watcher: polls modifier state + an "other input" counter every 40 ms; never sees key codes | helper prints a line only on change | H:255 | Observed | mac |
| MT007 | Chord | Watcher restarts with 1/2/4/8/8 s backoff, gives up after 5 restarts in 10 min; stopped on lock, sleep, sign-out, quit | kill helper | M/voice/chord-watcher.ts:23 | Observed | local |
| MT008 | Chord | Chord recorder: custom chord of up to 4 modifier keys, needs 400 ms hold to record | Settings recorder | S/voice/chord-recorder.ts:16 | Observed | local |
| MT009 | Chord | Mic is armed on key-down, before the hold confirms; disarmed if the press is not a hold | first syllable not clipped | M/voice/chord-watcher.ts:142; S/dictation-hud.ts:45 | Observed | mac |
| MT010 | Chord | A hold during a meeting opens nothing and explains why | hold while recording | M/voice/chord-watcher.ts:169 | Observed | local |
| MT020 | Dictation | Works in any app with the main window hidden; its own small always-on-top window owns the mic and shows state | hold Ctrl+Fn anywhere | M/features/dictation-capture/capture-host.ts:15; S/window-layering.ts:112 | Observed | mac |
| MT021 | Dictation | 450 ms pre-roll (warm mic), 3 s arm buffer while binding the field, 15 s turn cap, 5 s mic-open deadline | — | S/dictation-hud.ts:31-49 | Observed | local |
| MT022 | Dictation | Optional warm mic for 8 s after a turn (off by default); optional press-to-toggle | settings | S/dictation-hud.ts:39; S/dictation-options.ts:118,123 | Observed | local |
| MT023 | Dictation | Turns with under 200 ms speech are refused | quick blip: "too short" | M/features/dictation-capture/pcm-turn.ts:12 | Observed | local |
| MT024 | Dictation | Escape cancels while starting/listening/recognising; a focus change abandons; nothing recognised after cancel is delivered | Esc | M/features/dictation-capture/capture-host.ts:15-25 | Documented (header) | mac |
| MT025 | Dictation | Field is bound before recording (hash of value, selection, window, element) and re-checked before writing; secure fields always refused; value read back to verify | switch field mid-turn: not inserted | H:1261,1568; M/features/dictation/dictation-insert-mac.ts:1-18 | Observed | mac |
| MT026 | Dictation | Accessibility write first, paste fallback with clipboard restore only if unchanged; terminals get paste only, control chars stripped, never Return; "type" mode never touches clipboard | — | H:1410,1568; S/dictation-options.ts:47 | Observed | mac |
| MT027 | Dictation | Deterministic text pipeline: empty/marker drop, vocabulary repair, language pin or detect, number formatting, spoken commands, self-correction, smart lists/spacing, snippets and links, question marks; raw kept beside corrected; corrected used only if it adds no invented words | speak "scratch that…" | M/features/dictation/dictation-pipeline.ts:8,182 | Observed (order in header; rules not each read) | local |
| MT028 | Dictation | Per-app polish level (chat clean, email polished, code verbatim) | dictate in Mail vs editor | S/dictation-options.ts:177 | Observed | local |
| MT029 | Dictation | Finishing budgets fast 1.5 s / balanced 8 s / thorough 12 s; optional LLM polish with 1.8 s budget, fact-guarded, off by default | — | M/features/dictation/quality-guard.ts:14; fact-guarded-polish.ts:11 | Observed | local/cloud |
| MT030 | Dictation | Highlight text and speak a transform to replace it | selection + command | S/dictation-options.ts:181; M/features/dictation/selection-transform.ts | Observed (setting); behaviour not traced | mac |
| MT031 | Dictation | Recovery: up to 5 clips for 24 h; encrypted journal/drafts when "remember text" is on (off by default) | failed insert: draft kept | M/features/dictation/clip-recovery.ts:15; S/dictation-options.ts:128,187 | Observed | local |
| MT032 | Dictation | Learns corrections into a dictionary; "whisper" toast offers undo; 20 s owned-span window | edit a dictated word | M/features/dictation/dictation-memory-policy.ts:44 | Observed | local |
| MT033 | Dictation | Recogniser unloaded after 60 s settled idle | — | M/features/dictation/dictation-model-release.ts:4 | Observed | local |
| MT034 | Dictation | HUD styles (pill, caret, glass, slit, circle, sliver, pip), cues, live word preview, mic health warnings, menu-bar glyph, media auto-pause (Music/Spotify, off) | settings | S/dictation-options.ts:56,171 | Observed | mac |
| MT035 | Dictation | Continuous hot-mic (silence-sealed utterances) exists, off by default | setting | S/dictation-options.ts:193 | Observed (setting) | local |
| MT036 | Dictation | Speculative pre-decode on pauses is built but SHIPPED OFF | — | M/features/dictation-capture/pre-decode.ts:13 | Observed | local |
| MT040 | Voice actions | One utterance → at most one action from a closed catalogue: open Notes, create note, open Arc, Google search, open X, Photo Booth capture | hold Right Cmd, "open notes" | S/voice/catalog.ts:94 | Observed | mac |
| MT041 | Voice actions | Held chord: read/reversible run at once; create/send/type/delete need a card; any other source always confirms; unknown is refused | — | S/voice/voice-action-policy.ts:20 | Observed | local |
| MT042 | Voice actions | Immediate run also needs signed in, entitled, window visible, no meeting, turn not revoked | — | S/voice/voice-action-policy.ts:41 | Observed | local |
| MT043 | Voice actions | Local grammar in EN/FR/ES/PT strips "Métis", politeness, detects negation; unmatched text goes to a classifier with a 2.5 s deadline; else question → Ask | "don't open notes": cancelled | S/voice/voice-grammar.ts:33,48; M/voice/voice-router.ts:38 | Observed | local/cloud |
| MT044 | Voice actions | Confirm card built from templates and validated args, never from raw transcript; expires 12 s (30 s with assistive tech); bound to SHA-256 of the request; Return ignored for first 300 ms | — | S/metis-command-contract.ts:25; S/command-return-guard.ts:9; specs/computer/spec.md | Observed | mac |
| MT045 | Voice actions | Unverifiable effects are reported as unverified/uncertain, not done; read-back where possible | open X: "handed off" | S/voice/catalog.ts:94 | Observed | local |
| MT046 | Voice actions | Clarification question lives 90 s; gesture binding 120 s; focus restored within 1.5 s | — | M/voice/clarify-protocol.ts:31; gesture-binding.ts:10; confirm-focus.ts:56 | Observed | mac |
| MT047 | Voice actions | Note title ≤120, body ≤2000, query ≤200 chars; bidi/zero-width/control chars rejected | — | S/voice/catalog.ts:23 | Observed | local |
| MT048 | Commands | Separate "command mic": default 8 s, max 15 s, 1.5 s finalisation; PCM in memory, session id, ordered frames | panel mic | R/lib/use-command-mic.ts:134,137; S/command-speech.ts:4 | Observed | local |
| MT049 | Wake | "Hi Métis" session state (idle/waking/listening/executing/deactivating), ends on "thanks"/"stop listening". Fixed name; I found NO always-on wake-word detector | — | S/metis-command-session.ts:9,28; S/voice/voice-grammar.ts:33 | Observed; absence Inferred from grep | local |
| MT060 | Listen | Two independent channels: mic ("you", echo cancel + noise suppression) and system audio ("them", all processing off); mic-only, system-only or both | Start Listen | R/lib/listen-audio-recovery.ts:229; specs/listen FR-7 | Observed | mac |
| MT061 | Listen | macOS system audio is Chromium display-media loopback (no native capture code in the repo); needs Screen Recording | — | M/index.ts:8554; specs/listen FR-8 | Observed | mac |
| MT062 | Listen | Start needs a real user gesture and consent; 2.5 s start watchdog; refused start leaves nothing listening | click Start | R/lib/listen-toggle.ts:15; specs/listen FR-1 | Observed | local |
| MT063 | Listen | Lost track auto-recovers (4 mic attempts, 250 ms device-change debounce, 15 s loopback acquire); "them" silent 20 s and no speech 30 s warnings | unplug headset | R/lib/listen-audio-recovery.ts:433; R/lib/listen.ts:86-87 | Observed | mac |
| MT064 | Listen | Stops on lock, sleep, sign-out; pause keeps tracks, resume continues same meeting; stop flushes tail | lock screen | specs/listen FR-4..6; S/meeting-phase.ts:39 | Documented | mac |
| MT070 | Engines | Parakeet TDT 0.6B int8 via sherpa-onnx (CPU, greedy, 80-dim, 0.5 s tail pad) is the schema default | — | M/parakeet-decode-config.ts:32,48; S/ipc.ts:1167 | Observed | local |
| MT071 | Engines | Empty decode of audible window ≥2.5 s retried with 0.1–0.4 s trimmed from the head | — | M/parakeet-asr-host.ts:68 | Observed | local |
| MT072 | Engines | 3 consecutive Parakeet failures → Whisper for the session; feed timeout 5 s; helper unloads after 90 s idle | — | R/lib/listen-decode-pump.ts:70; M/parakeet.ts:40 | Observed | local |
| MT073 | Engines | Whisper base live (ONNX/WASM via transformers.js, or sherpa tiers base/small/turbo); large-v3-turbo for imports only (≥16 GB and ≥5 GB free) | — | docs/asr/QUALITY.md; S/whisper-device-tier.ts:95-147 | Documented | local |
| MT074 | Engines | Cohere Transcribe 2 **Nano only**, sherpa-onnx int8, ≥8 GB RAM, ≥4 cores, ≥2 GB free; 14 languages; 2–4 threads | pick engine | S/cohere-device-tier.ts:97-170 | Observed | local |
| MT075 | Engines | Apple Speech: SFSpeechRecognizer, on-device forced, one-shot per window via temp WAV, 15 s timeout | pick engine | H:298; M/apple-speech.ts:24 | Observed | mac |
| MT076 | Engines | Voxtral Realtime 4B tier defined (≥16 GB, ≥6 cores); I did not confirm it is selectable for Listen | — | S/speech-hardware-tier.ts:96-140 | Observed (spec only) | local |
| MT077 | Engines | Optional cloud STT with its own consent; on failure falls back once to Parakeet and records the switch point | network loss | S/speech-route.ts | Observed | cloud |
| MT080 | VAD | Turn ends after 0.6 s silence with ≥0.3 s speech; hysteresis 0.012/0.006 RMS with adaptive noise floor; quiet-mic path 0.008 after 0.4 s calibration | stop talking | S/vad.ts:91-135 | Observed | local |
| MT081 | VAD | 6 s hard cap cuts at the quietest 100 ms in the last 1.5 s; tail <0.5 s merged; 0.5 s pre-roll kept | long monologue | R/lib/whisper-worklet-src.ts:36,141 | Observed | local |
| MT082 | VAD | Window gates: RMS ≥0.005, syllabic envelope spread ≥2.5, reject high zero-crossing hiss | fan/music: no captions | S/vad.ts:43; R/lib/whisper-worklet-src.ts:94 | Observed | local |
| MT083 | Audio | Automatic gain to RMS 0.12 (max ×80), never attenuates, noise floor capped under emit gate, soft limiter 0.9 | quiet speaker | R/lib/agc.ts:24 | Observed | local |
| MT084 | Latency | First partial at 640 ms of buffered audio, replaced by final | words appear mid-sentence | S/asr-latency.ts:15 | Observed | local |
| MT085 | Latency | Queue max 32; drop oldest but keep each speaker's latest; stale partials skipped; overflow message shown | slow machine | R/lib/listen-queue-policy.ts:15,47; R/lib/listen-decode-pump.ts:67 | Observed | local |
| MT086 | VAD | Optional Silero gate (skips short/no-speech windows; bypassed for dictation or if model missing). I found no step that ships the model | — | M/silero-vad-gate.ts:8,24 | Observed; not shipped = Inferred | local |
| MT090 | Language | Auto language; a pin or switch needs 2 confirming probes; Whisper waits up to 4 s for a Parakeet probe | bilingual call | R/lib/whisper.worker.ts:82; R/lib/listen-decode-pump.ts:68; S/lang-id.ts:328 | Observed | local |
| MT091 | Vocabulary | Term list ≤128 (built-ins plus user sources), Whisper prompt ≤480 chars/100 tokens, fuzzy/phonetic term corrector for words ≥4 letters | names spelled right | S/asr-vocabulary.ts:14; S/asr-term-corrector.ts:18 | Observed | local |
| MT092 | Speakers | Online clustering of "them": cosine 0.5 threshold, EMA 0.2, max 8, below 0.32 "Unknown speaker" | "Speaker 2" labels | M/speaker-cluster.ts:71 | Observed | local |
| MT093 | Speakers | Named match ≥0.55; "them" matching your own voice ≥0.7 dropped as echo | enrolled names | M/speaker-id.ts:83,91 | Observed | local |
| MT094 | Speakers | Post-stop re-diarisation (pyannote segmentation + embeddings, VBx) and name clues from speech and screen | after meeting | M/speaker-diarization-offline.ts; M/speaker-vbx.ts; S/speaker-name-clues.ts; M/features/speaker-from-screen | Observed (files), algorithm not read | local |
| MT095 | Accuracy | After stop, "careful pass" re-decodes spooled encrypted audio in ≤10 s windows, never replaces with <80 % of words; skips <30 % battery; audio deleted after, max 24 h | Review: "Improving transcript…" | M/careful-pass-runner.ts:30; S/careful-pass.ts:35; docs/asr/QUALITY.md | Documented (WER 7.7 % vs 9.6 %) | local |
| MT096 | Translation | Live translation targets off/en/fr/pt-BR/es | setting | S/live-translation.ts | Observed (constants) | cloud/local |
| MT100 | Ask | Typed/spoken question streams into a markdown card; one provider chain, never parallel; visible failover chip; cancel by id; all aborted at sign-out | ⌘⇧Return | specs/ask FR-1,16-18; S/ipc.ts:190,198; M/ask-stream-registry.ts:14 | Observed | local/cloud |
| MT101 | Ask | Auto routing: cheap model for short asks; stronger for >500 chars, code, engineering/maths/analysis cues; suggestions always cheap | — | S/routing.ts:40,76 | Observed | local |
| MT102 | Ask | Exact arithmetic answered locally with no model | "17% of 230" | S/instant-answer.ts:214 | Observed | local |
| MT103 | Ask | Local cache of general answers: 30 days, 300 entries, 2 MB | repeat question | S/general-answer-cache.ts:20 | Observed | local |
| MT104 | Ask | Stream idle timeout 120 s; rate-limit cooldown 60 s; capability deadlines from 3 s | — | M/llm/shared.ts:109; M/llm/provider-health.ts:36; S/capability-router.ts:46 | Observed | cloud |
| MT105 | Ask | On-device answering: bundled llama-server (Qwen 3.5 0.8B) or Apple `fm serve` (macOS 27+), 15 min idle stop. `fm serve` has no auth on loopback | airplane mode | M/llm/local-runtime.ts:64; M/llm/fm-runtime.ts:1-20 | Observed | mac |
| MT106 | Ask | Transcript context is filled in by main from its own ledger (bounded tail ≤20 000 chars, redacted), not by the UI | — | S/session-context-request.ts:20; R/lib/fact-check-request.ts | Observed | local |
| MT110 | Suggest | Question/objection/decision detection by multilingual lexicon (≤600 chars) | other side asks | S/turn-triggers.ts:25,103 | Observed | local |
| MT111 | Suggest | Auto-answer on detected question, cooldown 8 s (setting 5–120); held in manual mode, quiet policy and per-meeting budget | card appears | R/lib/intervention-flow.ts:31,108; S/ipc.ts:1094 | Observed | local/cloud |
| MT112 | Suggest | Shadow pre-generation when "them" just spoke, adopted only if the snapshot still matches: instant paint | What next | R/lib/intervention-flow.ts:68 | Observed | local/cloud |
| MT113 | Suggest | Optional relevance classifier: 0.85 threshold, 3 s timeout, 275 ms partial debounce, 1.1 s min interval (labelled uncalibrated in the file) | — | S/intervention-contract.ts:43-58 | Observed | cloud |
| MT114 | Coach | Live coach: consent gate, pre-meeting brief, cues, checklist, pace, talk share, scorecard; local reflex on "them" lines; urgent gap floor 1.5 s; brain context budget 350 ms | Coach panel | S/live-coach/reflex.ts:73; R/lib/live-coach/use-live-coach.ts:44; M/features/live-coach/coach-brain-context.ts:3 | Observed (partial read) | local/cloud |
| MT115 | Fact-check | Fixed verdict TRUE/FALSE/MISLEADING/UNVERIFIABLE chip; claim = typed, else last "them" line, else tail; no past-meeting context | button | R/lib/fact-check-request.ts; S/quick-actions.ts:17,34 | Observed | cloud/local |
| MT116 | Quick actions | What next, Explain, Summarize | buttons | S/quick-actions.ts:1,54 | Observed | local/cloud |
| MT120 | Screen | Screenshot + question to a vision model; refused in Private View or without permission; 20 s capture timeout; backoff 6 s→10 min | ⌘⇧S | specs/ask FR-2,3; S/screen-capture.ts:25; M/capture-backoff.ts:16 | Observed | mac |
| MT121 | Screen | Apple Vision OCR in a separate process; 1920 px max edge; only changed tiles re-read; context TTL 12 s | — | M/features/screen-ocr/host.ts:374; native/ocr-core/src/vision_mac.rs:50; native/mac-helper/OcrEngine.swift:110; M/screen-preprocess.ts:178 | Observed | mac |
| MT122 | Privacy | "Hide from screen capture" = window content protection; off by default; dictation HUD always protected | eye toggle | S/window-layering.ts:56,112; M/index.ts:1219 | Observed | mac |
| MT123 | Indicator | Recording dot on the bar/orb, tray recording state, sleep blocked while listening; consent banner never says "listening" before capture | — | R/components/Bar.tsx:732; specs/listen FR-2; S/listen-phase.ts:8 | Observed | mac |
| MT124 | Consent | Optional meeting-chat consent notice; an "I do not consent" reply stops recording | Teams chat | S/recording-consent-notice.ts:20-36 | Observed (copy); wiring not traced | cloud |
| MT130 | Meetings | Each meeting saved as dated Markdown; autosave draft, orphan promoted once at next launch; draft deadline 45 s, save retry ≤30 s | crash then relaunch | specs/meetings FR-1,4; R/lib/draft-autosave.ts:14 | Documented/Observed | local |
| MT131 | Meetings | Recap in spoken language; record of decisions, open questions, actions with transcript-range citations; user edits stored separately | End meeting | specs/meetings FR-8..10; M/features/meeting-record/build-record.ts | Documented | local/cloud |
| MT132 | Meetings | Import audio (durable queued jobs) and .md/.txt/.vtt/.srt history; Teams transcript sync | drop file | specs/meetings FR-12..14; M/features/import/external-history-importer.ts:61; M/teams-transcript-sync.ts | Observed | local/cloud |
| MT133 | Meetings | Meeting detection and smart auto-stop polls every 10 s | — | M/infra/scheduler/smart-auto-stop-poll.ts:31 | Observed | mac |
| MT140 | At rest | AES-256-GCM envelope per transcript; content key wrapped by Keychain or a 0600 key file; optional admin escrow RSA key; on by default | open file: ciphertext | M/transcripts.ts:99-228; M/secrets.ts:15; specs/meetings FR-2 | Observed | mac |
| MT150 | Brain | People/accounts/deals/commitments extracted from meetings by LLM; confidential/personal/recruiting skipped; runs on click or 06/12/18 h slots | Update Intelligence | specs/brain FR-1..3; M/brain/intelligence-index.ts:27; M/brain/ingest.ts | Observed/Documented | local/cloud |
| MT151 | Brain | Keyword recall with FR/EN synonym map, fuzzy match, coverage buckets, recency nudge (TS and Rust twins) | History search | M/brain/recall-ranking.ts:17,239; native/ocr-core/src/recall.rs:265,441 | Observed | local |
| MT152 | Brain | Rust ontology daemon (NDJSON stdio): compile, query, evict, hindsight retain/recall/mental models, YAML export | — | native/ontology-engine/src/main.rs:109-240 | Observed | local |
| MT153 | Brain | Rust OKF organiser writes people/organizations/projects/decisions… Markdown folders | daily | native/okf-organizer/src/main.rs:445 | Observed | local |
| MT154 | Brain | Retention, forget-person, retract-meeting, attention list never auto-resolved | — | specs/brain FR-6,7,16; M/brain/forget-person.ts | Documented | local |
| MT155 | Memory | Remembers only explicit "remember…" statements from the owner's own turn; injected as quoted data | "remember that I…" | M/features/user-memory/user-memory.ts:1-12 | Observed | local |
| MT156 | Memos | Quick voice memo (optionally encrypted) and daily digest of meetings, memos, dictations | button | M/features/memos/voice-memo-store.ts:40; daily-digest.ts:2 | Observed | local |

## 2. Speed numbers ("why it feels fast")

| What | Value | Where |
|---|---|---|
| Hold threshold / latch window / cap | 250 ms / 400 ms / 15 s | S/voice/hold-chord.ts:26-28 |
| Key poll | 40 ms (20–200) | H:96-103 |
| Mic arm on key-down | expires 2 s | S/dictation-hud.ts:45 |
| Pre-roll / arm buffer / warm | 450 ms / 3 s / 8 s | S/dictation-hud.ts:31-39 |
| Audio frame HUD→core | 1024 samples (64 ms), max 4096, 16 kHz | S/dictation-hud.ts:16-30 |
| Seal / recognise timeouts | 1.5 s / 60 s | capture-host.ts:131,133 |
| Session start watchdog / result flash | 5 s / 4 s | dictation-session.ts:145-146 |
| Min speech (dictation) | 200 ms | pcm-turn.ts:12 |
| Hold debounce (gesture layer) | 60 ms | dictation-gesture.ts:32 |
| Paste clipboard restore | mac: helper-owned change count; Windows 120 ms / 600 ms | dictation-insert-win.ts:32-33 |
| Live endpoint silence / min speech | 0.6 s / 0.3 s | S/vad.ts:91-94 |
| First partial / hard window | 640 ms / 6 s | S/asr-latency.ts:15-19 |
| Batch windows | 15 s max, 0.15 s pad, merge gap 0.3 s | S/vad.ts:246+ |
| Parakeet feed timeout / tail pad | 5 s / 0.5 s | listen-stop-controller.ts:29; parakeet-decode-config.ts:32 |
| Stop flush ack | 4 s | listen-stop-controller.ts:30 |
| Voice classify deadline | 2.5 s | voice-router.ts:38 |
| Suggest cooldown / classifier / debounce | 8 s / 3 s / 275 ms | intervention-flow.ts:31; intervention-contract.ts |
| Screen describe debounce / refresh / TTL | 250 ms / 1 s / 12 s | M/screen-preprocess.ts:175-178 |
| PROPOSED budgets (not measured) | first partial p95 ≤1 s; useful suggestion p95 ≤2.5 s | S/responsiveness-budgets.json |

"Latency budgets from tests": the two hold-to-talk perf tests (M/features/dictation-capture/release-latency.perf.test.ts, M/voice/voice-latency.perf.test.ts) only run when given a model and WAV, and record keyDownToArm, holdToCapturing, releaseToText, releaseToAnswer. I found no asserted ms ceiling in them. The enforced numbers are the constants above.

The real reasons it feels fast: mic armed on key-down; pre-roll; model warmed on turn begin and kept 60–90 s; 640 ms partials; 0.6 s endpoint; shadow suggestion generated before it is asked for; arithmetic and cache answered without a model.

## 3. State machines

**Chord recogniser** (S/voice/hold-chord.ts): idle →(chord down, clean) pending →(250 ms) armed →(key up | 15 s) idle/blocked, emits released. pending →(early release) idle and remembers tap; idle →(press ≤400 ms after tap) latched →(press | other input | cap) blocked. armed →(other key/modifier) blocked, emits aborted. any →(dirty press) blocked →(all up) idle.

**Dictation** (dictation-session.ts:53): off ⇄ idle. idle →(armed/latched: gates pass, target bound) starting →(mic capturing, else 5 s watchdog → failed) listening →(release | 15 s | latch end) thinking →(text, pipeline, target re-verified twice) inserting → done | failed →(4 s) idle. Esc, focus change, lock, sleep, sign-out, meeting start → cancel; late results discarded. Capture host inside it: opening → recording → sealing → recognizing → done.

**Voice action** (S/voice/voice-turn.ts:28): off|idle → listening → thinking → {ask: idle | proposing → confirming → executing | run: executing} → done | failed | uncertain → idle. Every revocation ends the turn synchronously.

**Listening** (S/meeting-phase.ts:39): idle|drained → admitting → capturing ⇄ paused → stopping → drained → idle. Banner projection (S/listen-phase.ts:8): idle → awaiting-consent → admitting → listening | failed. Review (R/lib/meeting-session.ts): idle → live → stopping(recap armed|cancelled|handed-off) → review → retired; epoch counter discards stale async work.

**Per audio channel**: resample 16 kHz → AGC → (spool) → ring buffer → VAD: idle → speech → partial at 640 ms → emit on endpoint / short-reply pause / 6 s cap → gates → queue → decode → text filters → language probe + speaker label → transcript line.

**Answering**: trigger (typed | shortcut | voice "ask" | detected question | button) → [instant arithmetic | cache hit] else plan tier/provider → context assembled in main → stream deltas → done | cancelled | error → failover to next provider (one at a time). Ambient path: detected question → mode/budget/cooldown/quiet checks → adopt shadow | generate | hold | stale-drop.

## 4. Field Guide 0.2.0 match

| Field Guide feature | Verdict | Métis evidence and gap |
|---|---|---|
| Hold to talk (Ctrl+Shift+Space note / D field / T to-do) | **Close** | Hold engine and field insertion are stronger (S/voice/hold-chord.ts:26; H:1568). Chords are modifier-only, so Ctrl+Shift+Space is not expressible. No "quick note with Undo save" or "to-do draft" destination; create-note exists only as a voice action into Apple Notes (S/voice/catalog.ts:94). Cap 15 s vs 30 s |
| Listen (consent, local mic dictation, no stored audio, VTT/SRT/TXT/MD import, review, playback) | **Close, mostly superset** | Live mic + system audio (specs/listen), import (external-history-importer.ts:61), review/record (specs/meetings). Differs: stores temporary encrypted audio by default. **Playback (TTS) of notes and briefings: nothing** (no speechSynthesis/AVSpeech found) |
| Writing Voice profile (≤12 own notes, Adapt draft) | **Nothing** | Only a fixed house writing-style block (S/prompts.ts:127); "voice profile" in M/speaker-id.ts:217 means speaker voiceprint |
| Mac assistant with wake name (chosen name, Listen once, move window, undo, history, 30 s expiry, 5 languages) | **Close** | Hold-to-command + grammar + confirm card (S/voice/*). Name fixed "Métis" (voice-grammar.ts:33), no user choice; no window move/undo; proposal TTL 12/30 s; grammar EN/FR/ES/PT, no Italian |
| Cohere and Apple speech | **Close** | Both present: Cohere **Nano only** (S/cohere-device-tier.ts:139; no 2B), Apple SFSpeechRecognizer (H:298). No "import verified model files" UI confirmed |
| Recall weights and live briefs | **Close to nothing** | Keyword recall with fixed weights (M/brain/recall-ranking.ts:239); no user sliders for keywords/meaning/relationships/timing. Coach has pre-meeting briefs (M/features/live-coach/brief-service.ts) but not saved-question-rerun briefs (nothing found) |
| Background sync (Mail, Calendar, Notes, Messages, folders, exports, intervals) | **Nothing comparable (small overlap)** | Only agenda sync of Outlook/M365 (M/brain/agenda-memory.ts:1022), Teams transcripts, brain connectors. No Apple-app/iMessage/watched-folder sync found |
| Quick capture (⌘N; note/link/photo/file/audio) | **Close (voice memo only)** | M/features/memos/voice-memo-store.ts:40, composer attachments. No ⌘N note/link/camera sheet with workspace destination found |

## 5. Port plan

### Reusable as-is (Rust)
- native/ontology-engine (main.rs, ontology.rs, hindsight.rs, json.rs): zero dependencies, about 4.9k lines. Library-ise or keep as child binary. Mercury already has crates/workspace-core/src/hindsight.rs, so merge, don't duplicate.
- native/okf-organizer/src/main.rs (835 lines, zero deps).
- native/ocr-core/src/{engine,tile,cache,preprocess,vision,vision_mac,recall,audio}.rs: no napi references. Drop lib.rs (napi). vision_mac uses objc2 FFI (unsafe): belongs in crates/macos-bridge, not a forbid(unsafe_code) crate. recall.rs duplicates Mercury search; take the ranking ideas.
- Each Cargo.toml says license "UNLICENSED" although the repo root is MIT: owner should align before copying.

### Reusable Swift (into crates/macos-bridge)
- H: watch-modifiers (:255), ax-focus-snapshot/ax-insert (:1063-1697), transcribe (:298), watch-frontmost (:174), activate-pid, tcc-status (:865), automation-ask, calendar-* (:986). Self-contained subcommand CLI. Not needed: supervise, stall-watch, stat-flags.
- native/mac-helper/OcrEngine.swift (change-detecting Vision OCR; pick this or ocr-core, not both).
- Mercury rule says no Node/Python sidecars; a Swift helper binary is allowed only if the owner accepts a child process inside the macos-bridge design.

### TypeScript logic to port (port the tests with it)
Order: (1) S/voice/hold-chord.ts + modifier-mask.ts + M/voice/chord-watcher.ts; (2) S/vad.ts, R/lib/agc.ts, R/lib/whisper-worklet-src.ts windowing, S/asr-latency.ts, listen-queue-policy.ts; (3) dictation-session + capture-host state machine; (4) dictation pipeline files in M/features/dictation; (5) voice-grammar, catalog, voice-action-policy, voice-router, confirm card binding; (6) listen session/phase, engine fallback, language probe; (7) speaker-cluster/speaker-id; (8) routing, instant-answer, turn-triggers, intervention flow; (9) transcript envelope format; (10) recall ranking, user memory. Coach and brain are last and large.
Non-test TS size (wc, includes comments): dictation 12.9k, capture 2.0k, voice 4.8k, renderer listen*.ts 8.6k, coach 8.8k, brain 24.7k, llm 6.1k, speaker 6.0k. Most is not needed for a first parity.

### Must be written new (no code to port)
- System-audio capture (Core Audio process tap or ScreenCaptureKit) and mic capture with echo cancellation (Voice Processing IO). Métis gets both from Chromium.
- Speech engine host in Rust (sherpa-onnx C API bindings for Parakeet/Cohere/speakers; whisper via sherpa or whisper.cpp). Binding choice not evaluated here.
- HUD / overlay NSPanel, content protection, tray.

### Models and licences
Licence column = what the repo states; I verified none upstream.

| Model / runtime | Source pinned in repo | Stated licence | In THIRD_PARTY_NOTICES? | Verdict |
|---|---|---|---|---|
| Parakeet TDT 0.6B v3 int8 | scripts fetch `csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra-int8` (resources/asr-source-pins.json) into a "v3" folder | CC-BY-4.0 (notice) | yes | usable with attribution. **Mismatch**: notice describes "v3" upstream conversion, pin is an "ultra" repo: check before reuse |
| Whisper base (ONNX) | Xenova/whisper-base | Apache-2.0 | yes | usable |
| Whisper large-v3-turbo | onnx-community | Apache-2.0 | yes | usable |
| Whisper sherpa tiers base/small/turbo | csukuangfj/sherpa-onnx-whisper-* | not stated per file | no | check |
| Cohere Transcribe 2 Nano int8 | Sporer/sherpa-onnx-cohere-transcribe-2.0-nano-int8 | Apache-2.0 (code) | **no** | third-party conversion; verify upstream Cohere licence |
| Voxtral Mini 4B Realtime GGUF | ggml-org | Apache-2.0 (code) | **no** | verify |
| superwhisper s1-mini GGUF (text cleanup) | superwhisper/s1-mini-GGUF | Apache-2.0 (code, S/speech-hardware-tier.ts:178-192) | **no** | verify upstream before reuse. Note: published by superwhisper, whose app is also under study; use only the openly licensed weights, nothing from their app |
| Speaker embedding CAM++ (3D-Speaker, en VoxCeleb) | csukuangfj/speaker-embedding-models | none stated | **no** | do not call reusable until checked |
| pyannote segmentation 3.0 (ONNX) | csukuangfj/sherpa-onnx-pyannote-segmentation-3-0 | none stated | **no** | same |
| Silero VAD | path only, no pin found | none stated | **no** | same |
| Qwen3.5 0.8B GGUF + mmproj | Unsloth conversion | Apache-2.0 | yes | usable (Mercury has its own model policy) |
| llama.cpp b9957 | ggml-org | MIT | yes | usable |
| sherpa-onnx / onnxruntime | npm deps | not listed (ONNX Runtime Web MIT listed) | partial | add notices for Rust build |
| Apple Speech / Vision / fm | OS | OS terms | n/a | nothing to ship |
R/lib/DINGGAO-LICENSE.txt is an MIT notice (with a scope note) for third-party UI code; not needed for this port.

### Conflicts with Mercury's AGENTS.md to settle before porting
- Apple Speech path writes each window to a plaintext temp WAV (M/apple-speech.ts). Better: feed buffers to SFSpeech directly.
- File-backend master key (userData/secret-key.bin) conflicts with "Keychain with AES fallback" intent; decide.
- Admin escrow key, cloud STT, Dust/CRM routes, telemetry-like operator code: out of Mercury's scope.
- `fm serve` is unauthenticated on loopback.
- Metis voice actions write to Apple Notes; Mercury's connectors are read-only on Apple databases (writes via AppleScript/AX are a separate decision).

### Hardest parts
1. Native dual-channel capture with echo cancellation, device-change and sleep recovery (nothing to port).
2. Safe insertion into other apps (Accessibility quirks per app); the Swift exists but needs TCC grants and a stable signature (Field Guide says the build is not notarised, so grants may not persist).
3. Real-time pipeline tuning: VAD, AGC, windowing and engine retries are calibrated against each other; port with the fixtures or lose quality.
4. Speech engines in pure Rust bindings, including Cohere and diarisation, plus model download/verify.
5. Lifecycle/authority races (leases, revocation, epochs) spread across many files.
6. Live coach and brain: large, coupled to Mantu concepts.

## Limits
Voice turn 15 s; command speech 15 s (default 8 s); Listen window 6 s; utterance 4000 chars; classifier text 500; transcript context ≤20 000 chars; vocabulary 128 terms; snippets and links 50 each, spoken rules 100; speakers 8; meeting-audio spool 1.5 GB and 24 h; answer cache 300 entries/2 MB/30 days; proposals 12 s (30 s assistive).

## Not established
- Measured latency or accuracy on any machine (no runs; WER figures are the repo's own claim).
- An always-listening wake-word detector (grep for wake word/name found only text stripping and a lease type).
- Writing-style profile, TTS playback, user-adjustable recall weights, saved live briefs, Apple/iMessage/folder background sync (grep, names listed above; not an exhaustive read of 380k lines).
- Whether Voxtral and s1-mini are reachable from the shipped UI; whether Silero model is packaged; whether meeting consent-chat wiring is live.
- Inner workings of post-stop diarisation, live coach engine, brain ingest, recap generation (files and specs only).
- That the Field Guide describes any code at all: its Mercury 0.2.0 code is not in mercury (a filename grep shows only seed/meetings/hindsight hits).
