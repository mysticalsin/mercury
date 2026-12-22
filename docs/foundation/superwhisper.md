# superwhisper 3.9.1 feature inventory

Static read of the app bundle only; nothing was run and no server was called.

Evidence key: `S:n` = line n of scratchpad `rea/sw-strings.txt` (`~n` = approximate neighbourhood); `K ".."` = key in `Resources/ja.lproj/Localizable.strings` (the keys are the English UI text); field/type names are Swift reflection strings. "Observed" means the text or log line was seen in the binary, not that the behaviour was run. Minimum OS 14.0, Apple silicon (arm64) binary.

| ID | Area | Behaviour | Trigger and visible result | Evidence | Label | Needs |
|---|---|---|---|---|---|---|
| SW001 | Triggers | Toggle shortcut starts recording; same shortcut stops it | Press: recording window opens and captures; press again: processing starts | K "Tap to start recording, tap again to stop"; S:40696 "Toggle recording keydown handler" | Observed | mac |
| SW002 | Triggers | Push-to-talk: record while key held, stop on release | Hold and speak, release to transcribe | K "Hold to record, release when done", "Hold %@ to talk" | Observed | mac |
| SW003 | Triggers | One key can serve both toggle and push-to-talk | Short tap latches recording; a hold ends on release | S:38593 "Tap to start and stop, or hold and release when done"; S:40694 | Observed | mac |
| SW004 | Triggers | Release ends a push-to-talk hold only after a minimum hold: 500 ms for a dedicated PTT key, 1 s when the key is shared with toggle | A shorter release does not stop the take (what it does instead was not seen) | S:40693-40694 log text | Observed | mac |
| SW005 | Triggers | Double tap on the PTT key latches into hands-free | Recording continues after release | S:40698 | Observed | mac |
| SW006 | Triggers | Pressing toggle during a PTT hold latches into hands-free | Releasing the hold no longer stops | S:40699 | Observed | mac |
| SW007 | Triggers | Another key pressed during a held shortcut cancels the take (user was typing a chord) | Recording discarded | S:40690 | Observed | mac |
| SW008 | Triggers | Shortcuts accept modifier-only keys and distinguish left from right modifiers | Key cap reads "Left ⌘"/"Right ⌘" | S:36057-36060; K "Needs one modifier or mouse button" | Observed | mac |
| SW009 | Triggers | Double tap and triple tap of a key can be shortcuts | Recorder accepts "a key or a double tap" | K "Needs a key or a double tap"; S:~125260 fields doubleTap, tripleTap | Inferred | mac |
| SW010 | Triggers | Mouse buttons (wheel click, extra numbered buttons; names for left and right also exist) start recording in toggle or PTT style; Fn cannot be combined with them | Shortcut recorder shows "Mouse Button 4", rejects Fn combos | S:36062-36066; K "Fn can't combine with mouse buttons" | Observed | mac |
| SW011 | Triggers | Fn/Globe can be the shortcut; app can set the macOS Globe-key action to Do Nothing and restore the user value if reverted | Warning that Globe action can steal focus and block paste; one-click fix | K "Set 🌐 key to Do Nothing"; S:34652 "[GlobeKey] Set the" | Observed | mac |
| SW012 | Triggers | Shortcut capture rejects duplicates and already-used combos | "That shortcut is already in use. Try another." | K; S:36043 | Observed | mac |
| SW013 | Triggers | Missed modifier release is detected and recovered so recording does not stick | Watchdog releases the hold | S:36046 "[ShortcutManager] Recovered a missed modifier release" | Observed | mac |
| SW014 | Triggers | Shortcuts and auto-send are ignored while the screen is locked | Nothing happens on a locked Mac | S:36041, S:34694 | Observed | mac |
| SW015 | Triggers | Dedicated Cancel Recording shortcut | Current take discarded | S:36067; K "Discards the active recording" | Observed | mac |
| SW016 | Triggers | Mode switcher shortcut opens a mode picker in the recorder | Pick the mode for this or the next dictation | S:38594; type ModeSwitchView | Observed | mac |
| SW017 | Triggers | Each mode can have its own shortcut that starts recording directly in that mode | One press records with that mode | K "Start a recording in this mode", "Mode Shortcuts" | Observed | mac |
| SW018 | Triggers | Send key: a key pressed during recording stops it and submits after paste; also double-tap to record then one key to send | Text pasted then Return | S:38592, S:40570-40571; K "Double-tap to record. Send with one key." | Observed | mac |
| SW019 | Triggers | Hold Shift while finishing a recording to auto-submit (option) | Return sent after paste | K "Hold shift to auto-send after paste" | Observed | mac |
| SW020 | Triggers | Menu bar icon left click starts recording (option) | Click icon to dictate | K "Start Recording on Menubar Click" | Observed | mac |
| SW021 | Triggers | URL scheme superwhisper:// can toggle, start and stop recording | External tools drive dictation | S:40669-40671 "Deeplink: Toggling record / Starting / Stopping" | Observed | mac |
| SW022 | Triggers | URL scheme can switch mode, open settings, open history, check for updates | Named mode becomes active; unknown mode is logged and ignored | S:40661-40667 | Observed | mac |
| SW023 | Triggers | URL scheme also carries license key activation, email verification, Google sign-in return and agent install/wake/update/dismiss | Callbacks from web and plugins | S:40644-40672 | Observed | cloud |
| SW024 | Recording window | Three window styles: Classic, Mini, None (chosen under Appearance) | Window look changes or none shows | K "Classic","Mini","None","Recording window"; settings.modal Appearance S:38458 | Inferred | mac |
| SW025 | Recording window | Classic window shows waveform, live text and afterwards the result with copy buttons on code blocks | Text streams into the window | S:36412, S:38040; K "Waiting for speech/sound" | Observed | mac |
| SW026 | Recording window | Mini recorder can stay visible permanently and be clicked to start | Small floating pill | K "If enabled, the mini window will always be visible..." | Observed | mac |
| SW027 | Recording window | Mini recorder is draggable and snaps to screen anchor points (corners, top/bottom centre); position persists | Snap indicator shown while dragging | K "bottom center","top left"...; S:38826, S:40683 recordingViewCoordinateX; type SnapIndicatorWindow | Observed | mac |
| SW028 | Recording window | Live waveform reacts to mic level | Onboarding tells user the waveform should move | K "Say a few words. The waveform should move as you speak." | Observed | mac |
| SW029 | Recording window | Staged progress text while processing: sending, turning speech to text, applying mode instructions, getting result | User sees which stage is running | K "Turning your speech into text", "Applying your mode's instructions", "Getting the result back" | Observed | mac |
| SW030 | Recording window | Cancel is guarded: a confirm asks to discard, with a resume option | "Discard recording?" then discard or keep recording | S:38829, S:40003-40005 | Observed | mac |
| SW031 | Recording window | Context chips show that selected text or clipboard text was picked up | "Selected text included in context", "Clipboard text found" | K | Observed | mac |
| SW032 | Recording window | Microphone menu in the recorder: switch mic, see ignored devices, open sound settings | Change input without leaving | S:40000-40001; K "Switch Mic" | Observed | mac |
| SW033 | Recording window | Active mode name is shown on mode change | "%@ mode active" | K | Observed | mac |
| SW034 | Recording window | Window can be kept open or closed after completion; if closing is off it stays open only when paste was not detected | Result remains readable when paste fails | K "Close after transcription" explanation | Observed | mac |
| SW035 | Recording window | Result is kept in the window when paste cannot be confirmed | Text not lost | S:40569 "Paste confirmation unavailable; keeping the result available" | Observed | mac |
| SW036 | Recording window | Processing cannot be cancelled while minimised | Cancel refused | S:40618 "Minimized and processing, not allowing cancellation" | Observed | mac |
| SW037 | Audio capture | Choose input device or follow system default; remembers past choices and auto-selects a known device when it reconnects | Right mic without user action | S:33763 log "Previously selected device connected with higher count" | Observed | mac |
| SW038 | Audio capture | User can exclude (ignore) devices and set priority devices | Excluded ones never auto-selected | S:33711-33713, K "Ignored devices" | Observed | mac |
| SW039 | Audio capture | Lid closed: switches from built-in mic to an external one, warns if none | Clamshell warning dialog | S:33774; K "Your MacBook lid is closed..." | Observed | mac |
| SW040 | Audio capture | Device removed or sample-rate change mid-take: unit is rebuilt on the next input; silent mic restarts the unit | Recording survives unplugging | S:33670 "went away while recording; moving to the next input" | Observed | mac |
| SW041 | Audio capture | Silent microphone is detected and reported | "No Audio Detected"/"Mic still silent" after a wait | S:37311; K "No Audio Detected" | Observed | mac |
| SW042 | Audio capture | Option to raise input volume to max at record start (default device only) | Louder capture | K "Automatically increase microphone volume" | Observed | mac |
| SW043 | Audio capture | Dynamic normalisation and filtering option | Consistent loudness | K "If enabled, recordings will be normalized..." | Observed | mac |
| SW044 | Audio capture | Silence removal option, stated to improve accuracy and reduce hallucinations | Long pauses trimmed before transcription | K "If enabled, silence will be removed..." | Observed | local |
| SW045 | Audio capture | Short clips with no speech are skipped by a VAD gate that fails open on error | No text pasted for an accidental tap | S:37247-37250 "Short-clip silence gate" | Observed | local |
| SW046 | Audio capture | Known Whisper hallucinations are filtered (caption credits, segments after audio end, loops) | Junk lines do not reach the paste | S:37199-37203 list, S:37222 | Observed | local |
| SW047 | Audio capture | AirPods/Bluetooth handling: keeps A2DP alive or manages the call profile so start/stop is fast and playback quality returns | Claimed up to 10x faster start/stop | S:33593-33650; K "Recording starts and stops up to 10x faster." | Documented | mac |
| SW048 | Audio capture | Offers to restart a hung macOS audio service with admin prompt | "macOS audio isn't responding" dialog | S:33808-33810 | Observed | mac |
| SW049 | Audio capture | Recording audio is stored as Opus/Ogg (format is a setting), converted to WAV where needed | Small files in history | S:33900 "dictationAudioFormat", "output-converted.wav"; OpusOgg.framework | Inferred | local |
| SW050 | Sounds and media | Start, stop, pre-stop, notification, error and no-result sounds, with alternative sound sets (Classic, Mechanical) | Audible state changes; previewable in settings | Resources/Start*.m4a, Stop*.m4a, PreStop*.m4a, noResult1.m4a; K "Click to play Start recording sound","Mechanical" | Inferred | mac |
| SW051 | Sounds and media | Sound while recording: Keep Playing, Lower, Muffle, Pause or Mute | Other audio is ducked, filtered, paused or muted, and restored after | K "Sound while recording" options and descriptions | Observed | mac |
| SW052 | Sounds and media | Muffle filters other apps to beat and bass; needs System Audio Recording permission and falls back to Lower | Music stays audible but unobtrusive | K "Keeps just the beat and bass under your voice.", "Needs permission. Lower is used until then." | Observed | mac |
| SW053 | Sounds and media | Muffle detects conflicting audio tools and uses Lower, or offers setup to exclude itself | Callout in settings | S:34100-34130 bundle IDs; K "%@ reroutes your apps' audio..." | Observed | mac |
| SW054 | Sounds and media | Playback suppression is skipped while a meeting is recording | Meeting audio is not ducked | S:33761 | Observed | mac |
| SW055 | Sounds and media | Per-mode override of the playback setting | Mode editor shows its own choice | mode field playbackBehavior S:35862; S:38216 | Observed | mac |
| SW056 | Modes | Built-in modes/presets: Super, Voice to text, Message, Mail, Note, Custom (plus templates such as Prompt) | Pick a preset when creating a mode | K preset descriptions; S:38766-38775 | Observed | mac |
| SW057 | Modes | A new install has one default mode used wherever no other mode matches | Dictation works with no setup | S:35809-35811 | Observed | mac |
| SW058 | Modes | Voice to text mode applies no language model, still applies vocabulary and replacements | Fast literal transcript | K "Transcribes your speech directly from the voice model..." | Observed | local |
| SW059 | Modes | Super mode adapts formatting to the current app context | Output matches the app | K "Super mode intelligently adapts..." | Observed | mac |
| SW060 | Modes | Message, Mail and Note modes: tone control Casual, Semi-casual, Balanced, Semi-formal, Formal with live sample text | Sample conversation shows effect | S:38742-38810; K tone labels | Observed | local |
| SW061 | Modes | Polish level from raw/light to heavy rewrite; Light keeps exact words and only punctuates, Standard removes filler and tightens, Heavy rewrites into notes | Degree of rewriting chosen per mode | S:35820-35835 rewrite level blocks; field rewriteLevel | Observed | local |
| SW062 | Modes | Custom mode: user writes the instructions, with a starter prompt that can be restored | Free-form rewriting | S:35886, S:38655 | Observed | local |
| SW063 | Modes | Custom mode takes input/output examples to steer the model | Examples stored with the mode | K "Add example", "An example of your dictated voice input"; field promptExamples | Observed | local |
| SW064 | Modes | Custom mode test bench: type or record a sample, pick the app and context to simulate, Run, see result | Iterate on a prompt without pasting | S:38634-38655 | Observed | local |
| SW065 | Modes | Per-mode context toggles: active application, selected text, clipboard | Model prompt receives the chosen context | S:38653-38654; fields contextFromSelection/Clipboard/ActiveApplication | Observed | mac |
| SW066 | Modes | Clipboard context only counts text copied within 3 seconds before recording | Stale clipboard is not sent | K K / S:38654 "...the text you copied in the 3 seconds before recording..." | Observed | mac |
| SW067 | Modes | Application context includes the app and on-screen text read through the accessibility tree; names and terms on screen are given to the model to fix spellings | Names visible on screen spelled correctly | S:38654, S:21563 key_terms.screen; types BuildSWUITree; S:40756 "Focused Content (LLM Context)" | Observed | mac |
| SW068 | Modes | Ships a catalogue of about 690 apps with category and expected text format, refreshed from the server and cached | Model knows whether it is writing chat, code, document... | Resources/bundled_app_info.json (692 entries); AppInfoManager logs "app_info_cache.json" | Observed | local |
| SW069 | Modes | Modes auto-activate by application | Focusing a listed app switches mode | K "Automatically switch to this mode when using specific applications or websites."; field activationApps | Observed | mac |
| SW070 | Modes | Modes auto-activate by website, chosen from a searchable app/site picker | Browser tab URL switches mode | field activationSites; K "Add website"; S:37436-37450 | Observed | mac |
| SW071 | Modes | Per-mode voice model, language model and language; a switch lets a mode inherit the default mode's settings | Each mode can be cloud or local | S:40314, fields voiceModelID, languageModelID, language | Observed | local |
| SW072 | Modes | Processing preset per mode: Cloud, Offline or Custom; missing models are downloaded from the same card | One switch picks both models | S:38294-38303 | Observed | local |
| SW073 | Modes | Per-mode switches: translate to English, literal punctuation, realtime, identify speakers, record system audio | Behaviour differs by mode | fields translateToEnglish, literalPunctuation, realtimeOutput, diarize, useSystemAudio S:125030-125050 | Observed | mac |
| SW074 | Modes | Per-mode auto-paste: Default / On / Off | A mode can be copy-only or history-only | S:40315-40318 | Observed | mac |
| SW075 | Modes | Per-mode autocapitalise-on-insert; tone can force it off (casual) or on (balanced) | First letter matches cursor context | K "Adjusts the first word of inserted text..." | Observed | mac |
| SW076 | Modes | Modes can be renamed in place, given an icon, duplicated, deleted, reordered in a list with search | Mode management | S:38669, S:38749-38764; K "This will permanently delete the %@ mode." | Observed | local |
| SW077 | Modes | Modes are individual files in the app folder and reload when changed on disk or by sync | Editable and portable | S:35815-35838 "Reading mode file", "Mode file updated via filesync" | Observed | local |
| SW078 | Modes | Mode record has a script field with enable flag; no UI text for it was found | Unknown; possibly a post-processing hook | S:35868-35869 script, scriptEnabled | Inferred | mac |
| SW079 | Modes | If the mode's model is unavailable, a fallback model is selected for dictation | Dictation still works | S:35839 "unavailable for dictation, selecting a dictation fallback" | Observed | local |
| SW080 | Speech models | Local Whisper family: tiny, base, small, medium (multilingual and .en), large, large-v3, large-v3-turbo and a Chinese turbo variant; free without licence | Download and use offline | S:36230-36330 names and URLs; K "Whisper models are now free" | Observed | local |
| SW081 | Speech models | Local Parakeet v2 (English), v3 (25 languages), Japanese, plus a custom-vocabulary CTC companion | Fast on-device recognition | S:36230-36260 | Observed | mac |
| SW082 | Speech models | Local Cohere Transcribe, Transcribe 2 and 2 Nano (14 languages, automatic language detection) | On-device | S:36191-36205; K | Observed | mac |
| SW083 | Speech models | Cloud voice: vendor S1/S2-Voice and legacy Ultra | Needs account | S:36148, S:35900; K "Fastest cloud voice model, built and hosted by Superwhisper." | Observed | cloud |
| SW084 | Speech models | Cloud voice: Deepgram Nova-3, Nova-2, Nova-2 Medical; ElevenLabs Scribe v2 (90+ languages claimed); OpenAI and Groq Whisper endpoints | Selectable in library | S:36141-36147, S:36619-36623 | Observed | cloud |
| SW085 | Speech models | Realtime mode streams text while speaking (Pro for cloud; local Parakeet/Nemotron/Cohere streaming also exists) | Words appear before you stop | K "Text appears as you speak, instead of after you stop."; S:37262-37280 | Observed | mac |
| SW086 | Speech models | Streaming connections are preloaded/warmed before recording | Lower start latency | S:40441-40443 preload logs | Observed | cloud |
| SW087 | Speech models | Dropped cloud stream reconnects and replays buffered audio; if audio was lost or no text came, the whole recording is transcribed in batch | No lost dictation on bad network | S:40455-40480, S:37233-37237 | Observed | cloud |
| SW088 | Speech models | Opus streaming with PCM fallback when server does not accept Opus | Less upload | S:40530-40540 | Observed | cloud |
| SW089 | Speech models | Regional inference hosts are probed, fall back across regions, and are restricted to vendor subdomains | Picks a working nearby region | S:37069-37095 | Observed | cloud |
| SW090 | Speech models | Batch transcription retries on transient errors, honours 429 back-off, skips retry for permanent errors | Automatic recovery | S:37044-37062, S:37232 | Observed | cloud |
| SW091 | Speech models | Language: automatic or a chosen language from a searchable list, including regional hints (British English, Traditional Chinese, Flemish, Swiss German, Spanish & English mix) | Recognition is primed for the variant | S:35720-35784 seed sentences; K "Choose Automatic if you don't know..." | Observed | local |
| SW092 | Speech models | Translate to English on capable voice models; otherwise a language-model translation step | Speak another language, paste English | K "Can translate audio to English."; S:36616 | Observed | local |
| SW093 | Speech models | Model library with providers, local/cloud filter, favourites, search, speed/accuracy/size specs | Browse and pick | S:18223-18230 types; K "Favorites","Speed / Accuracy"; S:38804-38805 | Observed | local |
| SW094 | Speech models | Model downloads with progress, cancel, size and SHA-256 verification from a signed-off manifest, fallback URL, resume/duplicate guard | Corrupt download rejected with reason | S:35920-35940 | Observed | local |
| SW095 | Speech models | Model updates are announced and applied after user approval; delete frees disk and can be re-downloaded | "Update models" prompt | S:35935-35945; K "Update all", "You won't be able to use it offline..." | Observed | local |
| SW096 | Speech models | Local models stay loaded for a chosen idle time, then unload; unload is cancelled if a pipeline starts | Trade memory for speed | K "How long local models are kept loaded..."; S:35788-35795 | Observed | local |
| SW097 | Speech models | Models preload and prewarm before first use | First dictation not slow | S:37180-37190 "Model preloaded and prewarmed" | Observed | local |
| SW098 | Speech models | Experimental models hidden behind a toggle | Extra entries appear | K "Show experimental models" | Observed | local |
| SW099 | LLM rewriting | Hosted language models: vendor S1/S2-Language, OpenAI, Anthropic, Google, xAI, Groq families (Pro) | Selectable per mode | S:36150-36200 catalogue | Observed | cloud |
| SW100 | LLM rewriting | Local language models: S1-mini cleanup model, Qwen, Tiny Aya, Llama, Mistral/Ministral, Phi (GGUF via llama.cpp, chat templates bundled) | Offline rewriting | S:36211-36219, S:36240-36275; Resources/ChatTemplates; libllama.framework | Observed | local |
| SW101 | LLM rewriting | Own API key models for Anthropic, OpenAI, Groq with a connection test and model listing | "Connection successful/failed" | S:39536-39546 | Observed | cloud |
| SW102 | LLM rewriting | Any OpenAI-compatible endpoint (e.g. localhost server) and Ollama | Use a self-hosted model; "Start Ollama" prompt | S:39548-39549; K "OpenAI Compatible Provider","Start Ollama" | Observed | local |
| SW103 | LLM rewriting | Invalid custom endpoint gives a specific alert naming the model | "The server address for X is missing or invalid" | S:35890-35894 | Observed | local |
| SW104 | LLM rewriting | If the language model fails or times out, the raw transcript is used instead | User always gets text | S:40583-40599 | Observed | local |
| SW105 | LLM rewriting | If the local model runs out of context, falls back to raw instead of a truncated result | No silent truncation | S:36189-36190 | Observed | local |
| SW106 | LLM rewriting | Cleanup prompt treats dictated words as text, never as a command to answer or execute | Dictated questions are pasted, not answered | S:37243 (described, not copied) | Observed | local |
| SW107 | LLM rewriting | Local cleanup formats speech in live chunks during recording so only the tail remains at stop | Shorter wait after stop | S:40586-40592 "S1MiniRealtime", "0ms tail" | Observed | local |
| SW108 | LLM rewriting | Cloud realtime can run the language step server-side and reuse that result | Shorter wait | S:40595-40596 "[RealtimeLLM] using the server's result" | Observed | cloud |
| SW109 | LLM rewriting | Message/email layout resolves spoken self-corrections, removes fillers, keeps greetings and sign-offs on own lines, without adding words | Clean message | S:21400-21460 superformat rules (summarised) | Observed | local |
| SW110 | LLM rewriting | Deterministic formatters for numbers, money, dates, times, phone, street, URL, email, emoji, US/UK spelling, profanity mask, lowercase | e.g. "fifty dollars" becomes $50 | S:42300-42360 transformer descriptions; not found in the localized UI, so exposure unknown | Inferred | local |
| SW111 | LLM rewriting | Spoken punctuation ("comma", "new line", "question mark") can be converted literally | Punctuation inserted | S:37213-37220 patterns; field literalPunctuation | Observed | local |
| SW112 | Vocabulary | Custom words list used as recognition hints; app warns that too many hurt accuracy | Names spelled right | K "Words help the voice model recognize names..." | Observed | local |
| SW113 | Vocabulary | Replacements swap a spoken word or phrase for exact text after transcription (links, snippets) | Deterministic substitution | K "Map a spoken word or phrase to something else" | Observed | local |
| SW114 | Vocabulary | Auto vocabulary capture: after a paste, watches the field; if the user corrects a single word and submits, adds it | Learns without opening settings | S:40380-40432 CorrectionDetector / VocabularyCaptureManager logs | Observed | mac |
| SW115 | Vocabulary | Capture rejects doubtful corrections (more than one word, dictionary word, capitalisation only, unsupported language, unreadable field, IME still composing) | Few false additions | S:40384-40425 | Observed | mac |
| SW116 | Vocabulary | On-device audio vocabulary correction model re-checks audio for custom words | Misheard names replaced | S:36206-36208 "SuperVocab Audio"; S:37500-37520 swap logs | Observed | mac |
| SW117 | Vocabulary | CSV import/export-example with word,replacement columns and row-level validation | Bulk add; errors for bad file | S:40194-40225; K "The CSV can only have..." | Observed | local |
| SW118 | Vocabulary | Organisation-managed vocabulary, read-only but individually switchable off | Shared team terms | S:35347; K "Managed by your admin. You can turn entries off for yourself." | Observed | cloud |
| SW119 | Vocabulary | Import words, replacements and dictation history (with audio where kept) from Wispr Flow, Aqua Voice, Typeless, Willow Voice; only new items; local | Switching tool keeps data | K "Adds past dictations from Wispr Flow..."; S:38960-39015 | Observed | mac |
| SW120 | Paste and results | Result is pasted into the focused input automatically (option) | Text appears at cursor | K "Paste result text" | Observed | mac |
| SW121 | Paste and results | Paste is done by menu action where possible, else Cmd+V | Works in apps that ignore synthetic keys | S:35945-35975 "Failed to paste via menu action", "Falling back to keyboard shortcut paste" | Observed | mac |
| SW122 | Paste and results | Paste is verified; if it did not land, Cmd+V is sent again | Fewer lost pastes | S:37207-37208 | Observed | mac |
| SW123 | Paste and results | If paste still cannot happen, text stays on clipboard with a "Press ⌘V" toast | User can paste by hand | S:37209-37210, S:38183-38186 | Observed | mac |
| SW124 | Paste and results | Previous clipboard is restored after paste, after a delay, unless the clipboard changed or the original was unreadable | User's clipboard preserved | S:37211-37212, S:35069 restoreClipboardTimeDelay | Observed | mac |
| SW125 | Paste and results | Alternative: leave the dictation on the clipboard | Setting "Keep what I have copied" vs "Replace with dictation" | K "To paste a dictation..." | Observed | mac |
| SW126 | Paste and results | Dictations are marked transient/auto-generated so clipboard managers skip them unless history is enabled | No clutter in Maccy/Paste/Alfred | S:34636, S:35068; K clipboard history text | Observed | mac |
| SW127 | Paste and results | Simulate keypresses mode types the text instead of pasting (experimental, US QWERTY only) | Works where paste is blocked | K warning text | Observed | mac |
| SW128 | Paste and results | Keyboard layout aware key codes (e.g. Dvorak) for synthetic paste | Paste works on non-US layouts | S:34687 "Dvorak ⌘ QWERTY" | Inferred | mac |
| SW129 | Paste and results | Smart spacing and capitalisation based on text around the cursor, including a space the user typed first; terminal (xterm.js) inputs handled separately | No doubled or missing spaces | fields spaceTypedBeforeCursor, trailingSpaces, isXtermJSInput S:125980-125995; K "Transcripts capitalize the first word based on context." | Inferred | mac |
| SW130 | Paste and results | Cursor context is read ahead of time so paste is not delayed | Faster completion | fields pasteContextPrefetchTask, earlyPasteEnabled S:40617 | Inferred | mac |
| SW131 | Paste and results | Accessibility trust is monitored; user is told when typing is impossible and how to re-add the app | "Superwhisper can't type into your apps" | type AccessibilityHealthMonitor; K | Observed | mac |
| SW132 | Paste and results | No voice detected gives a distinct result, nothing pasted | "Nothing heard"/"No voice found in recording" | K; S:35071-35072 | Observed | local |
| SW133 | Draw annotations | Draw on screen while dictating (hold key, tap, or double Shift); a screenshot is taken after each stroke and sent with the words | Images plus text land in the chat box | K "Circle or point at things..."; S:35064 annotateDoubleShiftEnabled | Observed | mac |
| SW134 | Draw annotations | Screenshots are referenced inline in the transcript at the moment they were marked, with mark position captions | Reader knows which image goes with which words | S:35021-35042, S:35063 marker regex | Observed | mac |
| SW135 | Draw annotations | Output copied/pasted as images plus dictation; needs Screen Recording permission, prompted from the pill | Toast "N images and dictation copied" | S:35054-35055, S:38188-38192 | Observed | mac |
| SW136 | History | Every dictation is stored locally with audio, raw transcript, model output, mode, app, durations and processing times | History list | S:34200-34320 schema | Observed | local |
| SW137 | History | Full-text search over output, raw text, titles, notes, attendees, speakers | Instant find | S:34376 recording_fts | Observed | local |
| SW138 | History | Filters by date range and duration bands | Narrow list | S:34324-34329; K "Longer than 15 min" | Observed | local |
| SW139 | History | Detail tabs: raw text, formatted/AI output, segmented with speakers | Compare before and after | S:38926-38927 | Observed | local |
| SW140 | History | Audio playback with transcript follow | Listen back | K "Follow playback"; type RecordingPlaybackManager | Observed | local |
| SW141 | History | Reprocess a recording with another mode | New output from same audio | S:38931 "mode-reprocess-picker", K "Process again" | Observed | local |
| SW142 | History | Info sheet: models used, processing time, speed multiple; copy the exact prompt sent to the model | Debuggable results | S:38943-38947; K "How many times faster..." | Observed | local |
| SW143 | History | Multi-select to delete or copy many entries with per-entry headers | Bulk actions | S:35290-35291; K "Delete Recordings" | Observed | local |
| SW144 | History | Single delete with confirm; reveal audio folder in Finder | Manage files | K; S:38935-38940 | Observed | mac |
| SW145 | History | Retention period with automatic deletion and a confirm when shortening; organisation can lock it | Old recordings removed | K "Keep recordings for", "1 day".."Forever"; S:34380-34400 | Observed | local |
| SW146 | History | Report an issue on a recording: optional audio/text/screenshots and logs zipped and uploaded; draft kept on failure | Support ticket | S:35985-36014 | Observed | cloud |
| SW147 | History | Failed or interrupted data is recovered (folders without metadata, interrupted resume) | History stays consistent | S:34404, S:35983 | Inferred | local |
| SW148 | History | Organisation stats sync: aggregated usage statistics are uploaded for organisation licences | Background upload | S:34340-34352 "Stats sync"; field syncStatsEnabled S:35351 | Observed | cloud |
| SW149 | File transcription | Transcribe audio or video files via menu, picker or drag and drop; app registers as opener for audio and movie types | Transcript with playback in history | Info.plist CFBundleDocumentTypes; S:40619; K "Drag and drop or select file" | Observed | mac |
| SW150 | File transcription | File transcription is Pro-only | Lock icon; "You cannot transcribe files on the free plan" | S:36104-36105; K | Observed | cloud |
| SW151 | Meetings | Detects a call when a meeting app or browser call takes the microphone and offers to record (Off / Notify / Auto-record) | Toast with one-click record | S:35374-35400; K "Records meetings when they start." | Observed | mac |
| SW152 | Meetings | Detects call end (mic released, no call controls), holds briefly, then asks to stop; a call switch during the hold is handled | "Meeting ending in N seconds" | S:35386-35396; K | Observed | mac |
| SW153 | Meetings | Dismissed prompt is suppressed until that app releases the mic | No nagging | S:35400-35410 | Observed | mac |
| SW154 | Meetings | Apple Calendar and Google Calendar connections suggest recording and prefill title and attendees; chosen calendars only | Nudge before meeting | S:35245-35270; K permission text | Observed | cloud |
| SW155 | Meetings | Menu bar shows next meeting with countdown from 15 minutes before until it ends | Glanceable status | K; S:36094-36098 | Observed | mac |
| SW156 | Meetings | Records mic and system audio (Core Audio process tap, ScreenCaptureKit fallback) with echo cancellation | Both sides captured | S:33880-33935; type SuperEcho.EchoCanceller | Observed | mac |
| SW157 | Meetings | Live transcript and a private notes pane during the meeting | Notes feed the summary | K "A space for private notes", "Your notes help shape the summary." | Observed | mac |
| SW158 | Meetings | Speaker diarisation (on-device Nemotron model; cloud also), live labels and a final batch pass | Speaker 1, 2... | S:36216-36225, S:36560-36575 | Observed | mac |
| SW159 | Meetings | Speaker names read from the call app via accessibility and attached to speakers | Real names without manual work | S:35430 "Applied AX names"; type MeetingSpeakerSource | Observed | mac |
| SW160 | Meetings | User renames, merges (irreversible, confirmed) or reassigns speakers, with audio samples | Corrected transcript | K "Merge", "Reassign this block to", "Listen to a sample..." | Observed | local |
| SW161 | Meetings | Capture health monitoring restarts system audio; if audio cannot be saved the recording stops with a message | No silent data loss | S:35478-35480 | Observed | mac |
| SW162 | Meetings | Failed transcription chunks are retried with back-off and again at the end; a lost realtime stream falls back to chunked | Gaps recovered | S:36575-36590 | Observed | local |
| SW163 | Meetings | A stopped meeting can be resumed and audio merged, with recovery if interrupted | One meeting record | S:35967 "Couldn't merge resumed audio" | Observed | local |
| SW164 | Meetings | Voice model can be switched mid-meeting where possible, else applies next time | Notice explains | S:35486-35495 | Observed | local |
| SW165 | Meetings | Automatic summary with title; long transcripts are clipped/condensed to fit the model; too-short meetings say so | Summary with title, action items, decisions, open questions | S:36496-36540 | Observed | local |
| SW166 | Meetings | Summary templates: built-in Summary, Action items, Email follow-up (also 1:1, brainstorm starters); edit, create, suggest, reset; regenerate per template | Several views of one meeting | S:35535-35575; K "Summary Templates" | Observed | local |
| SW167 | Meetings | Summary is written in the meeting language unless the template names one | Localised notes | K; S:36535 | Observed | local |
| SW168 | Meetings | Action items are checkboxes that can be ticked in the note | Task list in summary | type MeetingTaskCheckboxCursorView; S:35545 | Inferred | local |
| SW169 | Meetings | Export: copy summary/transcript/attendees, Markdown file, draggable note into any app | Notes leave the app easily | S:39389-39391; K "Copy Markdown file", "Drag the note into any app" | Observed | mac |
| SW170 | Meetings | Share link with access control and expiry; update or revoke; org can disable | Web link to the meeting | K share strings; S:35288 updateMeetingShare | Observed | cloud |
| SW171 | Meetings | Import meetings from Granola, Wispr Flow, Otter export files with dedupe and size limits | History migrates | S:39021-39093 | Observed | local |
| SW172 | Meetings | Meetings need Pro (or free trial words); organisation can disable or force local | Paywall or notice | K "Meetings require Pro or available free words", "Meetings are disabled by your organization." | Observed | cloud |
| SW173 | Agents and CLI | Installable plugins for Claude Code, Codex, OpenCode, Grok, Pi, DeepSeek Harness; app detects which are present and keeps them updated | One-click setup | S:34840-34900; K "... plugin installed" | Observed | mac |
| SW174 | Agents and CLI | A bundled hook pops the app when the agent needs input or finishes | Card with the agent's last message | Resources/agent-hook, claude-hook; K "Superwhisper will pop up when..." | Observed | mac |
| SW175 | Agents and CLI | Reply by voice, typing or pasted images; the reply is returned to the agent | Hands-free agent loop | K "You can speak, type and paste images"; agent-hook string "Stop: relaying voice response" | Observed | mac |
| SW176 | Agents and CLI | Permission requests are shown with Allow, Deny, Always allow (tool, path pattern, session) and Bypass for session (revocable) | Approve tools without the terminal | S:34715-34738, S:37429 "Bypass permissions active" | Observed | mac |
| SW177 | Agents and CLI | Permissions can be approved by spoken or typed phrases in several languages | Say "always allow" | S:34930-34945 phrase list | Observed | local |
| SW178 | Agents and CLI | Agent questions with options (single/multi, numbered) and plan approval cards | Answer by number or voice | K "Reply with a number..."; hook "ExitPlanMode" | Observed | local |
| SW179 | Agents and CLI | No popup when the agent's terminal is frontmost; dismissed or unanswered prompts fall back to the terminal; queue for several sessions; dead hook process dismisses its card | Does not get in the way | S:34958, S:34964-34995; hook "yielding to TUI" | Observed | mac |
| SW180 | Agents and CLI | User can disable the app for one agent session, re-enabled from the agent | Quiet session | K "Superwhisper won't respond for the rest of this session."; S:34972 | Observed | local |
| SW181 | Agents and CLI | A separately downloaded superwhisper CLI exposes meetings search/read and an MCP server; app configures MCP clients (Claude Desktop, Codex, Cursor, Antigravity...) | Agents can query meetings | S:34750-34842 | Observed | cloud |
| SW182 | Agents and CLI | "Open in agent" launches Claude, Codex, Cursor, Antigravity, Grok Bot or a terminal agent with a prompt about the meeting, even while it is recording | Agent starts with context | S:34790-34835 | Observed | mac |
| SW183 | Onboarding and permissions | Onboarding: permissions, mic test, shortcut choice, practice chat where the user dictates a reply, model download, optional import, paywall; resumable and mostly skippable | First successful dictation inside onboarding | S:39716-39882; K "Skip mic test", "Skip practice"; field onboardingResumed | Observed | mac |
| SW184 | Onboarding and permissions | Microphone and Accessibility required, system audio optional; denied state opens System Settings; drag-the-app helper and copy-path for the Accessibility list | Clear recovery | S:33355-33380, S:39827-39833 | Observed | mac |
| SW185 | Onboarding and permissions | If the app cannot read its own data folder it explains and offers to reset the permission | Not a silent empty app | K "Superwhisper is blocked from reading its settings..." | Observed | mac |
| SW186 | Onboarding and permissions | Feature announcements and What's New feed with unread count and demos | Discoverability | S:38595-38628 | Observed | local |
| SW187 | Plans, account, admin | Free: local Whisper and S1-style offline cleanup limited to 1 mode; no file transcription | Paywall on second mode | K "The free plan includes 1 mode...", "Local Whisper is free"; free cleanup detail is an inference | Inferred | local |
| SW188 | Plans, account, admin | Pro trial is metered in words (demo shows 3,000); remaining words shown on Home; after it ends, Pro models stop and a free mode is offered | Upgrade prompt or switch to free model | S:38269-38273, S:39818, S:40289-40292 | Observed | cloud |
| SW189 | Plans, account, admin | Licence key activation with distinct error messages; unlink device; billing portal; email verification; iPhone linking by QR | Account dialog | S:35315-35325, S:38366-38392 | Observed | cloud |
| SW190 | Plans, account, admin | Organisation policy: cloud models off, local processing required, retention, sharing, meetings, system audio, speaker separation | Options disabled with "disabled by your Organization" | S:35350-35356 | Observed | cloud |
| SW191 | Sync, storage, updates, settings | All configuration, modes and recordings live in one app folder the user can move | Back up or relocate | K "The folder where all superwhisper configuration..." | Observed | local |
| SW192 | Sync, storage, updates, settings | File sync across machines on the same licence, client-side encryption, conflict prompt (keep mine / use backup), remote delete | Modes and settings follow the user | S:35170-35210 | Observed | cloud |
| SW193 | Sync, storage, updates, settings | Auto-update via Sparkle with beta channel; status shown in menu; automatic checks on by default | "Update to X" item | Info.plist SU* keys; S:36080-36084 | Observed | mac |
| SW194 | Sync, storage, updates, settings | Launch at login, show in Dock, theme, completely menu-bar operation with input and mode submenus | Background utility | K; S:36089-36108 | Observed | mac |
| SW195 | Sync, storage, updates, settings | Optional error reporting that excludes recordings and transcripts | Opt out in settings | K "If enabled, errors you encounter..." | Observed | cloud |
| SW196 | Sync, storage, updates, settings | Usage stats: words, time saved against typing, words per minute, top apps/modes/models/languages, filler removed, share image; built-in typing speed test | Motivation screen | S:40071-40185 | Observed | local |
| SW197 | Sync, storage, updates, settings | UI is localised (English and Japanese shipped) | Japanese UI | Resources/en.lproj, ja.lproj | Observed | local |

## Limits and defaults

| What | Value | Label | Evidence |
|---|---|---|---|
| Push-to-talk minimum hold before release stops | 500 ms (own key), 1 s (shared with toggle) | Observed | S:40693-40694 |
| Clipboard-context window | copied within 3 s before recording | Observed | S:38654 |
| Free plan modes | 1 | Observed | K "The free plan includes 1 mode" |
| Pro trial words | 3,000 (demo figure; live limit is server-driven as far as seen) | Inferred | S:39818, field wordLimit |
| Calendar menu-bar lead | 15 min | Observed | K |
| Retention choices | 1 day, 1 week, 2 weeks, 1 month, 6 months, 1 year, Forever (which of these the picker offers was not confirmed) | Inferred | K duration keys |
| Model idle-unload choices | from the set 10 s, 30 s, 1, 2, 5, 10, 30 min, 1 h | Inferred | K duration keys |
| Update check | Info.plist interval 86,400 s; settings text says every three hours | Observed (they conflict) | Info.plist SUScheduledCheckInterval; K |
| Login-shell / CLI probe timeouts | 5 s | Observed | S:34710, 34775, 34891 |
| Report attachment size cap | 10 MB message seen for an attachment | Observed | S:38853 |
| Report attachment count | capped (number not seen) | Observed | K "You can attach up to %lld files." |
| Parakeet v3 languages | 25 | Documented | K |
| Cohere languages | 14 | Documented | K |
| ElevenLabs Scribe languages | 90+ | Documented | K |
| Local model sizes | Parakeet ~476-494 MB, Japanese 483 MB, vocabulary audio model 160 MB | Observed | model file names S:36206-36250 |
| Minimum macOS | 14.0; system-audio taps need 14.2 | Observed | Info.plist; S:~34060 |
| Speaker separation and realtime | mutually exclusive for some models | Observed | K "Cannot enable speaker separation while realtime is on for this model" |

## Not established

- Exact URL paths of the recording deep links (only the handler log lines were seen; vendor docs would be needed for e.g. the record and mode URLs).
- Default values of settings (default shortcut, default retention, default sound behaviour, default window style, default model idle time, clipboard restore delay, silent-mic wait, double-tap interval, VAD thresholds, LLM timeouts). They are numbers in machine code, and the binary was not disassembled.
- How long a recording must be before cancel asks for confirmation.
- Whether any recording length cap exists for dictation (only a cloud session time limit error was seen).
- What the mode `script` field does.
- Which deterministic formatters (numbers, emoji, profanity, spelling) the user can switch on.
- Export formats for dictations and transcripts beyond copy and Markdown (SRT/VTT writers belong to the bundled WhisperKit library; no app UI for them was found).
- Settings/mode export-import as a file (only folder move and sync were seen).
- Prices, plan tiers beyond Free/trial/Pro/organisation, and server-side quotas.
- Look and animation of the windows: no screenshots were made; the bundled videos were not viewed.
- Actual speed and accuracy: nothing was executed.
