# Lane voice

Branch `tony/x-voice`, worktree `target/swarm/meet`.

LANE: talking with Mercury. Goal: press a key anywhere, speak, and hear the answer, with nothing leaving the Mac for speech.
Files: crates/macos-bridge (Speech and AVFoundation through the Objective-C style already used there, unsafe only there), a new module crates/local-brain-server/src/talk_routes.rs or crew/talk.rs, apps/desktop/src/shell/talk.js with its own style, a few lines in notch.js, companion.js, settings.js and shortcuts, apps/desktop/src-tauri/{Info.plist,src/shortcuts.rs,src/tray.rs}, docs/{user,security,outbound}.md.
DECISIONS
- Listening: Apple's Speech framework with on-device recognition required. If the Mac has no on-device model for the chosen language, say so and offer the existing speech path when its model is already installed. Never a server, never a download without a yes. Add the usage sentence to Info.plist and ask for the permission only when the person starts to talk.
- Speaking: the system's own voices (AVSpeechSynthesizer). The person picks a voice from the installed ones, hears a sample, and sets the speed. A change applies at the next pause.
- Command-Shift-Space keeps opening the quick window; a setting chooses whether it opens ready to type or listening. A second press sends. The key can be changed or switched off, and a key that macOS or another app holds is shown as not working.
- What is said becomes a normal message in the lead agent's chat, through the same path as a typed one, so permissions, cards and the record are the same. The reply is read out sentence by sentence as it arrives, without tables, code or links; long answers get a short spoken start and "The rest is in the chat". Results of longer work are read when they end, at the next pause.
- Under the notch, or at the top of the window without a notch: what is being heard, live captions of what is said, a level light, Mute (Command-Shift-M), Stop talking and End. Speaking over Mercury stops its voice. Four silent minutes end the conversation. Two requests may run at once; a third is told to wait. "Stop" and "hold on" stop the speech, and "cancel that" stops the request it belongs to.
- Words the recogniser is unsure of, or that are Mercury's own voice, are not sent: they wait as "Not sent" with Send and Dismiss.
- An approval is never given by voice.
- No wake phrase in this version: do not show one.
- Audio is never stored. The words are kept only as the chat message.
- Put the logic (states, silence, queue, what may be spoken) in plain Rust or JavaScript with a fake listener and speaker, and test that. Keep the Objective-C part as thin as possible.

## Behaviours

### mac-65 (partly, size M)
Behaviour: A Mac-wide key (Command-Shift-Space) starts talking to the lead from any app; press again to send.
Mercury today: The key opens a typed quick-ask window; no listening or second-press send.

### mac-66 (missing, size S)
Behaviour: The talk key can be changed, switched off or reset to default.
Mercury today: The quick-ask key is fixed and always registered.

### mac-128 (missing, size L)
Behaviour: Answers to spoken questions drop as visual cards under the notch and tuck away after speech ends (on by default).
Mercury today: Only recent local results are listed; no spoken-answer cards.

### mac-129 (missing, size L, needs new dependency)
Behaviour: Talk to the lead aloud from any app; it listens at the notch, answers aloud and hands work to agents.
Mercury today: No spoken conversation; only dictation into a chat box.

### mac-133 (missing, size L, needs new dependency)
Behaviour: Spoken replies show captions, can be interrupted or followed up, and an End pill under the notch stops.
Mercury today: No voice session, captions or end control.

### mac-134 (missing, size M, needs new dependency)
Behaviour: Pick the lead's voice from a set, preview it, saved and applied at the next pause.
Mercury today: No spoken voices.

### mac-135 (missing, size M)
Behaviour: Mute the microphone during a conversation (button or Command-Shift-M) while work and replies continue, with retry if unmuting fails.
Mercury today: Dictation can only be stopped; no mute or key.

### mac-136 (missing, size S)
Behaviour: Voice can also be started by resting on the notch, from the app menu, or a settings button.
Mercury today: No talk entry points; only a link to the settings page.

### mac-137 (missing, size S)
Behaviour: A conversation ends by itself after four silent minutes.
Mercury today: No voice sessions.

### mac-138 (missing, size L, needs new dependency)
Behaviour: Small talk is answered directly; real tasks go to the lead's chat, with progress and result spoken, and everything kept there.
Mercury today: No spoken routing or spoken results.

### mac-139 (missing, size L)
Behaviour: Saying hold on, stop, go on or a correction pauses, cancels, resumes or changes work; paused Mac work expires after two minutes.
Mercury today: No spoken control.

### mac-140 (missing, size M)
Behaviour: Background noise or echo is not sent as a request; it waits ten minutes with Send or Dismiss.
Mercury today: Dictated words only fill the draft; no hands-free holding area.

### mac-141 (missing, size M)
Behaviour: Two spoken requests run at once; a third is asked to wait, and each shows in a work list with Stop.
Mercury today: No spoken requests.

### changelog-66 (missing, size L, needs new dependency)
Behaviour: In a voice conversation the lead agent answers greetings and quick questions aloud at once.
Mercury today: No spoken conversation.

### changelog-67 (missing, size L, needs new dependency)
Behaviour: Spoken requests needing apps, files or actions become chat requests; the agent says it is on it, narrates long jobs, then reports.
Mercury today: No spoken conversation; spoken answers and handover are absent.

### changelog-98 (missing, size L, needs new dependency)
Behaviour: The agent's own voice or near-silence is not taken as a request; it waits above the message box as Not sent, with Send.
Mercury today: Only press-to-dictate; no conversation filtering.

### changelog-99 (missing, size M, needs new dependency)
Behaviour: While spoken requests queue, the person is told only once that saying stop cancels.
Mercury today: No spoken conversation.

### changelog-100 (missing, size M, needs new dependency)
Behaviour: Spoken results follow how each request really ended, and short replies are read out as written.
Mercury today: No spoken replies.

### changelog-103 (missing, size S)
Behaviour: A refused microphone message under the notch starts with what to do and keeps its first words.
Mercury today: No microphone states in the notch.

### changelog-113 (missing, size L, needs new dependency)
Behaviour: A mic button under the notch or Command-Shift-M mutes the microphone while the agent keeps working and talking; the key can be changed.
Mercury today: No live voice session, mute button or shortcut.

### changelog-141 (partly, size L, needs new dependency)
Behaviour: While answering aloud, answers better seen than heard (a number with its change, actionable rows) drop as cards under the notch.
Mercury today: Notch lists recent results only; no spoken answers or data cards.

### changelog-268 (missing, size M, needs new dependency)
Behaviour: Live captions of speech are displayed below the cutout on a translucent panel.
Mercury today: No speech captions.

### changelog-271 (missing, size M, needs new dependency)
Behaviour: A glow under the cutout responds to voice loudness.
Mercury today: No voice light.

### changelog-281 (missing, size L, needs new dependency)
Behaviour: Command-Shift-Space starts push-to-talk from any app, point and ask, press again to send with what was under the pointer.
Mercury today: That shortcut opens a typed Ask window; no speech or pointer context.

### changelog-287 (missing, size L, needs new dependency)
Behaviour: A voice conversation has no time limit, ends only after four minutes of silence and survives a page reload.
Mercury today: No voice conversation.

### changelog-289 (missing, size S, needs new dependency)
Behaviour: Voice requests each have a separate card, preventing replies from landing on an older one.
Mercury today: No spoken requests.

### changelog-300 (missing, size L, needs new dependency)
Behaviour: A spoken request runs on the person's own plan, simple Mac actions finishing in a second or two.
Mercury today: No speech.

### changelog-304 (missing, size L, needs new dependency)
Behaviour: Command-Shift-Space starts and ends a voice session.
Mercury today: Opens typed Ask instead.

### changelog-346 (missing, size L, needs new dependency)
Behaviour: Spoken requests run several at once in the background and results are read at the next pause, including ones finished while away.
Mercury today: No spoken requests.
