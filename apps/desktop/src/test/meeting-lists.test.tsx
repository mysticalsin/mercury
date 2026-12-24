import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { MeetingsView } from "../mercury/views/MeetingsView";
import { MindHomeView } from "../mercury/views/MindHomeView";

const meeting = (id: string, date: string, over: object = {}) => ({
  id, date, title: "Weekly", series: "Weekly", summary: "", attendees: ["Ada", "Ben"], decisions: [], actionItems: [], risks: [],
  questions: [], ontologyCandidates: [], transcript: "", templateSections: [], version: "v1", ...over,
});
const action = (text: string, owner: string | null = null, done = false) => ({ text, owner, done, due: null, dueDay: null });

const meetings = [
  meeting("m2", "2026-12-14", {
    decisions: ["Ship in May"],
    ontologyCandidates: [{ typeId: "decision", title: "Ship in May", snippet: "" }, { typeId: "account", title: "Northwind", snippet: "" }],
    actionItems: [action("I will book the room"), action("Order clay", "Cleo")],
    transcript: "[00:05] You: I will book the room\n[00:09] Ben: Fine.",
  }),
  meeting("m1", "2026-12-07", { decisions: ["Hire a potter"], actionItems: [action("Send the plan", "Ben"), action("Old one", "Ben", true)] }),
  meeting("m0", "2026-12-01", { title: "Kiln", series: null, attendees: ["Dana"] }),
];

let sent: { method: string; path: string; body: Record<string, unknown> | null }[];
beforeEach(() => {
  sent = [];
  vi.stubGlobal("fetch", async (url: string, init: RequestInit = {}) => {
    const path = new URL(url, "http://127.0.0.1").pathname.replace("/api/", "");
    const method = init.method ?? "GET";
    sent.push({ method, path, body: typeof init.body === "string" ? JSON.parse(init.body) : null });
    let body: object = {};
    if (path === "agent/threads") body = { threads: [{ id: "old", title: "Old chat", updatedAt: "", messages: [] }] };
    if (path === "agent/ask") body = { ok: true, thread: { id: "new", title: "q", updatedAt: "", messages: [], meeting: "m1" }, reply: {} };
    if (path.endsWith("/minutes")) body = { draft: null, templates: ["General"], template: "General", model: "", leaves: false, unavailable: "", busy: false };
    return new Response(JSON.stringify(body), { status: 200 });
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function page() {
  const props = { overview: { meetings } as never, enterprise: null, onSetupSpeech: vi.fn(), onRefresh: vi.fn(), say: vi.fn(), onAsk: vi.fn(), onModels: vi.fn() };
  render(<MeetingsView {...props} />);
  return props;
}
/** Opens a folded part and waits for what is in it. */
async function fold(name: RegExp) {
  const summary = screen.getByText(name, { selector: "summary" });
  fireEvent.click(summary);
  const part = summary.parentElement!;
  await waitFor(() => expect(part.children.length).toBeGreaterThan(1));
  return part;
}

it("lists open promises, yours first and theirs by name", async () => {
  page();
  const promises = await fold(/Open promises \(3\)/);
  expect([...promises.querySelectorAll("[role=group]")].map((g) => g.getAttribute("aria-label"))).toEqual(["Yours", "Ben", "Cleo"]);
  expect(within(promises).getByRole("group", { name: "Yours" })).toHaveTextContent("I will book the room");
  expect(promises).not.toHaveTextContent("Old one");
});

it("shows what a series decided over time and carried over, and lets the person correct it", async () => {
  page();
  const series = await fold(/Series: Weekly · 2 meetings/);
  expect(within(series).getByRole("group", { name: "Decisions over time" }).textContent).toMatch(/Hire a potter.*Ship in May/);
  const carried = within(series).getByRole("group", { name: "Carried over" });
  expect(carried).toHaveTextContent("Send the plan");
  expect(carried).not.toHaveTextContent("Order clay");
  fireEvent.click(within(series).getByRole("button", { name: "Not part of this series" }));
  await waitFor(() => expect(sent.find((r) => r.method === "PATCH")?.body).toEqual({ series: "-", version: "v1" }));
});

it("narrows the list by person, day, series and speaker", () => {
  page();
  const cards = () => [...document.querySelectorAll(".note-list-card .note-list-title")].map((e) => e.textContent);
  const set = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });
  set("Person", "dana");
  expect(cards()).toEqual(["Kiln"]);
  set("Person", "");
  set("Day", "2026-12-07");
  expect(cards()).toHaveLength(1);
  set("Day", "");
  set("Series", "Weekly");
  expect(cards()).toEqual(["Weekly", "Weekly"]);
  set("Speaker", "Ben");
  expect(screen.getByRole("heading", { name: "Meetings (1 of 3)" })).toBeInTheDocument();
});

it("asks this meeting, leaves out what is listed above and names the model setting that is meant", async () => {
  const props = page();
  fireEvent.click(screen.getByRole("button", { name: "Ask this meeting" }));
  expect(props.onAsk).toHaveBeenCalledWith("m2");
  expect(screen.getByText("account: Northwind", { exact: false })).toBeInTheDocument();
  expect(screen.queryByText(/decision: Ship in May/i)).not.toBeInTheDocument();
  expect(screen.queryByText("Summary")).not.toBeInTheDocument();
  await screen.findByText(/No model is chosen for your second brain/);
  fireEvent.click(screen.getByRole("button", { name: "Open Models" }));
  expect(props.onModels).toHaveBeenCalled();
});

it("starts a new conversation about the meeting", async () => {
  const leave = vi.fn();
  render(
    <MindHomeView
      overview={{ meetings, notes: [], tasks: [], skills: [], orbs: [], graph: { nodes: [], edges: [] }, health: {}, hindsight: {}, insights: { insights: [] } } as never}
      enterprise={null}
      privacy={{ onDeviceOnly: true } as never}
      onTogglePrivacy={vi.fn()}
      onRefresh={vi.fn()}
      onOpenNote={vi.fn()}
      onNavigate={vi.fn()}
      go={vi.fn()}
      say={vi.fn()}
      about="m1"
      onLeaveAbout={leave}
    />,
  );
  await waitFor(() => expect(sent.some((r) => r.path === "agent/threads")).toBe(true));
  expect(screen.getByText(/About the meeting Weekly/)).toBeInTheDocument();
  const box = document.querySelector<HTMLInputElement>(".mind-composer-row input")!;
  fireEvent.change(box, { target: { value: "What did we decide?" } });
  fireEvent.submit(box.closest("form")!);
  await waitFor(() => expect(sent.find((r) => r.path === "agent/ask")?.body).toMatchObject({ prompt: "What did we decide?", meeting: "m1" }));
  await waitFor(() => expect(leave).toHaveBeenCalled());
});

it("offers no department brains in a conversation about one meeting", async () => {
  const page = (about: string | null) => (
    <MindHomeView
      overview={{ meetings, notes: [], tasks: [], skills: [], orbs: [], graph: { nodes: [], edges: [] }, health: {}, hindsight: {}, insights: { insights: [] } } as never}
      enterprise={{ connected: true, targets: ["Operations"] } as never}
      privacy={{ onDeviceOnly: true } as never}
      onTogglePrivacy={vi.fn()}
      onRefresh={vi.fn()}
      onOpenNote={vi.fn()}
      onNavigate={vi.fn()}
      go={vi.fn()}
      say={vi.fn()}
      about={about}
    />
  );
  const shown = render(page(null));
  expect(screen.getByText(/Include department brains/)).toBeInTheDocument();
  shown.rerender(page("m1"));
  expect(screen.queryByText(/Include department brains/)).not.toBeInTheDocument();
  const box = document.querySelector<HTMLInputElement>(".mind-composer-row input")!;
  fireEvent.change(box, { target: { value: "What did we decide?" } });
  fireEvent.submit(box.closest("form")!);
  await waitFor(() => expect(sent.find((r) => r.path === "agent/ask")?.body).toMatchObject({ includeEnterprise: false }));
});
