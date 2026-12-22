/// <reference types="vite/client" />
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

class Stream extends EventTarget {
  static CLOSED = 2;
  static all: Stream[] = [];
  readyState = 0;
  onopen = () => {};
  onerror = () => {};
  constructor(readonly url: string) {
    super();
    Stream.all.push(this);
  }
  close() {
    this.readyState = 2;
  }
  open() {
    this.readyState = 1;
    this.onopen();
  }
  fail() {
    this.readyState = 2;
    this.onerror();
  }
  push(type: string, data: object) {
    this.dispatchEvent(new MessageEvent(type, { data: JSON.stringify(data) }));
  }
}

const { workspace } = structuredClone(fixture);
const entries = workspace.entries as Record<string, unknown>[];
const asked = vi.fn((_path: string) => {});
const catalog = { discoveryRules: [], agents: [], teams: [], skills: [], apps: [], areas: {}, kinds: [], faces: [] };
const hits = [
  { kind: "note", id: "dora margin", title: "Margin floor" },
  { kind: "task", id: "t1", title: "Check the floor" },
];

function answer(path: string): unknown {
  if (path === "catalog") return catalog;
  if (path === "session") return fixture.session;
  if (path === "w/studio") return workspace;
  if (path === "w/studio/revision") {
    return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 };
  }
  if (path.startsWith("search?q=")) return { results: path.endsWith("=dora") ? hits : [] };
}

/** Something changed on the server. */
function change(update: () => void) {
  update();
  workspace.revision += 1;
}

const job = (status: string, more = {}) => ({
  kind: "job",
  id: "job1",
  thread: "main",
  agent: "mercury",
  agentName: "Mercury",
  owner: workspace.actor,
  workspace: "studio",
  version: 1,
  created: Date.now(),
  updated: Date.now(),
  prompt: "Say hello",
  status,
  result: "",
  steps: [],
  attachments: [],
  citations: [],
  ...more,
});
const checks = () => asked.mock.calls.filter(([path]) => path === "w/studio/revision").length;
const stream = () => Stream.all.at(-1) as Stream;
const rail = () => screen.getByRole("navigation", { name: "Main" });

beforeAll(async () => {
  document.body.innerHTML = page.split("<body>")[1].split("<script")[0];
  vi.stubGlobal("EventSource", Stream);
  vi.stubGlobal("ResizeObserver", class {
    observe() {}
    disconnect() {}
  });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  vi.stubGlobal("fetch", async (url: string) => {
    const path = url.replace("/api/", "");
    asked(path);
    const body = answer(path);
    return body ? Response.json(body) : Response.json({ detail: "Not here." }, { status: 404 });
  });
  // Polling would hide a push that does nothing.
  const every = globalThis.setInterval;
  vi.stubGlobal("setInterval", (run: () => void, ms: number) => (ms === 380 ? 0 : every(run, ms)));
  location.hash = "#agents";
  await import("../shell/main.js");
  await waitFor(rail);
});
beforeEach(() => {
  asked.mockClear();
});

it("puts Mercury mind directly under the five sections", () => {
  const names = within(rail()).getAllByRole("button").map((el) => el.getAttribute("aria-label"));
  expect(names.slice(0, 6)).toEqual(["Agents", "Canvas", "Brain", "Artifacts", "Marketplace", "Mercury mind"]);
  expect(within(rail()).getByRole("button", { name: "Mercury mind" })).toHaveAttribute("data-tip", "Mercury mind");
});

it("opens the section in the page frame and keeps it through redraws", async () => {
  fireEvent.click(screen.getByRole("button", { name: "Mercury mind" }));
  expect(await screen.findByRole("heading", { level: 1, name: "Mercury" })).toBeInTheDocument();
  expect(within(rail()).getByRole("button", { name: "Mercury mind" })).toHaveAttribute("aria-current", "page");
  const list = screen.getByRole("navigation", { name: "Mercury mind" });
  expect(within(list).getAllByRole("button").map((el) => el.textContent)).toEqual([
    "Notes",
    "Meetings",
    "Tasks",
    "Mind graph",
    "Automations",
    "Connections",
    "Enterprise",
  ]);
  const root = document.querySelector("[data-live=mind]") as HTMLElement;
  expect(root.closest("main#page.frame")).not.toBeNull();
  // The vault is missing here. The section says so and offers a retry.
  const retry = await within(root).findByRole("button", { name: "Retry" }, { timeout: 5000 });

  fireEvent.click(within(list).getByRole("button", { name: "Connections" }));
  expect(await screen.findByRole("group", { name: "Connections" })).toBeInTheDocument();
  expect(location.hash).toBe("#mind/connections");
  expect(document.querySelector("[data-live=mind]")).toBe(root);
  expect(within(root).getByRole("button", { name: "Retry" })).toBe(retry);
  expect(screen.getAllByRole("navigation", { name: "Mercury mind" })).toHaveLength(1);

  location.hash = "#agents";
  await waitFor(() => expect(root.isConnected).toBe(false));
  expect(root).toBeEmptyDOMElement();
});

it("finds notes, meetings and tasks from the search box", async () => {
  fireEvent.click(screen.getByRole("button", { name: /Search or ask Mercury/ }));
  const box = await screen.findByRole("searchbox", { name: "Search or ask Mercury" });
  fireEvent.input(box, { target: { value: "DORA" } });
  const hit = await screen.findByRole("button", { name: /Margin floor/ });
  expect(screen.getByRole("button", { name: /Check the floor/ })).toBeInTheDocument();
  fireEvent.click(hit);
  await waitFor(() => expect(location.hash).toBe("#mind/notes/open:dora%20margin"));
  location.hash = "#agents";
  await waitFor(() => expect(document.querySelector("[data-live]")).toBeNull());
});

it("reads the workspace again as soon as the server announces a change", async () => {
  expect(stream().url).toBe("/api/events");
  stream().open();
  await waitFor(() => expect(checks()).toBe(1));
  change(() => entries.push(job("running")));
  stream().push("revision", { workspace: "studio" });
  expect(await screen.findByRole("article", { name: "Mercury · running" })).toHaveTextContent("Thinking…");
});

it("writes a reply into the open conversation as it arrives, without a redraw", async () => {
  const { s, draw } = await import("../shell/state.js");
  const turn = screen.getByRole("article", { name: "Mercury · running" });
  const renders = s.renders;
  const word = (text: string, more = {}) =>
    stream().push("delta", { workspace: "studio", job: "job1", thinking: false, text, ...more });
  word("Let me think.", { thinking: true });
  word("Elsewhere", { workspace: "other" });
  word("Hel");
  word("lo **you**");
  await waitFor(() => expect(turn.querySelector(".live-reply")).toHaveTextContent(/^Hello you$/));
  expect(turn.querySelector(".live-reply strong")).toHaveTextContent("you");
  expect(turn).toHaveTextContent("Replying…");
  expect(turn).not.toHaveTextContent("Thinking…");
  expect(turn.isConnected).toBe(true);
  expect(s.renders).toBe(renders);

  draw();
  expect(document.querySelector(".live-reply")).toHaveTextContent("Hello you");

  change(() => entries.splice(-1, 1, job("completed", { version: 2, result: "Hello **you**." })));
  stream().push("revision", { workspace: "studio" });
  expect(await screen.findByRole("article", { name: "Mercury · completed" })).toHaveTextContent("Hello you.");
  expect(document.querySelector(".live-reply")).toBeNull();
});

it("tries the stream again after it fails", () => {
  vi.useFakeTimers({ toFake: ["setTimeout"] });
  const opened = Stream.all.length;
  stream().fail();
  expect(Stream.all).toHaveLength(opened);
  vi.advanceTimersByTime(1000);
  expect(Stream.all).toHaveLength(opened + 1);
  vi.useRealTimers();
});
