/// <reference types="vite/client" />
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { keep, keptText } from "../mercury/kept";
import { files, recorder, reset, snapshot } from "../mercury/recorder";
import { markNext } from "../mark";
import { Section } from "../mercury/Section";
import { MeetingsView } from "../mercury/views/MeetingsView";
import * as native from "../native";

const RATE = 48_000;
const NOTE = { id: "mtg-9", title: "Weekly", decisions: ["a"], actionItems: [], risks: [] };

let requests: { method: string; path: string; query: URLSearchParams; body: unknown; signal?: AbortSignal | null }[];
let server: { status: string; lines: object[]; models: string; down: boolean; left: object[]; text: string; folder: string; title: string; hold?: Promise<void> };
let port: { onmessage: ((event: { data: object }) => void) | null; postMessage: (message: object) => void };
let track: { stop: ReturnType<typeof vi.fn>; onended: (() => void) | null };
let getUserMedia: ReturnType<typeof vi.fn>;
let computer: { hear: (samples: Float32Array) => void; ended: () => void };
let decoded: Float32Array;

const meeting = () => ({
  id: "abc", title: server.title, status: server.status, started: Date.UTC(2026, 11, 23, 15), recorded: 120_000,
  transcribed: 0, endedBy: null, error: null, audioBytes: 10,
});
const sent = (method: string, path: string) => requests.filter((r) => r.method === method && r.path === path);
const click = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));
/** A quarter second arrives from the microphone. */
const sound = () => act(async () => void port.onmessage?.({ data: { pcm: new Int16Array(RATE / 4).buffer } }));

beforeEach(() => {
  reset();
  for (const key of ["title", "department", "attendees", "transcript", "form"]) keep(`meeting.${key}`, "");
  requests = [];
  server = { status: "recording", lines: [], models: "installed", down: false, left: [], text: "Hello there.", folder: "", title: "" };
  track = { stop: vi.fn(), onended: null };
  decoded = new Float32Array(16_000).fill(0.2);
  vi.stubGlobal("fetch", async (url: string, init: RequestInit = {}) => {
    const { pathname, searchParams } = new URL(url, "http://127.0.0.1");
    const path = pathname.replace("/api/voice/", "").replace("/api/", "");
    const method = init.method ?? "GET";
    requests.push({ method, path, query: searchParams, body: init.body, signal: init.signal });
    if (server.down) throw new TypeError("offline");
    let body: object = meeting();
    if (path === "models") body = { models: [{ id: "base", status: server.models }] };
    else if (path === "meetings" && method === "GET") body = { meetings: server.left };
    else if (path === "meetings" && method === "POST") body = meeting();
    else if (path === "meetings" ) body = { ok: true, meeting: NOTE };
    else if (path === "transcribe") {
      await server.hold;
      body = { text: server.text };
    } else if (path === "overview")
      body = { workspace_path: server.folder, meetings: [], notes: [], tasks: [] };
    else if (path === "meetings/abc" && method === "GET")
      body = { meeting: meeting(), lines: server.lines.slice(Number(searchParams.get("after") ?? 0)) };
    else if (path === "meetings/abc/pause") server.status = "paused", (body = meeting());
    else if (path === "meetings/abc/resume") server.status = "recording", (body = meeting());
    else if (path === "meetings/abc/stop") server.status = "transcribing", (body = meeting());
    // The note goes through the vault's route, which shares its name with the recordings.
    if (url.startsWith("/api/meetings") && method === "POST") body = { ok: true, meeting: NOTE };
    return new Response(JSON.stringify(body), { status: 200 });
  });
  getUserMedia = vi.fn(async () => ({ getTracks: () => [track], getAudioTracks: () => [track] }));
  Object.defineProperty(navigator, "mediaDevices", { value: { getUserMedia }, configurable: true });
  const node = { connect: (next: unknown) => next };
  vi.stubGlobal("AudioContext", class {
    sampleRate = RATE;
    state = "running";
    destination = node;
    audioWorklet = { addModule: async () => {} };
    resume = async () => {};
    close = async () => void (this.state = "closed");
    createMediaStreamSource = () => node;
  });
  vi.stubGlobal("AudioWorkletNode", class {
    connect = node.connect;
    port = (port = {
      onmessage: null,
      postMessage: () => void queueMicrotask(() => port.onmessage?.({ data: { settled: true } })),
    });
  });
  vi.stubGlobal("OfflineAudioContext", class {
    decodeAudioData = async (bytes: ArrayBuffer) => {
      if (bytes.byteLength === 3) throw new Error("bad");
      return { numberOfChannels: 1, sampleRate: 16_000, getChannelData: () => decoded };
    };
  });
  Blob.prototype.arrayBuffer ??= function (this: Blob) {
    return new Promise<ArrayBuffer>((resolve) => {
      const reader = new FileReader();
      reader.onload = () => resolve(reader.result as ArrayBuffer);
      reader.readAsArrayBuffer(this);
    });
  };
});

afterEach(() => {
  cleanup();
  reset();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const overview = { meetings: [] } as never;
function page() {
  const props = { overview, enterprise: null, onSetupSpeech: vi.fn(), onRefresh: vi.fn(), say: vi.fn() };
  return { ...render(<MeetingsView {...props} />), props };
}
function mac() {
  vi.spyOn(native, "can").mockImplementation((ability) => ability === "computerSound");
  const stopped = vi.spyOn(native, "stopHearing").mockResolvedValue(null);
  const hear = vi.spyOn(native, "hearComputer").mockImplementation(async (heard, ended) => {
    computer = { hear: heard, ended };
    return null;
  });
  return { hear, stopped };
}
async function record() {
  click("Record meeting");
  fireEvent.click(screen.getByRole("checkbox", { name: "Everyone in this meeting knows it is being recorded" }));
  click("Start recording");
  await screen.findByText("● Recording");
}
const lines = [
  { seq: 1, speaker: "others", start: 900, end: 1500, text: "We agreed to ship." },
  { seq: 0, speaker: "you", start: 0, end: 800, text: "Shall we ship?" },
];

describe("consent", () => {
  it("opens nothing until the tick, and asks for it anew each time", async () => {
    const { hear } = mac();
    page();
    click("Record meeting");
    const tick = screen.getByRole("checkbox", { name: /Everyone in this meeting knows/ });
    expect(tick).not.toBeChecked();
    expect(screen.getByRole("button", { name: "Start recording" })).toBeDisabled();
    await recorder.start(false);
    expect(getUserMedia).not.toHaveBeenCalled();
    expect(hear).not.toHaveBeenCalled();
    expect(sent("POST", "meetings")).toEqual([]);
    fireEvent.click(tick);
    fireEvent.keyDown(tick, { key: "Escape" });
    click("Record meeting");
    expect(screen.getByRole("checkbox", { name: /Everyone/ })).not.toBeChecked();
    expect(getUserMedia).not.toHaveBeenCalled();
  });

  it("says a browser records the microphone only", async () => {
    const hear = vi.spyOn(native, "hearComputer");
    page();
    click("Record meeting");
    expect(screen.getByRole("group", { name: "Before recording" })).toHaveTextContent("Microphone only");
    click("Not now");
    await record();
    expect(screen.getByText("Microphone only")).toBeInTheDocument();
    expect(hear).not.toHaveBeenCalled();
  });

  it("offers a speech model instead of listening when none is installed, and downloads nothing", async () => {
    server.models = "available";
    const { props } = page();
    click("Record meeting");
    fireEvent.click(screen.getByRole("checkbox", { name: /Everyone/ }));
    click("Start recording");
    await waitFor(() => expect(props.onSetupSpeech).toHaveBeenCalled());
    expect(getUserMedia).not.toHaveBeenCalled();
    expect(requests.filter((r) => r.path.includes("download"))).toEqual([]);
  });
});

describe("recording", () => {
  it("records both sides, shows the words and writes the note", async () => {
    const { hear, stopped } = mac();
    const { props } = page();
    keep("meeting.title", "Weekly");
    await record();
    expect(hear).toHaveBeenCalledTimes(1);
    expect(screen.getByText("Microphone and computer sound")).toBeInTheDocument();
    expect(screen.getByLabelText("Elapsed time")).toHaveTextContent("00:00");
    expect(JSON.parse(sent("POST", "meetings")[0].body as string)).toEqual({ title: "Weekly", keepAudio: false });
    await sound();
    act(() => computer.hear(new Float32Array(4000).fill(0.5)));
    await waitFor(() => expect(sent("POST", "meetings/abc/audio").map((r) => r.query.get("speaker")).sort()).toEqual(["others", "you"]));
    const others = sent("POST", "meetings/abc/audio").find((r) => r.query.get("speaker") === "others")!;
    expect([others.query.get("rate"), others.query.get("at")]).toEqual(["16000", "0"]);
    server.lines = lines;
    const log = screen.getByRole("log", { name: "Live transcript" });
    await waitFor(() => expect(log).toHaveTextContent("You: Shall we ship?Others: We agreed to ship."), { timeout: 3000 });

    click("Stop recording");
    await screen.findByText(/Writing the transcript/);
    expect(track.stop).toHaveBeenCalled();
    expect(stopped).toHaveBeenCalled();
    expect(sent("DELETE", "meetings/abc")).toEqual([]);
    server.status = "done";
    await waitFor(() => expect(props.say).toHaveBeenCalledWith("Saved “Weekly” (1 decisions, 0 actions, 0 risks)"), { timeout: 3000 });
    const note = requests.find((r) => r.method === "POST" && typeof r.body === "string" && r.body.includes("transcript"))!;
    expect(JSON.parse(note.body as string)).toMatchObject({
      title: expect.stringContaining("Meeting 2026-12-23"),
      transcript: "You: Shall we ship?\nOthers: We agreed to ship.",
      durationMinutes: 2,
      // So that finishing the same recording again cannot make a second note.
      recording: "abc",
    });
    expect(sent("DELETE", "meetings/abc")).toHaveLength(1);
    expect(requests.some((r) => r.path.includes("actions-to-tasks"))).toBe(false);
  });

  it("fills the time before the computer's sound starts with silence, so the sides line up", async () => {
    mac();
    page();
    await record();
    for (let i = 0; i < 8; i++) await sound();
    act(() => computer.hear(new Float32Array(4000).fill(0.5)));
    await waitFor(() => {
      const bytes = sent("POST", "meetings/abc/audio").filter((r) => r.query.get("speaker") === "others");
      expect(bytes.reduce((sum, r) => sum + (r.body as ArrayBuffer).byteLength, 0)).toBe(2 * 2 * 16_000);
    });
  });

  it("pauses and resumes, and keeps nothing of the computer's sound while paused", async () => {
    mac();
    page();
    await record();
    click("Pause");
    await screen.findByText(/Nothing is being recorded/);
    act(() => computer.hear(new Float32Array(4000)));
    expect(sent("POST", "meetings/abc/audio")).toEqual([]);
    click("Resume");
    await screen.findByText("● Recording");
  });

  it("carries on with the microphone, and says so, when the computer's sound is refused or lost", async () => {
    const { hear } = mac();
    hear.mockRejectedValueOnce("Screen Recording is not allowed.");
    page();
    await record();
    expect(await screen.findByRole("alert")).toHaveTextContent("Only your microphone is being recorded. Screen Recording is not allowed.");
    expect(screen.getByText("Microphone only")).toBeInTheDocument();
    click("Stop recording");
    await screen.findByText(/Writing the transcript/);
    server.status = "done";
    await waitFor(() => expect(snapshot().phase).toBe("idle"), { timeout: 3000 });
    server.status = "recording";
    await record();
    act(() => computer.ended());
    expect(await screen.findByRole("alert")).toHaveTextContent("stopped sharing its sound");
    expect(screen.getByText("● Recording")).toBeInTheDocument();
  });

  it("says a lost microphone ended the recording and keeps what was heard", async () => {
    const { stopped } = mac();
    server.lines = lines;
    page();
    await record();
    await waitFor(() => expect(snapshot().lines).toHaveLength(2), { timeout: 3000 });
    act(() => track.onended!());
    expect(await screen.findByRole("alert")).toHaveTextContent("The microphone was disconnected. What was heard is kept.");
    expect(sent("POST", "meetings/abc/stop")).toHaveLength(1);
    expect(stopped).toHaveBeenCalled();
    expect(screen.getByRole("log")).toHaveTextContent("Shall we ship?");
    expect(screen.queryByText("● Recording")).not.toBeInTheDocument();
  });

  it("says when the server stops answering and keeps what was heard", async () => {
    server.lines = lines;
    page();
    await record();
    await waitFor(() => expect(snapshot().lines).toHaveLength(2), { timeout: 3000 });
    server.down = true;
    click("Stop recording");
    expect(await screen.findByRole("alert", undefined, { timeout: 3000 })).toHaveTextContent("What was heard is shown here.");
    expect(screen.getByRole("log")).toHaveTextContent("We agreed to ship.");
    expect(track.stop).toHaveBeenCalled();
  });

  it("says a refused microphone and records nothing", async () => {
    getUserMedia.mockRejectedValue(Object.assign(new Error(), { name: "NotAllowedError" }));
    page();
    click("Record meeting");
    fireEvent.click(screen.getByRole("checkbox", { name: /Everyone/ }));
    click("Start recording");
    expect(await screen.findByRole("alert")).toHaveTextContent("may not use the microphone");
    expect(sent("POST", "meetings")).toEqual([]);
  });

  it("can be called off while it starts, and then never listens", async () => {
    let allow = () => {};
    const stream = { getTracks: () => [track], getAudioTracks: () => [track] };
    getUserMedia.mockImplementation(() => new Promise((resolve) => (allow = () => resolve(stream))));
    const { hear } = mac();
    page();
    click("Record meeting");
    fireEvent.click(screen.getByRole("checkbox", { name: /Everyone/ }));
    click("Start recording");
    await screen.findByText("Starting…");
    await waitFor(() => expect(getUserMedia).toHaveBeenCalled());
    click("Stop recording");
    await act(async () => allow());
    await waitFor(() => expect(track.stop).toHaveBeenCalled());
    expect(sent("POST", "meetings")).toEqual([]);
    expect(hear).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Record meeting" })).toBeInTheDocument();
  });

  it("starts once however often it is asked", async () => {
    await Promise.all([recorder.start(true), recorder.start(true)]);
    await recorder.start(true);
    expect(getUserMedia).toHaveBeenCalledTimes(1);
    expect(sent("POST", "meetings")).toHaveLength(1);
  });

  it("keeps recording when the page is left, shows it there, and shows it again on return", async () => {
    const first = page();
    await record();
    expect(screen.queryByRole("region", { name: "Meeting recording" })).not.toBeInTheDocument();
    first.unmount();
    const badge = screen.getByRole("region", { name: "Meeting recording" });
    expect(within(badge).getByRole("status")).toHaveTextContent("Recording meeting");
    expect(within(badge).getByRole("button", { name: "Open Meetings" })).toBeInTheDocument();
    expect(track.stop).not.toHaveBeenCalled();
    page();
    expect(screen.getByText("● Recording")).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Meeting recording" })).not.toBeInTheDocument();
    cleanup();
    fireEvent.click(screen.getByRole("button", { name: "Stop recording" }));
    await waitFor(() => expect(track.stop).toHaveBeenCalled());
  });

  it("offers to recover a recording that was cut off", async () => {
    server.status = "interrupted";
    server.left = [{ ...meeting(), title: "Cut off" }];
    page();
    fireEvent.click(await screen.findByRole("button", { name: "Recover: Cut off" }));
    await waitFor(() => expect(sent("POST", "meetings/abc/recover")).toHaveLength(1));
    click("Delete: Cut off");
    expect(sent("DELETE", "meetings/abc")).toEqual([]);
  });

  it("uses native controls that the keyboard reaches", async () => {
    page();
    await record();
    for (const name of ["Pause", "Stop recording"]) {
      const button = screen.getByRole("button", { name });
      expect(button.tagName).toBe("BUTTON");
      expect(button).not.toHaveAttribute("tabindex", "-1");
    }
    expect(screen.getByRole("button", { name: "Stop recording" })).toHaveFocus();
    expect(screen.getByRole("button", { name: "Live Dictate" })).toBeDisabled();
  });
});

describe("files", () => {
  const file = (name: string, type: string, text = "sound!") => new File([text], name, { type });
  const choose = (...chosen: File[]) => act(async () => void fireEvent.change(screen.getByTestId("lb-audio-file"), { target: { files: chosen } }));
  const drop = (...chosen: File[]) =>
    act(async () => void fireEvent.drop(screen.getByTestId("lb-meetings-view"), { dataTransfer: { types: ["Files"], files: chosen } }));

  it("transcribes a dropped audio file and video into the transcript, one after the other", async () => {
    page();
    await drop(file("call.mp3", "audio/mpeg"), file("demo.mp4", "video/mp4"));
    await waitFor(() => expect(keptText("meeting.transcript")).toBe("Hello there.\nHello there.\n"));
    expect(keptText("meeting.title")).toBe("call");
    expect(screen.getByTestId("lb-meeting-transcript-input")).toHaveValue("Hello there.\nHello there.\n");
    expect(screen.getAllByText("Added to the transcript below")).toHaveLength(2);
    expect(getUserMedia).not.toHaveBeenCalled();
  });

  it("sends a long file in pieces of at most half a minute, cut where it is quiet", async () => {
    decoded = new Float32Array(70 * 16_000).fill(0.2);
    decoded.fill(0, 25 * 16_000, 26 * 16_000);
    page();
    await choose(file("long.wav", "audio/wav"));
    await screen.findByText("Added to the transcript below");
    const sizes = sent("POST", "transcribe").map((r) => (r.body as ArrayBuffer).byteLength / 32_000);
    expect(sizes.length).toBe(3);
    expect(Math.max(...sizes)).toBeLessThanOrEqual(30);
    expect(sizes[0]).toBeGreaterThan(25);
    expect(sizes[0]).toBeLessThan(26);
  });

  it("shows progress and can be cancelled", async () => {
    let answer = () => {};
    const real = fetch;
    vi.stubGlobal("fetch", (url: string, init: RequestInit) =>
      url.includes("transcribe")
        ? new Promise((resolve, reject) => {
            init.signal!.addEventListener("abort", () => reject(init.signal!.reason));
            answer = () => resolve(new Response("{}"));
          })
        : real(url, init),
    );
    page();
    await choose(file("call.mp3", "audio/mpeg"), file("next.mp3", "audio/mpeg"));
    expect(screen.getByRole("progressbar", { name: "Transcribing call.mp3" })).toBeInTheDocument();
    click("Cancel next.mp3");
    click("Cancel call.mp3");
    await waitFor(() => expect(screen.getAllByText("Cancelled")).toHaveLength(2));
    expect(keptText("meeting.transcript")).toBe("");
    answer();
  });

  it("refuses in plain words", async () => {
    server.text = "";
    page();
    await drop(file("plan.pdf", "application/pdf"), file("empty.mp3", "audio/mpeg", ""), file("bad.mp3", "audio/mpeg", "bad"), file("hush.mp3", "audio/mpeg"));
    expect(await screen.findByText("This is not a sound or video file.")).toBeInTheDocument();
    expect(screen.getByText("This file is empty.")).toBeInTheDocument();
    expect(await screen.findByText("This file has no sound Mercury can read.")).toBeInTheDocument();
    expect(await screen.findByText("No speech was found in this file.")).toBeInTheDocument();
  });

  it("offers a speech model when none is installed", async () => {
    server.models = "available";
    const { props } = page();
    await choose(file("call.mp3", "audio/mpeg"));
    expect(props.onSetupSpeech).toHaveBeenCalled();
    expect(sent("POST", "transcribe")).toEqual([]);
  });
});

describe("after another vault folder is opened", () => {
  const host = { say: vi.fn(), go: vi.fn(), open: vi.fn(), alerts: vi.fn(), speechSetup: vi.fn() };
  const title = () => screen.getByTestId("lb-meeting-title-input");
  const names = () => screen.getByPlaceholderText("Names separated by commas");
  const type = (box: HTMLElement, value: string) => fireEvent.change(box, { target: { value } });
  const note = () => JSON.parse(String(sent("POST", "meetings").find((r) => String(r.body).includes("transcript"))?.body));

  beforeEach(() => {
    for (const folder of ["/a", "/b"])
      for (const key of ["title", "department", "attendees", "transcript", "form"]) keep(`meeting.${key}`, "", folder);
  });

  /** The section on the Meetings page, started in folder A with its form filled in. */
  async function startInA() {
    server.folder = "/a";
    const at = (view: string) => <Section view={view} sub="" host={host} />;
    const { rerender } = render(at("meetings"));
    type(await screen.findByTestId("lb-meeting-title-input"), "Only A");
    type(names(), "Alice");
    server.title = "Only A";
    server.lines = lines;
    await record();
    return async () => {
      server.folder = "/b";
      rerender(at("tasks"));
      rerender(at("meetings"));
      await waitFor(() => expect(names()).toHaveValue(""));
    };
  }
  async function stop() {
    click("Stop recording");
    await screen.findByText(/Writing the transcript/);
    server.status = "done";
    await waitFor(() => expect(sent("DELETE", "meetings/abc")).toHaveLength(1), { timeout: 5000 });
  }

  /** No note is made, and the recording stays on the server for its own folder. */
  async function held() {
    click("Stop recording");
    await screen.findByText(/Writing the transcript/);
    server.status = "done";
    expect(await screen.findByText(/started in another vault folder, so no note was made/, {}, { timeout: 5000 })).toBeInTheDocument();
    expect(sent("POST", "meetings").filter((r) => String(r.body).includes("transcript"))).toEqual([]);
    expect(sent("DELETE", "meetings/abc")).toEqual([]);
    expect(screen.queryByText("We agreed to ship.")).not.toBeInTheDocument();
  }

  it("makes no note in B from a recording that started in A", async () => {
    const openB = await startInA();
    await openB();
    type(names(), "Bob");
    await held();
    expect(names()).toHaveValue("Bob");
  });

  it("makes no note in B from a recording of A when the page has not seen the switch", async () => {
    await startInA();
    server.folder = "/b";
    await held();
  });

  it("files a recording made in B when the page still showed A at the start", async () => {
    server.folder = "/a";
    const at = (view: string) => <Section view={view} sub="" host={host} />;
    const { rerender } = render(at("meetings"));
    type(await screen.findByTestId("lb-meeting-title-input"), "Only A");
    server.folder = "/b";
    await record();
    rerender(at("tasks"));
    rerender(at("meetings"));
    await waitFor(() => expect(names()).toHaveValue(""));
    type(names(), "Bob");
    server.lines = lines;
    await stop();
    expect(sent("POST", "meetings")[0].body).not.toContain("Only A");
    expect(note().attendees).toEqual(["Bob"]);
  });

  it("puts the words of a file into the folder where the file was added", async () => {
    server.folder = "/a";
    let go = () => {};
    server.hold = new Promise<void>((resolve) => (go = resolve));
    const at = (view: string) => <Section view={view} sub="" host={host} />;
    const { rerender } = render(at("meetings"));
    await screen.findByTestId("lb-meeting-title-input");
    await act(() => files.add([new File(["abcd"], "call.wav", { type: "audio/wav" })]));
    server.folder = "/b";
    rerender(at("tasks"));
    rerender(at("meetings"));
    await act(async () => go());
    await waitFor(() => expect(snapshot().files[0].status).toBe("done"));
    expect(screen.getByText("Added to the transcript in the other vault folder")).toBeInTheDocument();
    expect(screen.getByTestId("lb-meeting-transcript-input")).toHaveValue("");
    server.folder = "/a";
    rerender(at("tasks"));
    rerender(at("meetings"));
    await waitFor(() => expect(screen.getByTestId("lb-meeting-transcript-input")).toHaveValue("Hello there.\n"));
    expect(title()).toHaveValue("call");
  });
});

it("marks the passage a citation stands on in the meeting it opens", () => {
  markNext("mtg-7", "We start on Monday.\nThe ferry may be cancelled");
  const meetings = [{ id: "mtg-7", title: "Planning", date: "2026-12-20", attendees: [], summary: "A short talk.",
    decisions: ["We start on Monday."], actionItems: [], risks: ["The ferry may be cancelled"], ontologyCandidates: [],
    transcript: "Decision: We start on Monday." }];
  const props = { overview: { meetings } as never, openId: "mtg-7", enterprise: null, onSetupSpeech: vi.fn(), onRefresh: vi.fn(), say: vi.fn() };
  render(<MeetingsView {...props} />);
  const marked = [...document.querySelectorAll("mark")].map((mark) => mark.textContent);
  expect(marked).toEqual(["We start on Monday.", "The ferry may be cancelled", "We start on Monday."]);
});
