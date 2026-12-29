// Microphone capture and speech for Mercury. Sound goes to the server on this computer and nowhere else.

import { allowing, askOnce } from "./ask";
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
  /** A side that sends sound in which nobody has been heard for 30 seconds. */
  quiet?: [boolean, boolean];
  lines: number;
  audioBytes: number;
  endedBy: "person" | "silence" | "disk" | null;
  error: string | null;
  /** The meeting note that was made of it. */
  note?: string | null;
  /** The id of the vault folder that was open when it began. */
  folder?: string | null;
  /** Mercury ended in the middle of it once. */
  crashed?: boolean;
  /** A first version of the sentence each side is saying. */
  drafts?: [string, string];
  lowDisk?: boolean;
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
  attendees?: string[];
  department?: string;
  /** The person said that everyone knows. */
  consent?: boolean;
}

/** The person's own words: names to expect, and what to write for what a model hears. */
export interface OwnWords {
  words: string[];
  pairs: { heard: string; write: string }[];
}

/** An answer from the server that says no. Repeating the request would not help. */
export class Refused extends Error {}
/** The person called it off before it began. */
export class Cancelled extends Error {}

async function call<T>(method: string, path: string, body?: ArrayBuffer | object, signal?: AbortSignal, allowed?: string): Promise<T> {
  const raw = body === undefined || body instanceof ArrayBuffer;
  const response = await fetch(`/api/voice/${path}`, {
    method,
    headers: { "X-Mercury": "local", "Content-Type": raw ? "application/octet-stream" : "application/json", ...(allowed ? allowing(allowed) : {}) },
    body: raw ? body : JSON.stringify(body),
    signal,
  });
  const answer = await response.json().catch(() => ({}));
  if (response.status === 403 && answer.ask && !allowed && (await askOnce(answer.detail))) return call<T>(method, path, body, signal, answer.ask);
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
  describe: (meeting: string, details: { title?: string; attendees?: string[]; department?: string }) =>
    call<Meeting>("POST", `meetings/${id(meeting)}/details`, details),
  /** There was no microphone for this long. */
  gap: (meeting: string, seconds: number) => call<Meeting>("POST", `meetings/${id(meeting)}/gap`, { seconds }),
  words: () => call<OwnWords>("GET", "words"),
  setWords: (words: OwnWords) => call<OwnWords>("PUT", "words", words),
  deleteAudio: (meeting: string) => call<Meeting>("DELETE", `meetings/${id(meeting)}/audio`),
  deleteMeeting: (meeting: string) => call<{ ok: true }>("DELETE", `meetings/${id(meeting)}`),
};

/** The server takes one stretch of sound per request, and the engine reads half a minute at a time. */
const PIECE_SECONDS = 30;

/** Where to end a piece: at the quietest tenth of a second of its last third, so no word is cut in two. */
function cut(sound: Float32Array, from: number, rate: number): number {
  const most = from + PIECE_SECONDS * rate;
  if (most >= sound.length) return sound.length;
  const step = Math.round(rate / 10);
  let best = most;
  let quietest = Infinity;
  for (let at = most - (PIECE_SECONDS / 3) * rate; at + step <= most; at += step) {
    let energy = 0;
    for (let i = at; i < at + step; i++) energy += sound[i] * sound[i];
    if (energy < quietest) [quietest, best] = [energy, at + (step >> 1)];
  }
  return best;
}

/** Decoded sound can go beyond full volume, where 16-bit numbers would wrap around. */
const to16 = (sound: Float32Array): ArrayBuffer => Int16Array.from(sound, (x) => Math.max(-1, Math.min(1, x)) * 32767).buffer;

/** `[03:12]`, as the lines of a meeting note start. */
function stamp(ms: number): string {
  const all = Math.floor(ms / 1000);
  const two = (n: number) => String(n).padStart(2, "0");
  return `[${all >= 3600 ? `${Math.floor(all / 3600)}:` : ""}${two(Math.floor(all / 60) % 60)}:${two(all % 60)}]`;
}

/** Words in a sound or video file of any type this window can play, each line with its time. `progress` runs from 0 to 1. */
export async function transcribeFile(
  file: Blob,
  options: { model?: string; language?: string; signal?: AbortSignal; progress?: (done: number) => void } = {},
): Promise<string> {
  const { signal, progress } = options;
  let sound: AudioBuffer;
  try {
    sound = await new OfflineAudioContext(1, 1, 16_000).decodeAudioData(await file.arrayBuffer());
  } catch {
    throw new Refused("This file has no sound Mercury can read.");
  }
  signal?.throwIfAborted();
  const channels = Array.from({ length: sound.numberOfChannels }, (_, i) => sound.getChannelData(i));
  const mono =
    channels.length === 1 ? channels[0] : channels[0].map((_, i) => channels.reduce((sum, c) => sum + c[i], 0) / channels.length);
  const rate = sound.sampleRate;
  const query = new URLSearchParams({ rate: String(rate) });
  if (options.model) query.set("model", options.model);
  if (options.language) query.set("language", options.language);
  const words: string[] = [];
  const timed: string[] = [];
  for (let from = 0, to = 0; from < mono.length; from = to) {
    to = cut(mono, from, rate);
    const answer = await call<{ text: string; spans?: { start: number; text: string }[] }>(
      "POST",
      `transcribe?${query}`,
      to16(mono.subarray(from, to)),
      signal,
    );
    signal?.throwIfAborted();
    if (answer.text) words.push(answer.text);
    const before = (from * 1000) / rate;
    for (const span of answer.spans ?? []) if (span.text.trim()) timed.push(`${stamp(before + span.start)} ${span.text.trim()}`);
    progress?.(to / mono.length);
  }
  return timed.length ? timed.join("\n") : words.join(" ");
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

/** `rate` keeps the samples of a replacement like those before it. */
async function openMicrophone(deliver: (pcm: ArrayBuffer) => void, lost: () => void, rate?: number): Promise<Microphone> {
  if (!navigator.mediaDevices?.getUserMedia) throw new Error("This window cannot use a microphone.");
  const audio = { channelCount: 1, echoCancellation: true, noiseSuppression: true, autoGainControl: true };
  const stream = await navigator.mediaDevices.getUserMedia({ audio }).catch((error: Error) => {
    throw new Error(denied[error.name] ?? "The microphone could not be opened.");
  });
  const context = new AudioContext(rate ? { sampleRate: rate } : undefined);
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
      for (let size = this.waiting[0].byteLength; count < this.waiting.length && size < REQUEST_BYTES; count++)
        size += this.waiting[count].byteLength;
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
  muted(): boolean;
  /** Milliseconds the microphone has delivered, which leaves out pauses. */
  heard(): number;
  /** Runs when the microphone goes off, or at once if it already is. */
  onEnd(then: () => void): void;
  mute(muted: boolean): Promise<void>;
  /** Delivers everything heard so far and turns the microphone off. */
  finish(): Promise<void>;
  end(): void;
}

const AGAIN_MS = 2_000;
/** A meeting ends only after this long without any microphone. */
const WITHOUT_MS = 120_000;

/** What a recording says about its microphone. */
export interface MicrophoneWatch {
  away(): void;
  /** Another one records. `seconds` were lost. */
  back(seconds: number): void;
}

/** The microphone opens first, so a permission prompt never counts as part of the recording. */
async function connect<T extends { id: string }>(
  kind: "dictation" | "meetings",
  options: object,
  onAnswer: (state: T) => void,
  onLost: (error: Error, path: string) => void,
  signal?: AbortSignal,
  watch?: MicrophoneWatch & { gap(path: string, seconds: number): Promise<unknown> },
): Promise<Connection<T>> {
  let path = "";
  let live = true;
  let muted = false;
  let samples = 0;
  const closers: (() => void)[] = [];
  let early: Error | null = null;
  const lose = (error: Error) => {
    if (!live) return;
    end();
    if (path) onLost(error, path);
    else early = error;
  };
  const outbox = new Outbox(lose);
  const deliver = (pcm: ArrayBuffer) => {
    samples += pcm.byteLength / 2;
    outbox.add(pcm);
  };
  let away = false;
  /** Milliseconds without a microphone, up to `since`. */
  let without = 0;
  let since = 0;
  const missing = () => Math.round((without + (muted ? 0 : Date.now() - since)) / 1000);
  // A meeting takes the next microphone. Dictation ends.
  const lost = () => (watch ? void replace() : lose(new Error("The microphone was disconnected.")));
  let microphone = await openMicrophone(deliver, lost);
  const replace = async () => {
    if (!live || away) return;
    away = true;
    const { rate } = microphone;
    microphone.close();
    watch!.away();
    without = 0;
    for (since = Date.now(); live; since = Date.now()) {
      const next = await openMicrophone(deliver, lost, rate).catch(() => null);
      // Ended meanwhile, or the gap was already reported because the person stopped.
      if (!live || !away) return next?.close();
      if (next) {
        // The lost time is silence, so that what follows keeps its time.
        for (let left = Math.round((without * rate) / 1000); left > 0; left -= REQUEST_BYTES / 2)
          deliver(new ArrayBuffer(2 * Math.min(left, REQUEST_BYTES / 2)));
        microphone = next;
        away = false;
        if (muted) await next.mute(true);
        const seconds = Math.round(without / 1000);
        watch!.back(seconds);
        if (path && seconds) void watch!.gap(path, seconds);
        return;
      }
      await new Promise((resolve) => setTimeout(resolve, AGAIN_MS));
      if (!muted) without += Date.now() - since;
      if (without >= WITHOUT_MS && live) {
        // The server takes a gap only while the recording runs.
        await report(Math.round(without / 1000));
        return lose(new Error("There was no microphone for two minutes, so the recording ended."));
      }
    }
  };
  const report = async (seconds: number) => {
    away = false;
    if (path && seconds) await watch!.gap(path, seconds);
  };
  const end = () => {
    live = false;
    microphone.close();
    outbox.close();
    closers.splice(0).forEach((close) => close());
  };
  const calledOff = () => {
    if (!signal?.aborted) return;
    end();
    if (path) void call("DELETE", path).catch(() => {});
    throw new Cancelled("Cancelled.");
  };
  calledOff();
  let first: T;
  try {
    first = await call<T>("POST", kind, options);
  } catch (error) {
    end();
    throw error;
  }
  path = `${kind}/${id(first.id)}`;
  // A meeting has to stop before it can be deleted, so one called off this late is stopped first.
  if (signal?.aborted && kind === "meetings") await call("POST", `${path}/stop`).catch(() => {});
  calledOff();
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
  const mute = async (on: boolean) => {
    check();
    muted = on;
    if (!away) await microphone.mute(on);
    await outbox.empty();
    check();
  };
  const finish = async () => {
    const lost = away ? missing() : 0;
    await mute(true);
    // No microphone came back, so this is the last chance to say how long there was none.
    if (away) await report(lost);
    end();
  };
  return {
    first,
    path,
    live: () => live,
    muted: () => muted,
    heard: () => (samples * 1000) / rate,
    onEnd: (then) => (live ? void closers.push(then) : then()),
    mute,
    finish,
    end,
  };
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

/** What the computer plays, as 16 kHz mono samples. Only the Mac app has it. */
export interface ComputerSound {
  /** Resolves with the function that stops it. `ended` means the system stopped it. */
  start(heard: (samples: Float32Array) => void, ended: () => void): Promise<() => unknown>;
  /** Says why the other side is not, or is no longer, recorded. The microphone carries on. */
  missing(reason: string): void;
}

const COMPUTER_RATE = 16_000;

/** Records the computer's sound as "Others" beside the microphone. Returns what stops it. */
function hearOthers<T>(connection: Connection<T>, computer: ComputerSound, onAnswer: (state: T) => void) {
  let on = true;
  let sent = 0;
  let halt: (() => unknown) | null = null;
  const stop = () => {
    on = false;
    void halt?.();
    halt = null;
  };
  const lose = (reason: string) => {
    if (!on || !connection.live()) return;
    stop();
    computer.missing(reason);
  };
  const outbox = new Outbox((error) => lose(error.message));
  outbox.start(async (pcm, sample) => {
    const at = Math.round((sample * 1000) / COMPUTER_RATE);
    const path = `${connection.path}/audio?speaker=others&rate=${COMPUTER_RATE}&at=${at}`;
    const answer = await call<T>("POST", path, pcm, AbortSignal.timeout(GONE_MS));
    if (connection.live()) onAnswer(answer);
  });
  const add = (samples: Float32Array) => {
    if (!on || !connection.live() || connection.muted()) return;
    // The microphone is the clock of the recording. A side that starts late or skips is filled with silence.
    let gap = Math.round((connection.heard() * COMPUTER_RATE) / 1000) - samples.length - sent;
    if (gap > COMPUTER_RATE / 2) {
      sent += gap;
      for (; gap > 0; gap -= REQUEST_BYTES / 2) outbox.add(new ArrayBuffer(2 * Math.min(gap, REQUEST_BYTES / 2)));
    }
    sent += samples.length;
    outbox.add(to16(samples));
  };
  connection.onEnd(() => {
    stop();
    outbox.close();
  });
  if (on) {
    computer.start(add, () => lose("The computer stopped sharing its sound.")).then(
      (stopIt) => (on ? (halt = stopIt) : void stopIt()),
      (error) => lose(error instanceof Error ? error.message : String(error)),
    );
  }
  return { stop, empty: () => outbox.empty() };
}

/** Records the microphone as "You" and, if given, the computer as "Others". `onState` also reports a recording that ended because of silence. */
export async function recordMeeting(
  options: MeetingOptions,
  onState: (meeting: Meeting) => void,
  onLost: (error: Error) => void,
  { computer, signal, microphone }: { computer?: ComputerSound; signal?: AbortSignal; microphone?: MicrophoneWatch } = {},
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
    signal,
    {
      away: () => microphone?.away(),
      back: (seconds) => microphone?.back(seconds),
      gap: (path, seconds) => call("POST", `${path}/gap`, { seconds }).catch(() => {}),
    },
  );
  const state = (meeting: Meeting) => {
    if (connection.live()) onState(meeting);
  };
  const others = computer && hearOthers(connection, computer, state);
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
      await others?.empty();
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
      others?.stop();
      await others?.empty();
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

/** The recording Mercury makes itself. It needs no window: a reload or a closed window changes nothing. */
export interface NativeRecording {
  available: boolean;
  meeting: Meeting | null;
  computer: boolean;
  warnings: string[];
}

export const nativeRecorder = {
  status: () => call<NativeRecording>("GET", "recorder"),
  start: (options: MeetingOptions) => call<Meeting>("POST", "recorder/start", options),
  act: (action: "pause" | "resume" | "stop") => call<Meeting>("POST", `recorder/${action}`),
};
