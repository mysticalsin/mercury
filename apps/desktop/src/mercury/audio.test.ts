// @vitest-environment node

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { type Heard, type Meeting, Refused, dictate, listen, recordMeeting, speech, transcribeFile } from "./audio";

const RATE = 48_000;

/** The audio thread's end of the port. */
let port: { onmessage: ((event: { data: object }) => void) | null; postMessage: (message: object) => void };
let muted: boolean[];
let context: { state: string; resume: () => Promise<void>; onstatechange: (() => void) | null };
let track: { stop: ReturnType<typeof vi.fn>; onended: (() => void) | null };
let requests: { method: string; path: string; query: URLSearchParams; body: unknown; headers: Record<string, string> }[];
let answer: (method: string, path: string) => object;

/** A quarter second of sound arrives. */
const sound = (samples = RATE / 4) => port.onmessage?.({ data: { pcm: new Int16Array(samples).buffer } });
const sent = (path: string) => requests.filter((r) => r.path.endsWith(path));

beforeEach(() => {
  muted = [];
  requests = [];
  track = { stop: vi.fn(), onended: null };
  answer = (_, path) => ({ id: "abc", status: path.startsWith("meetings") ? "recording" : "listening", text: "Hello." });
  vi.stubGlobal("fetch", async (url: string, init: RequestInit) => {
    const { pathname, searchParams } = new URL(url, "http://127.0.0.1");
    const path = pathname.replace("/api/voice/", "");
    const headers = init.headers as Record<string, string>;
    requests.push({ method: init.method!, path, query: searchParams, body: init.body, headers });
    const body = answer(init.method!, path) as { refuse?: number };
    return new Response(JSON.stringify(body), { status: body.refuse ?? 200 });
  });
  const getUserMedia = vi.fn(async () => ({ getTracks: () => [track], getAudioTracks: () => [track] }));
  vi.stubGlobal("navigator", { mediaDevices: { getUserMedia } });
  const node = { connect: (next: unknown) => next };
  vi.stubGlobal("AudioContext", class {
    sampleRate = RATE;
    state = "running";
    onstatechange = null;
    destination = node;
    constructor() {
      context = this;
    }
    audioWorklet = { addModule: async () => {} };
    resume = async () => {};
    close = async () => void (this.state = "closed");
    createMediaStreamSource = () => node;
  });
  vi.stubGlobal("AudioWorkletNode", class {
    connect = node.connect;
    port = (port = {
      onmessage: null,
      postMessage(message: object) {
        muted.push((message as { muted: boolean }).muted);
        queueMicrotask(() => port.onmessage?.({ data: { settled: true } }));
      },
    });
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe("dictation", () => {
  it("hands over each stretch of words once, and nothing before a model is installed", async () => {
    let status = "available";
    let text = "We start.";
    answer = (_, path) => (path === "models" ? { models: [{ status }] } : { id: "abc", status: "listening", text });
    const words: string[] = [];
    expect(await listen((w) => words.push(w), () => {})).toBeNull();
    expect(sent("dictation")).toEqual([]);
    status = "installed";
    const session = (await listen((w) => words.push(w), () => {}))!;
    sound();
    await vi.waitFor(() => expect(words).toEqual(["We start."]));
    text = "We start. We agree.";
    await session.stop();
    expect(words).toEqual(["We start.", "We agree."]);
  });

  it("streams the microphone in order and returns the final text", async () => {
    const heard: Heard[] = [];
    const dictation = await dictate({ language: "en" }, (h) => heard.push(h), () => {});
    expect(JSON.parse(requests[0].body as string)).toEqual({ language: "en" });
    sound();
    await vi.waitFor(() => expect(heard).toHaveLength(1));
    sound();
    sound();
    expect(await dictation.stop()).toBe("Hello.");
    const audio = sent("dictation/abc/audio");
    expect(audio.map((r) => [r.query.get("at"), r.query.get("rate")])).toEqual([["0", "48000"], ["250", "48000"], ["500", "48000"]]);
    expect(audio.every((r) => r.headers["X-Mercury"] === "local")).toBe(true);
    expect(requests.at(-1)!.path).toBe("dictation/abc/stop");
    expect(track.stop).toHaveBeenCalled();
  });

  it("sends the same sound again after a broken connection, then everything that waited", async () => {
    let broken = true;
    const works = answer;
    answer = (method, path) => {
      if (path.endsWith("audio") && broken) throw new TypeError("connection lost");
      return works(method, path);
    };
    const dictation = await dictate({}, () => {}, () => {});
    sound();
    await vi.waitFor(() => expect(sent("audio")).toHaveLength(1));
    sound();
    sound();
    broken = false;
    await dictation.stop();
    const audio = sent("audio").map((r) => [r.query.get("at"), (r.body as ArrayBuffer).byteLength]);
    expect(audio[0]).toEqual(["0", 24_000]);
    expect(audio.at(-1)).toEqual(["0", 72_000]);
  });

  it("turns the microphone off and says why when the server refuses or disappears", async () => {
    const lost = vi.fn();
    const works = answer;
    answer = (method, path) => (path.endsWith("audio") ? { refuse: 409, detail: "Choose a smaller model." } : works(method, path));
    await dictate({}, () => {}, lost);
    sound();
    await vi.waitFor(() => expect(lost).toHaveBeenCalledWith(new Refused("Choose a smaller model.")));
    expect(track.stop).toHaveBeenCalledTimes(1);
    expect(requests.at(-1)).toMatchObject({ method: "DELETE", path: "dictation/abc" });

    vi.useFakeTimers();
    answer = (method, path) => {
      if (path.endsWith("audio")) throw new TypeError("connection lost");
      return works(method, path);
    };
    const gone = vi.fn();
    await dictate({}, () => {}, gone);
    sound();
    await vi.advanceTimersByTimeAsync(14_000);
    expect(gone).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(3_000);
    expect(gone).toHaveBeenCalledTimes(1);
    expect(track.stop).toHaveBeenCalledTimes(2);
  });

  it("explains a denied microphone and never starts a session for it", async () => {
    const denied = Object.assign(new Error(), { name: "NotAllowedError" });
    vi.stubGlobal("navigator", { mediaDevices: { getUserMedia: async () => Promise.reject(denied) } });
    await expect(dictate({}, () => {}, () => {})).rejects.toThrow("may not use the microphone");
    expect(requests).toEqual([]);
  });

  it("releases the microphone when the server cannot start", async () => {
    answer = () => ({ refuse: 409, detail: "Download a speech model first." });
    await expect(dictate({}, () => {}, () => {})).rejects.toThrow("Download a speech model first.");
    expect(track.stop).toHaveBeenCalled();
  });
});

describe("meetings", () => {
  it("records the computer's sound as the others, and stops it with the recording", async () => {
    const stop = vi.fn();
    let hear = (_: Float32Array) => {};
    const computer = { start: async (heard: typeof hear) => ((hear = heard), stop), missing: vi.fn() };
    const recording = await recordMeeting({}, () => {}, () => {}, { computer });
    hear(new Float32Array([1, -2, 0]));
    await vi.waitFor(() => expect(sent("meetings/abc/audio")).toHaveLength(1));
    expect(sent("meetings/abc/audio")[0].query.toString()).toBe("speaker=others&rate=16000&at=0");
    expect(new Int16Array(sent("meetings/abc/audio")[0].body as ArrayBuffer)).toEqual(new Int16Array([32767, -32767, 0]));
    await recording.stop();
    expect(stop).toHaveBeenCalledTimes(1);
    hear(new Float32Array(100));
    expect(sent("meetings/abc/audio")).toHaveLength(1);
    expect(computer.missing).not.toHaveBeenCalled();
  });

  it("records as You, holds during a pause and stops after the last sound", async () => {
    const recording = await recordMeeting({ title: "Weekly" }, () => {}, () => {});
    sound();
    await recording.pause();
    expect(muted).toEqual([true]);
    await recording.resume();
    expect(muted).toEqual([true, false]);
    sound();
    await recording.stop();
    expect(requests.map((r) => r.path)).toEqual([
      "meetings", "meetings/abc/audio", "meetings/abc/pause", "meetings/abc/resume", "meetings/abc/audio", "meetings/abc/stop",
    ]);
    // Time during the pause does not count.
    expect(sent("audio").map((r) => [r.query.get("speaker"), r.query.get("at")])).toEqual([["you", "0"], ["you", "250"]]);
    await expect(recording.stop()).rejects.toThrow("already ended");
  });

  it("keeps listening when the server did not pause", async () => {
    const recording = await recordMeeting({}, () => {}, () => {});
    const works = answer;
    answer = (method, path) => (path.endsWith("pause") ? { refuse: 500, detail: "Not now." } : works(method, path));
    await expect(recording.pause()).rejects.toThrow("Not now.");
    expect(muted).toEqual([true, false]);
    sound();
    await vi.waitFor(() => expect(sent("audio")).toHaveLength(1));
  });

  it("takes the next microphone when one is unplugged while it starts", async () => {
    const lost = vi.fn();
    const works = answer;
    answer = (method, path) => {
      if (path === "meetings") track.onended?.();
      return works(method, path);
    };
    const recording = await recordMeeting({}, () => {}, lost);
    await vi.waitFor(() => expect(navigator.mediaDevices.getUserMedia).toHaveBeenCalledTimes(2));
    sound();
    await vi.waitFor(() => expect(sent("meetings/abc/audio")).toHaveLength(1));
    expect(lost).not.toHaveBeenCalled();
    await recording.stop();
  });

  it("goes on after the computer stopped the sound, or says that it could not", async () => {
    const lost = vi.fn();
    await recordMeeting({}, () => {}, lost);
    context.resume = vi.fn(async () => {});
    for (const state of ["running", "suspended", "interrupted"]) {
      context.state = state;
      context.onstatechange?.();
    }
    expect(context.resume).toHaveBeenCalledTimes(2);
    expect(lost).not.toHaveBeenCalled();
    context.resume = async () => Promise.reject(new Error());
    context.onstatechange?.();
    // The sound cannot be started again, so the microphone is opened anew.
    await vi.waitFor(() => expect(navigator.mediaDevices.getUserMedia).toHaveBeenCalledTimes(2));
    expect(lost).not.toHaveBeenCalled();
  });

  it("turns the microphone off when the server ends the recording because of silence", async () => {
    const states: Meeting[] = [];
    await recordMeeting({}, (m) => states.push(m), () => {});
    answer = () => ({ id: "abc", status: "transcribing", endedBy: "silence" });
    sound();
    await vi.waitFor(() => expect(states.at(-1)?.endedBy).toBe("silence"));
    expect(track.stop).toHaveBeenCalled();
  });

  it("goes on with the next microphone, keeps the time lost as silence and says how long it was", async () => {
    vi.useFakeTimers();
    const lost = vi.fn();
    const watch = { away: vi.fn(), back: vi.fn() };
    await recordMeeting({}, () => {}, lost, { microphone: watch });
    sound();
    await vi.advanceTimersByTimeAsync(10);
    const open = vi.mocked(navigator.mediaDevices.getUserMedia);
    const works = open.getMockImplementation()!;
    open.mockRejectedValue(new Error("none"));
    track.onended?.();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(watch.away).toHaveBeenCalledTimes(1);
    expect(watch.back).not.toHaveBeenCalled();
    open.mockImplementation(works);
    await vi.advanceTimersByTimeAsync(2_000);
    expect(watch.back).toHaveBeenCalledWith(10 + 2);
    sound();
    await vi.advanceTimersByTimeAsync(10);
    expect(lost).not.toHaveBeenCalled();
    const bytes = sent("meetings/abc/audio").reduce((sum, r) => sum + (r.body as ArrayBuffer).byteLength, 0);
    // Two quarter seconds of sound and twelve seconds of silence.
    expect(bytes).toBe(2 * (RATE / 2 + 12 * RATE));
    expect(JSON.parse(sent("meetings/abc/gap")[0].body as string)).toEqual({ seconds: 12 });
  });

  it("ends and saves the recording only after two minutes without any microphone", async () => {
    vi.useFakeTimers();
    const lost = vi.fn();
    await recordMeeting({}, () => {}, lost);
    vi.mocked(navigator.mediaDevices.getUserMedia).mockRejectedValue(new Error("none"));
    track.onended?.();
    await vi.advanceTimersByTimeAsync(118_000);
    expect(lost).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(4_000);
    expect(lost).toHaveBeenCalledTimes(1);
    expect(sent("meetings/abc/stop")).toHaveLength(1);
  });

  it("writes down the time without a microphone when the recording ends before one is back", async () => {
    vi.useFakeTimers();
    const recording = await recordMeeting({}, () => {}, () => {});
    sound();
    await vi.advanceTimersByTimeAsync(10);
    vi.mocked(navigator.mediaDevices.getUserMedia).mockRejectedValue(new Error("none"));
    track.onended?.();
    await vi.advanceTimersByTimeAsync(90_000);
    const stopped = recording.stop();
    await vi.advanceTimersByTimeAsync(10);
    await stopped;
    expect(JSON.parse(sent("meetings/abc/gap")[0].body as string)).toEqual({ seconds: 90 });
    const paths = requests.map((r) => r.path);
    expect(paths.indexOf("meetings/abc/gap")).toBeLessThan(paths.indexOf("meetings/abc/stop"));
  });

  it("writes down the two minutes without a microphone before it ends the recording for them", async () => {
    vi.useFakeTimers();
    await recordMeeting({}, () => {}, () => {});
    vi.mocked(navigator.mediaDevices.getUserMedia).mockRejectedValue(new Error("none"));
    track.onended?.();
    await vi.advanceTimersByTimeAsync(125_000);
    expect(sent("meetings/abc/gap").map((r) => JSON.parse(r.body as string))).toEqual([{ seconds: 120 }]);
    const paths = requests.map((r) => r.path);
    expect(paths.indexOf("meetings/abc/gap")).toBeLessThan(paths.indexOf("meetings/abc/stop"));
  });

  it("ends a dictation when its microphone is unplugged", async () => {
    const lost = vi.fn();
    await dictate({}, () => {}, lost);
    track.onended?.();
    expect(lost).toHaveBeenCalledTimes(1);
  });
});

it("decodes a sound file here and sends plain samples", async () => {
  vi.stubGlobal("OfflineAudioContext", class {
    decodeAudioData = async () => ({
      numberOfChannels: 2,
      sampleRate: 16_000,
      // A decoded MP3 can go beyond full volume.
      getChannelData: (i: number) => Float32Array.from([i, 0.5, -1, 1.2]),
    });
  });
  expect(await transcribeFile(new Blob(["mp3"]), { model: undefined, language: "fr" })).toBe("Hello.");
  expect(requests[0].query.toString()).toBe("rate=16000&language=fr");
  expect([...new Int16Array(requests[0].body as ArrayBuffer)]).toEqual([16_383, 16_383, -32_767, 32_767]);
});

it("reads and changes models and recordings on the local server", async () => {
  answer = () => ({ models: [], meetings: [], text: "You: Hi" });
  await speech.models();
  await speech.download("large-v3-turbo");
  await speech.stopDownload("large-v3-turbo");
  await speech.deleteModel("large-v3-turbo");
  await speech.meetings();
  await speech.meeting("abc", 7);
  expect(await speech.transcript("abc")).toBe("You: Hi");
  await speech.recover("abc");
  await speech.stopMeeting("abc");
  await speech.deleteAudio("abc");
  await speech.deleteMeeting("abc");
  expect(requests.map((r) => `${r.method} ${r.path}${r.query.size ? `?${r.query}` : ""}`)).toEqual([
    "GET models",
    "POST models/large-v3-turbo/download",
    "DELETE models/large-v3-turbo/download",
    "DELETE models/large-v3-turbo",
    "GET meetings",
    "GET meetings/abc?after=7",
    "GET meetings/abc/transcript",
    "POST meetings/abc/recover",
    "POST meetings/abc/stop",
    "DELETE meetings/abc/audio",
    "DELETE meetings/abc",
  ]);
});
