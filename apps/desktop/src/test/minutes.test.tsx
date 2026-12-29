import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MeetingRecord, MinutesLook, VaultOverview } from "../mercury/api/client";
import { MeetingsView } from "../mercury/views/MeetingsView";
import { Minutes } from "../mercury/views/Minutes";

const meeting = { id: "mtg-1", title: "Beta review", version: "v1", writtenBy: null } as MeetingRecord;
const point = (text: string, more: object = {}) => ({ text, at: "00:12", quote: `Ben: ${text}`, ...more });
const draft = {
  model: "Ollama · small:1b",
  template: "General",
  dropped: 1,
  problem: "",
  cut: false,
  minutes: {
    summary: [point("The beta ships on Monday.")],
    sections: [{ title: "Topics", points: [point("Icons may be late")] }],
    decisions: [point("Ship on Monday"), point("Wrong one")],
    actions: [point("Send the notes", { owner: "Ben Ito", due: "2026-12-25" })],
    questions: [],
    risks: [],
  },
};

let look: MinutesLook;
let sent: { method: string; path: string; body: Record<string, unknown> }[];

beforeEach(() => {
  look = { draft, templates: ["General", "Steering"], template: "General", model: "Ollama · small:1b", leaves: false, unavailable: "", busy: false };
  sent = [];
  vi.stubGlobal("fetch", async (url: string, init: RequestInit = {}) => {
    const method = init.method ?? "GET";
    if (method !== "GET") {
      sent.push({ method, path: url, body: JSON.parse((init.body as string) || "{}") });
      look = { ...look, draft: method === "POST" && url.endsWith("/minutes") ? draft : null };
    }
    return new Response(JSON.stringify(method === "GET" ? look : { ok: true, tasks: 1, draft: look.draft }), { status: 200 });
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function show(note: Partial<MeetingRecord> = {}) {
  const props = { say: vi.fn(), onSaved: vi.fn() };
  render(<Minutes meeting={{ ...meeting, ...note }} {...props} />);
  return props;
}
const click = (name: string) => fireEvent.click(screen.getByRole("button", { name }));

describe("the review of minutes", () => {
  it("says the rules wrote the page, shows each entry with its time, and saves only what is kept as changed", async () => {
    const { say, onSaved } = show();
    await screen.findByRole("form", { name: "Review the minutes" });
    expect(screen.getByRole("group", { name: "Minutes" })).toHaveTextContent("No model wrote this page");
    expect(screen.getByRole("group", { name: "Decisions" })).toHaveTextContent("00:12 · Ben: Ship on Monday");
    expect(screen.getByText(/1 entry left out/)).toBeInTheDocument();
    expect(sent).toEqual([]);

    fireEvent.click(screen.getByRole("checkbox", { name: "Keep: Wrong one" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Actions 1" }), { target: { value: "Send the release notes" } });
    fireEvent.change(screen.getByRole("textbox", { name: "Who does action 1" }), { target: { value: "Ada" } });
    click("Save what is ticked");
    await waitFor(() => expect(onSaved).toHaveBeenCalled());
    expect(sent[0].path).toBe("/api/meetings/mtg-1/minutes/accept");
    const body = sent[0].body as Record<string, { text: string; owner?: string }[]> & { version: string; toTasks: boolean };
    expect(body.decisions.map((d) => d.text)).toEqual(["Ship on Monday"]);
    expect([body.actions[0].text, body.actions[0].owner, body.version, body.toTasks]).toEqual(["Send the release notes", "Ada", "v1", true]);
    expect(say).toHaveBeenCalledWith("Saved the minutes and added 1 task");
  });

  it("throws the draft away on Skip all", async () => {
    show();
    await screen.findByRole("form", { name: "Review the minutes" });
    click("Skip all");
    await waitFor(() => expect(screen.queryByRole("form")).not.toBeInTheDocument());
    expect(sent.map((r) => r.method)).toEqual(["DELETE"]);
  });

  it("writes again with the chosen template, and names who wrote the page", async () => {
    look = { ...look, draft: null };
    show({ writtenBy: "Ollama · small:1b" });
    await screen.findByText("Written by Ollama · small:1b and accepted by you.");
    fireEvent.change(screen.getByRole("combobox", { name: "Template" }), { target: { value: "Steering" } });
    click("Write the summary again");
    await screen.findByRole("form", { name: "Review the minutes" });
    expect(sent[0].body).toEqual({ template: "Steering" });
  });

  it("says when the words would leave, why a model failed, and offers nothing without a model", async () => {
    look = { ...look, leaves: true, draft: { ...draft, problem: "The model is broken. The note keeps what Mercury's rules found." } };
    show();
    await screen.findByText(/sends the transcript to Ollama · small:1b, outside this computer/);
    expect(screen.getByRole("alert")).toHaveTextContent("The note keeps what Mercury's rules found.");
    expect(screen.queryByRole("form")).not.toBeInTheDocument();
    cleanup();
    look = { ...look, model: "", draft: null };
    show();
    await screen.findByText(/No model is chosen for your second brain.*under Connections, Models/);
    expect(screen.getByRole("button", { name: "Write the summary" })).toBeDisabled();
  });
});

it("asks before writing again over a sheet that was changed", async () => {
  show();
  await screen.findByRole("form", { name: "Review the minutes" });
  fireEvent.change(screen.getByRole("textbox", { name: "Decisions 1" }), { target: { value: "Ship on Tuesday" } });
  click("Write the summary again");
  expect(screen.getByText(/Your changes on the sheet would be lost/)).toBeInTheDocument();
  expect(sent).toEqual([]);
  click("Keep my changes");
  expect(screen.getByRole("textbox", { name: "Decisions 1" })).toHaveValue("Ship on Tuesday");
  click("Write the summary again");
  click("Write it anyway");
  await waitFor(() => expect(sent.map((r) => r.method)).toEqual(["POST"]));
});

it("says why writing again failed, although the draft that waits stays", async () => {
  const { say } = show();
  await screen.findByRole("form", { name: "Review the minutes" });
  const answers = fetch;
  vi.stubGlobal("fetch", async (url: string, init: RequestInit = {}) =>
    init.method === "POST" ? new Response(JSON.stringify({ draft: { ...draft, problem: "The model is broken." } })) : answers(url, init),
  );
  click("Write the summary again");
  await waitFor(() => expect(say).toHaveBeenCalledWith("The model is broken."));
  expect(screen.getByRole("form", { name: "Review the minutes" })).toBeInTheDocument();
});

it("shows the sections of the template on the meeting page", () => {
  const note = {
    ...meeting,
    date: "2026-12-21",
    attendees: [],
    summary: "",
    decisions: [],
    actionItems: [],
    risks: [],
    ontologyCandidates: [],
    transcript: "",
    templateSections: [{ title: "Next steps of the process", lines: ["A second talk in January. [04:10]"] }],
  } as unknown as MeetingRecord;
  const overview = { workspace_path: "", meetings: [note], notes: [], tasks: [] } as unknown as VaultOverview;
  render(<MeetingsView overview={overview} enterprise={null} onSetupSpeech={vi.fn()} onRefresh={vi.fn()} say={vi.fn()} />);
  expect(screen.getByRole("group", { name: "Next steps of the process" })).toHaveTextContent("A second talk in January. [04:10]");
});

it("shows the note first and its tools below, and puts minutes that wait for a yes on top", async () => {
  const note = {
    ...meeting, date: "2026-12-21", attendees: [], summary: "The beta ships on Monday.", decisions: ["Ship on Monday."], actionItems: [],
    risks: [], ontologyCandidates: [], transcript: "Ben: The beta ships on Monday.", templateSections: [],
  } as unknown as MeetingRecord;
  const overview = { workspace_path: "", meetings: [note], notes: [], tasks: [] } as unknown as VaultOverview;
  look = { ...look, draft: null };
  render(<MeetingsView overview={overview} enterprise={null} onSetupSpeech={vi.fn()} onRefresh={vi.fn()} say={vi.fn()} />);
  const minutes = await screen.findByRole("group", { name: "Minutes" });
  const before = (one: Element, other: Element) => !!(one.compareDocumentPosition(other) & Node.DOCUMENT_POSITION_FOLLOWING);
  expect(before(screen.getByText("Summary"), minutes)).toBe(true);
  expect(before(screen.getByText("Decisions (1)"), minutes)).toBe(true);
  expect(before(minutes, screen.getByRole("region", { name: "After the meeting" }))).toBe(true);

  fireEvent.change(screen.getByLabelText("Template"), { target: { value: "Steering" } });
  click("Write the summary");
  await screen.findByRole("form", { name: "Review the minutes" });
  await waitFor(() => expect(before(screen.getByRole("group", { name: "Minutes" }), screen.getByText("Decisions (1)"))).toBe(true));
  expect(screen.getByLabelText("Template")).toHaveValue("Steering");
});
