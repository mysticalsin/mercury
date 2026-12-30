// Local Spoken Answers helper (H-Speak) built strictly on the browser's on-device
// Web Speech synthesis API. Zero audio or text is uploaded to any cloud service.

export interface VoiceChoice {
  uri: string;
  name: string;
  lang: string;
  localService: boolean;
}

const VOICE_KEY = "mercury:voice";

export function isSpeechSupported(): boolean {
  return (
    typeof window !== "undefined" &&
    "speechSynthesis" in window &&
    typeof window.SpeechSynthesisUtterance === "function"
  );
}

export function listVoices(): VoiceChoice[] {
  if (!isSpeechSupported()) return [];
  try {
    return window.speechSynthesis
      .getVoices()
      // A voice that is not on this computer would send the words away.
      .filter((v) => v.localService)
      .map((v) => ({
        uri: v.voiceURI || v.name,
        name: v.name,
        lang: v.lang,
        localService: Boolean(v.localService),
      }))
      .sort((a, b) => Number(b.localService) - Number(a.localService) || a.name.localeCompare(b.name));
  } catch {
    return [];
  }
}

export function savedVoiceUri(): string {
  try {
    return localStorage.getItem(VOICE_KEY) ?? "";
  } catch {
    return "";
  }
}

export function saveVoiceUri(uri: string): void {
  try {
    if (uri) localStorage.setItem(VOICE_KEY, uri);
    else localStorage.removeItem(VOICE_KEY);
  } catch {
    // ignore storage errors in restricted contexts
  }
}

export function plainSpeechText(markdown: string): string {
  return markdown
    .replace(/```[\s\S]*?```/g, " code block. ")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/!\[[^\]]*\]\([^)]*\)/g, "")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/\[\[([^\]|]+)(?:\|([^\]]+))?\]\]/g, (_, target: string, alias?: string) => alias || target)
    .replace(/^#{1,6}\s+/gm, "")
    .replace(/^[-*+]\s+\[[ xX]\]\s+/gm, "")
    .replace(/^[-*+]\s+/gm, "")
    .replace(/[*_~>]+/g, "")
    .replace(/\s+/g, " ")
    .trim();
}

export function stopSpeaking(): void {
  if (!isSpeechSupported()) return;
  try {
    window.speechSynthesis.cancel();
  } catch {
    // ignore
  }
}

export function speakText(
  rawText: string,
  opts: {
    voiceUri?: string;
    onEnd?: () => void;
    onError?: (reason: string) => void;
  } = {},
): boolean {
  if (!isSpeechSupported()) {
    opts.onError?.("Spoken playback is not available in this browser.");
    return false;
  }
  const clean = plainSpeechText(rawText);
  if (!clean) {
    opts.onError?.("There is no readable text to speak.");
    return false;
  }
  try {
    window.speechSynthesis.cancel();
    const utterance = new window.SpeechSynthesisUtterance(clean);
    const chosenUri = opts.voiceUri ?? savedVoiceUri();
    const local = window.speechSynthesis.getVoices().filter((v) => v.localService);
    const match =
      local.find((v) => chosenUri && (v.voiceURI === chosenUri || v.name === chosenUri)) ??
      local.find((v) => v.default) ??
      local[0];
    if (!match) {
      opts.onError?.("No voice is installed on this computer.");
      return false;
    }
    utterance.voice = match;
    utterance.onend = () => opts.onEnd?.();
    utterance.onerror = (ev) => {
      const err = (ev as { error?: string }).error;
      if (err === "canceled" || err === "interrupted") {
        opts.onEnd?.();
      } else {
        opts.onError?.(err ? `Speech stopped (${err}).` : "Speech playback stopped.");
      }
    };
    window.speechSynthesis.speak(utterance);
    return true;
  } catch (ex) {
    opts.onError?.(ex instanceof Error ? ex.message : "Could not start speech playback.");
    return false;
  }
}
