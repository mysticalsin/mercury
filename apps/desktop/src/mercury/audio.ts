// Microphone capture and speech for Mercury. Sound goes to the server on this computer and nowhere else.

import worklet from "./capture.worklet.js?url&no-inline";

export interface SpeechModel {
  id: string;
  name: string;
  bytes: number;
  sha256: string;
  url: string;
  englishOnly: boolean;
  /** One to five. */
  quality: number;
  /** One to five. */
  speed: number;
  status: "available" | "downloading" | "verifying" | "installed" | "failed";
  downloaded: number;
  error?: string;
}

export interface Heard {
  id: string;
  status: "listening" | "finishing" | "done" | "cancelled" | "failed";
  /** Final words. */
  text: string;
  /** A guess at the sentence being spoken. */
  draft: string;
  /** From 0 to 1. */
  level: number;
  error: string | null;
}

/** Times are milliseconds of recording, without pauses. */
export interface Meeting {
  id: string;
  title: string;
  model: string;
  language: string;
  status: "recording" | "paused" | "transcribing" | "done" | "failed" | "interrupted";
  started: number;
  recorded: number;
  transcribed: number;
  silent: number;
  stopAfterSilence: number | null;
  keepAudio: boolean;
  /** Loudness from 0 to 1 of the microphone and of the computer. */
  levels: [number, number];
  lines: number;
  audioBytes: number;
  endedBy: "person" | "silence" | "disk" | null;
  error: string | null;
}

export interface MeetingLine {
  /** Order of arrival. Sort by `start` to show them. */
  seq: number;
  speaker: "you" | "others";
  start: number;
  end: number;
  text: string;
}

export interface MeetingOptions {
  title?: string;
  model?: string;
  /** A code such as `fr`, or `auto`. */
  language?: string;
  /** Milliseconds, or null to never stop by itself. */
  stopAfterSilence?: number | null;
  keepAudio?: boolean;
}

/** An answer from the server that says no. Repeating the request would not help. */
export class Refused extends Error {}

async function call<T>(method: string, path: string, body?: ArrayBuffer | object, signal?: AbortSignal): Promise<T> {
  const raw = body === undefined || body instanceof ArrayBuffer;
  const response = await fetch(`/api/voice/${path}`, {
    method,
    headers: { "X-Mercury": "local", "Content-Type": raw ? "application/octet-stream" : "application/json" },
    body: raw ? body : JSON.stringify(body),
    signal,
  });
  const answer = await response.json().catch(() => ({}));
  if (!response.ok) throw new Refused(answer.detail ?? `The speech engine answered ${response.status}.`);
  return answer as T;
}

const id = encodeURIComponent;

export const speech = {
  models: () => call<{ models: SpeechModel[] }>("GET", "models").then((r) => r.models),
  /** Call only when the person asked for this model. Follow it with `models`. */
  download: (model: string) => call<SpeechModel>("POST", `models/${id(model)}/download`),
  /** Keeps what has arrived. `download` continues from there. */
  stopDownload: (model: string) => call<SpeechModel>("DELETE", `models/${id(model)}/download`),
  deleteModel: (model: string) => call<SpeechModel>("DELETE", `models/${id(model)}`),
  meetings: () => call<{ meetings: Meeting[] }>("GET", "meetings").then((r) => r.meetings),
  /** `after` is the number of lines already received. */
  meeting: (meeting: string, after = 0) =>
    call<{ meeting: Meeting; lines: MeetingLine[] }>("GET", `meetings/${id(meeting)}?after=${after}`),
  transcript: (meeting: string) =>
    call<{ text: string }>("GET", `meetings/${id(meeting)}/transcript`).then((r) => r.text),
  /** Finishes a recording that was cut off or failed. */
  recover: (meeting: string) => call<Meeting>("POST", `meetings/${id(meeting)}/recover`),
  stopMeeting: (meeting: string) => call<Meeting>("POST", `meetings/${id(meeting)}/stop`),
  deleteAudio: (meeting: string) => call<Meeting>("DELETE", `meetings/${id(meeting)}/audio`),
  deleteMeeting: (meeting: string) => call<{ ok: true }>("DELETE", `meetings/${id(meeting)}`),
};

/** Words in a sound file of any type this window can play. */
export async function transcribeFile(file: Blob, options: { model?: string; language?: string } = {}): Promise<string> {
  let sound: AudioBuffer;
  try {
    sound = await new OfflineAudioContext(1, 1, 16_000).decodeAudioData(await file.arrayBuffer());
  } catch {
    throw new Refused("This file has no sound Mercury can read.");
  }
  const channels = Array.from({ length: sound.numberOfChannels }, (_, i) => sound.getChannelData(i));
  // Decoded sound can go beyond full volume, where 16-bit numbers would wrap around.
  const mono = (i: number) => channels.reduce((sum, c) => sum + c[i], 0) / channels.length;
  const pcm = Int16Array.from(channels[0], (_, i) => Math.max(-1, Math.min(1, mono(i))) * 32767);
  const query = new URLSearchParams({ rate: String(sound.sampleRate) });
  if (options.model) query.set("model", options.model);
  if (options.language) query.set("language", options.language);
  return (await call<{ text: string }>("POST", `transcribe?${query}`, pcm.buffer)).text;
}

interface Microphone {
  rate: number;
  /** Resolves when everything heard before is delivered. */
  mute(muted: boolean): Promise<void>;
  close(): void;
}

const denied: Record<string, string> = {
  NotAllowedError: "Mercury may not use the microphone. Allow it in the privacy settings of this computer, then try again.",
  NotFoundError: "No microphone is connected.",
  NotReadableError: "Another app is using the microphone.",
};

async function openMicrophone(deliver: (pcm: ArrayBuffer) => void, lost: () => void): Promise<Microphone> {
  if (!navigator.mediaDevices?.getUserMedia) throw new Error("This window cannot use a microphone.");
  const audio = { channelCount: 1, echoCancellation: true, noiseSuppression: true, autoGainControl: true };
  const stream = await navigator.mediaDevices.getUserMedia({ audio }).catch((error: Error) => {
    throw new Error(denied[error.name] ?? "The microphone could not be opened.");
  });
  const context = new AudioContext();
  const waiting: (() => void)[] = [];
  const close = () => {
    stream.getTracks().forEach((track) => track.stop());
    if (context.state !== "closed") void context.close();
    waiting.splice(0).forEach((resolve) => resolve());
  };
  try {
    await context.audioWorklet.addModule(worklet);
    await context.resume();
  } catch {
    close();
    throw new Error("The microphone could not be opened.");
  }
  const node = new AudioWorkletNode(context, "mercury-capture");
  node.port.onmessage = ({ data }) => (data.pcm ? deliver(data.pcm) : waiting.shift()?.());
  // The node plays nothing. A browser only runs nodes that lead to the speakers.
  context.createMediaStreamSource(stream).connect(node).connect(context.destination);
  stream.getAudioTracks()[0].onended = lost;
  // Sleep or a call can stop the sound while the microphone still looks live.
  context.onstatechange = () => {
    if (context.state !== "running" && context.state !== "closed") context.resume().catch(lost);
  };
  const mute = (muted: boolean) =>
    new Promise<void>((resolve) => {
      waiting.push(resolve);
      node.port.postMessage({ muted });
    });
  return { rate: context.sampleRate, mute, close };
}

const RETRY_MS = 500;
/** A server on this computer that is silent for this long is gone. */
const GONE_MS = 15_000;
/** Well below what the server accepts in one request. */
const REQUEST_BYTES = 1_000_000;

/** Sends sound in order, one request at a time, and repeats what a broken connection lost. */
class Outbox {
  private waiting: ArrayBuffer[] = [];
  /** Position of the first waiting sample. */
  private at = 0;
  private running: Promise<void> | null = null;
  private post: ((pcm: ArrayBuffer, at: number) => Promise<void>) | null = null;

  constructor(private failed: (error: Error) => void) {}

  start(post: (pcm: ArrayBuffer, at: number) => Promise<void>): void {
    this.post = post;
    this.run();
  }

  add(pcm: ArrayBuffer): void {
    this.waiting.push(pcm);
    this.run();
  }

  private run(): void {
    if (this.post) this.running ??= this.send(this.post).finally(() => (this.running = null));
  }

  private async send(post: (pcm: ArrayBuffer, at: number) => Promise<void>): Promise<void> {
    let answered = Date.now();
    while (this.waiting.length) {
      let count = 1;
      while (count < this.waiting.length && count * this.waiting[0].byteLength < REQUEST_BYTES) count++;
      const pcm = await new Blob(this.waiting.slice(0, count)).arrayBuffer();
      try {
        await post(pcm, this.at);
      } catch (error) {
        if (error instanceof Refused || Date.now() - answered > GONE_MS) {
          this.waiting = [];
          this.failed(error instanceof Refused ? error : new Error("Mercury stopped answering, so listening ended."));
          return;
        }
        await new Promise((resolve) => setTimeout(resolve, RETRY_MS));
        continue;
      }
      answered = Date.now();
      this.waiting.splice(0, count);
      this.at += pcm.byteLength / 2;
    }
  }

  async empty(): Promise<void> {
    await this.running;
  }

  close(): void {
    this.waiting = [];
  }
}

interface Connection<T> {
  first: T;
  path: string;
  /** False once the microphone is off. */
  live(): boolean;
  mute(muted: boolean): Promise<void>;
  /** Delivers everything heard so far and turns the microphone off. */
  finish(): Promise<void>;
  end(): void;
}

/** The microphone opens first, so a permission prompt never counts as part of the recording. */
async function connect<T extends { id: string }>(
  kind: "dictation" | "meetings",
  options: object,
  onAnswer: (state: T) => void,
  onLost: (error: Error, path: string) => void,
): Promise<Connection<T>> {
  let path = "";
  let live = true;
  let early: Error | null = null;
  const lose = (error: Error) => {
    if (!live) return;
    end();
    if (path) onLost(error, path);
    else early = error;
  };
  const outbox = new Outbox(lose);
  const microphone = await openMicrophone(
    (pcm) => outbox.add(pcm),
    () => lose(new Error("The microphone was disconnected.")),
  );
  const end = () => {
    live = false;
    microphone.close();
    outbox.close();
  };
  let first: T;
  try {
    first = await call<T>("POST", kind, options);
  } catch (error) {
    end();
    throw error;
  }
  path = `${kind}/${id(first.id)}`;
  // The microphone went away before the server had answered. Now there is something to end.
  if (early) onLost(early, path);
  const { rate } = microphone;
  outbox.start(async (pcm, sample) => {
    const at = Math.round((sample * 1000) / rate);
    const answer = await call<T>("POST", `${path}/audio?speaker=you&rate=${rate}&at=${at}`, pcm, AbortSignal.timeout(GONE_MS));
    if (live) onAnswer(answer);
  });
  const check = () => {
    if (!live) throw new Error("Listening has already ended.");
  };
  const mute = async (muted: boolean) => {
    check();
    await microphone.mute(muted);
    await outbox.empty();
    check();
  };
  const finish = async () => {
    await mute(true);
    end();
  };
  return { first, path, live: () => live, mute, finish, end };
}

export interface Dictation {
  /** Turns the microphone off and resolves with the complete text. */
  stop(): Promise<string>;
  cancel(): Promise<void>;
}

/** `onHeard` runs with every change. `onLost` runs once if listening ends by itself. */
export async function dictate(
  options: { model?: string; language?: string },
  onHeard: (heard: Heard) => void,
  onLost: (error: Error) => void,
): Promise<Dictation> {
  const cancel = (path: string) => call("DELETE", path).catch(() => {});
  const connection = await connect<Heard>("dictation", options, onHeard, (error, path) => {
    void cancel(path);
    onLost(error);
  });
  return {
    async stop() {
      await connection.finish();
      return (await call<Heard>("POST", `${connection.path}/stop`)).text;
    },
    async cancel() {
      if (!connection.live()) return;
      connection.end();
      await cancel(connection.path);
    },
  };
}

export interface Recording {
  id: string;
  pause(): Promise<Meeting>;
  resume(): Promise<Meeting>;
  /** Turns the microphone off. The rest of the transcript follows. Read it with `speech.meeting`. */
  stop(): Promise<Meeting>;
}

/** Records the microphone as "You". `onState` also reports a recording that ended because of silence. */
export async function recordMeeting(
  options: MeetingOptions,
  onState: (meeting: Meeting) => void,
  onLost: (error: Error) => void,
): Promise<Recording> {
  const connection: Connection<Meeting> = await connect<Meeting>(
    "meetings",
    options,
    (state) => {
      if (state.status !== "recording" && state.status !== "paused") connection.end();
      onState(state);
    },
    (error, path) => {
      // What was recorded is worth keeping.
      void call<Meeting>("POST", `${path}/stop`).then(onState, () => {});
      onLost(error);
    },
  );
  const change = async (action: "pause" | "resume" | "stop") => {
    const state = await call<Meeting>("POST", `${connection.path}/${action}`);
    onState(state);
    return state;
  };
  onState(connection.first);
  return {
    id: connection.first.id,
    async pause() {
      await connection.mute(true);
      try {
        return await change("pause");
      } catch (error) {
        // Still recording, so nothing said from here on may be missed.
        await connection.mute(false).catch(() => {});
        throw error;
      }
    },
    async resume() {
      const state = await change("resume");
      await connection.mute(false);
      return state;
    },
    async stop() {
      await connection.finish();
      return change("stop");
    },
  };
}

export interface Listening {
  /** Delivers the last words, then turns the microphone off. */
  stop(): Promise<void>;
  cancel(): Promise<void>;
}

/** Dictation that hands over each new stretch of final words once. Null means no speech model is installed yet. */
export async function listen(add: (words: string) => void, onLost: (error: Error) => void): Promise<Listening | null> {
  if (!(await speech.models()).some((model) => model.status === "installed")) return null;
  let had = 0;
  const take = (text: string) => {
    const words = text.slice(had).trim();
    had = Math.max(had, text.length);
    if (words) add(words);
  };
  const dictation = await dictate({}, (heard) => take(heard.text), onLost);
  return { stop: async () => take(await dictation.stop()), cancel: () => dictation.cancel() };
}
