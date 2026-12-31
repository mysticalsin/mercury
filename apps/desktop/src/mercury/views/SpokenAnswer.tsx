import { Square, Volume2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { isSpeechSupported, listVoices, saveVoiceUri, savedVoiceUri, speakText, stopSpeaking, type VoiceChoice } from "../speech";

/** The answer being read now, so that starting another one resets its button. */
let reading: { owner: object; end: () => void } | null = null;

/** Reads one answer aloud with a voice of this computer. Shown only where there is one. */
export function SpokenAnswer({ text, say }: { text: string; say: (message: string) => void }) {
  const [voices, setVoices] = useState<VoiceChoice[]>(() => listVoices());
  const [voice, setVoice] = useState(savedVoiceUri);
  const [speaking, setSpeaking] = useState(false);
  const mine = useRef({});

  useEffect(() => {
    if (!isSpeechSupported()) return;
    const synth = window.speechSynthesis;
    const sync = () => setVoices(listVoices());
    const own = mine.current;
    synth.addEventListener?.("voiceschanged", sync);
    return () => {
      synth.removeEventListener?.("voiceschanged", sync);
      if (reading?.owner === own) {
        reading = null;
        stopSpeaking();
      }
    };
  }, []);

  if (!voices.length || !text.trim()) return null;
  const stop = () => {
    reading?.end();
    reading = null;
    stopSpeaking();
  };
  const start = () => {
    stop();
    const now = { owner: mine.current, end: () => setSpeaking(false) };
    const end = () => {
      if (reading !== now) return;
      reading = null;
      now.end();
    };
    reading = now;
    setSpeaking(true);
    const ok = speakText(text, {
      voiceUri: savedVoiceUri(),
      onEnd: end,
      onError: (why) => {
        end();
        say(why);
      },
    });
    if (!ok) end();
  };

  return (
    <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap", marginTop: 8 }}>
      <button type="button" className="btn ghost sm" data-testid="lb-speak-reply-btn" onClick={speaking ? stop : start}>
        {speaking ? <Square size={13} aria-hidden /> : <Volume2 size={13} aria-hidden />} {speaking ? "Stop" : "Speak"}
      </button>
      <select
        aria-label="Spoken answer voice"
        data-testid="lb-voice-select"
        value={voices.some((v) => v.uri === voice) ? voice : ""}
        onFocus={() => setVoice(savedVoiceUri())}
        onChange={(e) => {
          setVoice(e.target.value);
          saveVoiceUri(e.target.value);
        }}
      >
        <option value="">System voice</option>
        {voices.map((v) => (
          <option key={v.uri} value={v.uri}>
            {v.name}
          </option>
        ))}
      </select>
    </div>
  );
}
