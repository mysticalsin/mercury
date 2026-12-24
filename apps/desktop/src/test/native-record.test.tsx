import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { keep } from "../mercury/kept";
import { recorder, reset, snapshot } from "../mercury/recorder";
import { Recorder } from "../mercury/views/Recorder";
import * as native from "../native";

let requests: { method: string; path: string; body: unknown }[];
let server: { status: string; on: boolean; quiet: [boolean, boolean]; warnings: string[]; folder: string };
let getUserMedia: ReturnType<typeof vi.fn>;

const meeting = () => ({
  id: "abc", title: "", status: server.status, started: 0, recorded: 65_000, transcribed: 0, endedBy: null,
  error: null, audioBytes: 10, levels: [0.5, 0.25], quiet: server.quiet, folder: server.folder,
});
const paths = () => requests.filter((r) => r.method !== "GET").map((r) => r.path);

beforeEach(() => {
  reset();
  for (const key of ["title", "department", "attendees", "form"]) keep(`meeting.${key}`, "");
  requests = [];
  server = { status: "recording", on: false, quiet: [false, false], warnings: [], folder: "open" };
  vi.spyOn(native, "can").mockImplementation((ability) => ability === "computerSound");
  vi.stubGlobal("fetch", async (url: string, init: RequestInit = {}) => {
    const path = new URL(url, "http://127.0.0.1").pathname.replace("/api/voice/", "").replace("/api/", "");
    const method = init.method ?? "GET";
    requests.push({ method, path, body: init.body });
    let body: object = {};
    if (path === "models") body = { models: [{ id: "base", status: "installed" }] };
    else if (path === "overview") body = { workspace_path: "", manifest: { id: "open" }, meetings: [], notes: [], tasks: [] };
    else if (path === "recorder") body = { available: true, meeting: server.on ? meeting() : null, computer: true, warnings: server.warnings };
    else if (path === "recorder/start") (server.on = true), (body = meeting());
    else if (path === "recorder/pause") (server.status = "paused"), (body = meeting());
    else if (path === "recorder/stop") (server.status = "transcribing"), (server.on = false), (body = meeting());
    else if (path === "meetings/abc") body = { meeting: meeting(), lines: [{ seq: 0, speaker: "you", start: 0, end: 800, text: "Shall we ship?" }] };
    else if (path === "meetings" && method === "GET") body = { meetings: [] };
    else if (path.startsWith("words")) body = { words: [], pairs: [] };
    return new Response(JSON.stringify(body), { status: 200 });
  });
  getUserMedia = vi.fn();
  Object.defineProperty(navigator, "mediaDevices", { value: { getUserMedia }, configurable: true });
});

afterEach(() => {
  cleanup();
  reset();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const page = () => render(<Recorder dictating={false} onSetupSpeech={vi.fn()} say={vi.fn()} />);

describe("a recording Mercury makes itself", () => {
  it("is started with the person's word, shows both levels, and the window takes no sound", async () => {
    page();
    fireEvent.click(screen.getByRole("button", { name: "Record meeting" }));
    fireEvent.click(screen.getByRole("checkbox", { name: /Everyone/ }));
    fireEvent.click(screen.getByRole("button", { name: "Start recording" }));
    await screen.findByText("● Recording");
    expect(JSON.parse(requests.find((r) => r.path === "recorder/start")!.body as string)).toMatchObject({ consent: true, keepAudio: false });
    expect(getUserMedia).not.toHaveBeenCalled();
    expect(screen.getByRole("meter", { name: "Level of your microphone" })).toHaveAttribute("value", "0.5");
    expect(screen.getByRole("meter", { name: "Level of the computer" })).toHaveAttribute("value", "0.25");
    server.quiet = [false, true];
    await screen.findByText("Nothing heard from the computer for 30 seconds.", undefined, { timeout: 3000 });
    fireEvent.click(screen.getByRole("button", { name: "Pause" }));
    await screen.findByText(/Paused/);
    fireEvent.click(screen.getByRole("button", { name: "Stop recording" }));
    await screen.findByText(/Writing the transcript/);
    expect(paths()).toEqual(["recorder/start", "recorder/pause", "recorder/stop"]);
  });

  it("is picked up again by a page that was loaded while it runs, and leaving the page changes nothing", async () => {
    server.on = true;
    server.warnings = ["Only your microphone is being recorded"];
    const first = page();
    await screen.findByText("● Recording");
    expect(screen.getByLabelText("Elapsed time")).toHaveTextContent("01:05");
    await waitFor(() => expect(screen.getByRole("log")).toHaveTextContent("Shall we ship?"));
    expect(screen.getByText("Only your microphone is being recorded")).toBeInTheDocument();
    first.unmount();
    // A reload: everything the window knew is gone.
    reset();
    expect(paths()).toEqual([]);
    await act(() => recorder.adopt());
    expect(snapshot().phase).toBe("recording");
    expect(getUserMedia).not.toHaveBeenCalled();
  });

  it("takes what is typed for it, although the menu bar or an earlier page started it", async () => {
    server.on = true;
    await act(() => recorder.adopt());
    expect(paths()).toEqual([]);
    keep("meeting.title", "Beta review");
    keep("meeting.attendees", "Ada Moreau");
    await act(() => recorder.stop());
    const told = requests.find((r) => r.path === "meetings/abc/details");
    expect(JSON.parse((told?.body ?? "null") as string)).toEqual({ title: "Beta review", attendees: ["Ada Moreau"] });
  });

  it("is given nothing from the form of another folder", async () => {
    server.on = true;
    server.folder = "another";
    keep("meeting.title", "Beta review");
    await act(() => recorder.adopt());
    await act(() => recorder.stop());
    expect(paths()).toEqual(["recorder/stop"]);
  });
});
