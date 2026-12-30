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
const slow: (() => void)[] = [];
const app = (name: string) => ({ name, category: "Finance", status: "listed", sourcePosition: 0, icon: "Plug", tint: "#999", description: "" });
const catalog = { discoveryRules: [], agents: [], teams: [], skills: [], apps: [app("Ledger"), app("Basecamp")], areas: {}, kinds: [], faces: [] };
const ledger = {
  name: "Ledger",
  category: "Finance",
  methods: [{ id: "key", label: "API key", needs: "You need a key.", redirect: null, fields: [], get: null, docs: null, note: null }],
};
let connections: object[] = [];
const hits = [
  { kind: "note", id: "dora margin", title: "Margin floor" },
  { kind: "task", id: "t1", title: "Check the floor" },
];

const none = { moves: [] as object[], skipped: [] as object[], canUndo: false, moved: undefined as object[] | undefined };
let tidy = none;
let models = ["Local tools"];

function answer(path: string): unknown {
  if (path === "catalog") return catalog;
  if (path === "models") {
    return { status: "ready", enabled: true, available: models.slice(1), missing: [], models };
  }
  if (path === "session") return fixture.session;
  if (path === "apps") return { apps: [ledger], onDeviceOnly: false };
  if (path === "connections") return { connections, pending: [], onDeviceOnly: false };
  if (path === "tidy") return tidy;
  if (path === "tidy/undo") return { moved: [{ id: "n1", from: "Notes/Work/Plan.md", to: "Notes/Plan.md" }], skipped: [] };
  if (path === "w/studio") return workspace;
  if (path === "w/studio/revision") {
    return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 };
  }
  if (path === "voice/models") {
    return { models: [{ id: "base", name: "Base", bytes: 148e6, status: "available", downloaded: 0, englishOnly: false }] };
  }
  if (path === "search?q=badger") return { results: [{ kind: "canvas", id: "Boards/Plan.canvas", title: "Plan", passage: "Canvas idea: dragonfruitbadger" }] };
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
    if (path.endsWith("late")) await new Promise<void>((resolve) => slow.push(resolve));
    const body = answer(path);
    return body ? Response.json(body) : Response.json({ detail: "Not here." }, { status: 404 });
  });
  // Polling would hide a push that does nothing.
  const every = globalThis.setInterval;
  vi.stubGlobal("setInterval", (run: () => void, ms: number) => (ms === 380 ? 0 : every(run, ms)));
  location.hash = "#agents";
  await import("../shell/main.js");
  await waitFor(rail);
}, 60_000); // Loading the whole shell takes a while on a busy machine.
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

it("does not look again for a change in a workspace it is not showing", async () => {
  stream().push("revision", { workspace: "elsewhere" });
  await new Promise((resolve) => setTimeout(resolve, 100));
  expect(checks()).toBe(0);
  stream().push("revision", { workspace: "" });
  await waitFor(() => expect(checks()).toBe(1));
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

it("shows what the last search found when an earlier one answers late", async () => {
  const { searchVault, vaultHits } = await import("../shell/mind.js");
  searchVault("late");
  await waitFor(() => expect(asked).toHaveBeenCalledWith("search?q=late"));
  searchVault("dora");
  await waitFor(() => expect(vaultHits("dora")).toHaveLength(2));
  slow.splice(0).forEach((send) => send());
  await new Promise((resolve) => setTimeout(resolve));
  expect(vaultHits("dora")).toHaveLength(2);
});

it("lists words that are on a canvas file", async () => {
  const { searchVault, vaultHits } = await import("../shell/mind.js");
  searchVault("badger");
  await waitFor(() => expect(vaultHits("badger")).toHaveLength(1));
  expect(vaultHits("badger")[0][1]).toBe("canvas-read");
});

it("says that nothing was found only once the search has answered", async () => {
  location.hash = "#agents";
  fireEvent.click(await screen.findByRole("button", { name: /Search or ask Mercury/ }));
  const box = await screen.findByRole("searchbox", { name: "Search or ask Mercury" });
  fireEvent.input(box, { target: { value: "zzqlate" } });
  await waitFor(() => expect(asked).toHaveBeenCalledWith("search?q=zzqlate"));
  const nothing = () => screen.queryByRole("button", { name: /I did not find this/ });
  expect(nothing()).toBeNull();
  slow.splice(0).forEach((send) => send());
  await waitFor(() => expect(nothing()).not.toBeNull());
  fireEvent.keyDown(box, { key: "Escape" });
});

it("opens Notes for a mistyped address", async () => {
  location.hash = "#mind/notes/open:%";
  expect(await screen.findByRole("heading", { level: 1, name: "Mercury" })).toBeInTheDocument();
  expect(await screen.findByRole("button", { name: "Retry" }, { timeout: 5000 })).toBeInTheDocument();
  location.hash = "#agents";
  await waitFor(() => expect(document.querySelector("[data-live]")).toBeNull());
});

it("loads the page afresh when the files of the section did not arrive", async () => {
  vi.doMock("../mercury/main.tsx", () => {
    throw new Error("offline");
  });
  location.hash = "#mind/tasks";
  expect(await screen.findByText("Couldn’t open Mercury")).toBeInTheDocument();
  vi.doUnmock("../mercury/main.tsx");
  const here = location;
  const reload = vi.fn();
  vi.stubGlobal("location", { hash: here.hash, reload });
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await waitFor(() => expect(reload).toHaveBeenCalled());
  vi.stubGlobal("location", here);
  location.hash = "#agents";
  await waitFor(() => expect(document.querySelector("[data-live]")).toBeNull());
});

it("keeps the stream of a hidden window open until the reply is finished, and marks words it missed", async () => {
  const { refresh } = await import("../shell/state.js");
  const hide = (hidden: boolean) => {
    vi.spyOn(document, "hidden", "get").mockReturnValue(hidden);
    document.dispatchEvent(new Event("visibilitychange"));
  };
  stream().open();
  change(() => entries.push(job("running", { id: "job2" })));
  stream().push("revision", { workspace: "studio" });
  const turn = await screen.findByRole("article", { name: "Mercury · running" });
  const word = (text: string) => stream().push("delta", { workspace: "studio", job: "job2", thinking: false, text });
  word("One two");
  hide(true);
  expect(stream().readyState).toBe(1);
  word(" three");
  vi.useFakeTimers({ toFake: ["setTimeout"] });
  stream().fail();
  vi.advanceTimersByTime(2000);
  vi.useRealTimers();
  stream().open();
  word("five");
  hide(false);
  await waitFor(() => expect(turn.querySelector(".live-reply")).toHaveTextContent("One two three… five"));

  hide(true);
  expect(stream().readyState).toBe(1);
  change(() => entries.splice(-1, 1, job("completed", { id: "job2", version: 2, result: "Done." })));
  await refresh(true);
  expect(stream().readyState).toBe(2);
  hide(false);
  expect(stream().readyState).toBe(0);
});

it("renders no control that can never be used", async () => {
  const stuck: string[] = [];
  for (const page of ["devices", "connected", "privacy", "dock", "plans"]) {
    location.hash = "#settings/" + page;
    await waitFor(() => expect(document.querySelector('.setting-link[aria-current="page"]')).toHaveAttribute("data-key", "settings/" + page));
    for (const el of document.querySelectorAll("#app :disabled")) {
      if (!el.textContent?.includes("Measur")) stuck.push(page + ": " + (el.getAttribute("aria-label") || el.textContent));
    }
  }
  expect(stuck).toEqual([]);
  location.hash = "#agents";
});

it("offers a speech model for dictation, then puts the dictated words in the message", async () => {
  location.hash = "#agents";
  const mic = () => screen.findByRole("button", { name: "Dictate" });
  fireEvent.click(await mic());
  expect(await screen.findByRole("button", { name: "Download Base" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Close" }));

  const audio = await import("../mercury/audio");
  let add = (_words: string) => {};
  const listening = vi.spyOn(audio, "listen").mockImplementation(async (heard) => {
    add = heard;
    return { stop: async () => add("tomorrow."), cancel: async () => {} };
  });
  const box = () => document.querySelector<HTMLTextAreaElement>(".conversation .composer textarea")!;
  fireEvent.input(box(), { target: { value: "Call Claire" } });
  fireEvent.click(await mic());
  const stop = await screen.findByRole("button", { name: "Stop dictation" });
  await waitFor(() => expect(listening).toHaveBeenCalled());
  add("about the bid");
  expect(box()).toHaveValue("Call Claire about the bid");
  fireEvent.click(stop);
  await waitFor(() => expect(box()).toHaveValue("Call Claire about the bid tomorrow."));
  expect(await mic()).toBeInTheDocument();
  fireEvent.input(box(), { target: { value: "" } });
  listening.mockRestore();
});

it("offers text for PDF and Pages files and a formatted view only where the server can draw one", async () => {
  const { hasPreview } = await import("../shell/document-view.js");
  const file = (name: string, mime = "") => ({ uploaded: true, type: "Documents", name, mime });
  expect([file("a.pdf", "application/pdf"), file("a.pages")].map(hasPreview)).toEqual([false, false]);
  expect(["a.docx", "a.xlsx", "a.pptx", "a.csv", "a.tsv"].map((name) => hasPreview(file(name)))).toEqual([true, true, true, true, true]);
});

it("returns focus to the control that opened a dialog, even after the page was drawn again", async () => {
  // @ts-ignore The shell is plain JavaScript.
  const ui = await import("../shell/ui.js");
  const host = document.createElement("div");
  document.body.append(host);
  host.innerHTML = '<button data-cmd="probe" data-key="a">Open</button>';
  host.querySelector("button")!.focus();
  ui.dialog("Probe", "<p>Body</p>", { form: false });
  host.innerHTML = '<button data-cmd="probe" data-key="b">Other</button><button data-cmd="probe" data-key="a">Open</button>';
  ui.dismiss();
  expect(document.activeElement).toBe(host.querySelector('[data-key="a"]'));
  host.remove();
});

it("sends a schedule's numbers as numbers", async () => {
  location.hash = "#agents";
  const real = globalThis.fetch;
  const bodies: Record<string, unknown>[] = [];
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    if (!url.endsWith("/action/schedule.save")) return real(url, init);
    bodies.push(JSON.parse(String(init?.body)));
    return Response.json({});
  });
  // @ts-ignore The shell is plain JavaScript.
  const { fire } = await import("../shell/ui.js");
  await fire("schedule-new", "");
  const form = document.querySelector<HTMLFormElement>("#dialog form")!;
  for (const [name, value] of Object.entries({ name: "Brief", prompt: "/today", endHour: "18", monthDay: "5" })) {
    fireEvent.input(form.querySelector(`[name="${name}"]`)!, { target: { value } });
  }
  fireEvent.submit(form);
  await waitFor(() => expect(bodies).toHaveLength(1));
  expect(bodies[0]).toMatchObject({ interval: 1, endHour: 18, monthDay: 5, days: [0, 1, 2, 3, 4] });
  vi.stubGlobal("fetch", real);
});

it("asks to allow a model's own tool call once, with no way to edit it", async () => {
  location.hash = "#agents";
  // @ts-ignore The shell is plain JavaScript.
  const { refresh } = await import("../shell/state.js");
  const call = {
    id: "call1",
    wait: "approval",
    modelCall: { id: "toolu_1", name: "save_page" },
    proposal: { tool: "save_page", name: "Save a page", text: "title: Notes" },
    question: "Allow save a page?",
  };
  change(() => entries.push(job("waiting", call)));
  await refresh();
  const card = await screen.findByRole("region", { name: "Approval required" });
  expect(within(card).getByRole("button", { name: "Allow once", hidden: true })).toBeInTheDocument();
  expect(within(card).getByRole("button", { name: "No" })).toBeInTheDocument();
  expect(within(card).queryByRole("button", { name: "Edit" })).toBeNull();
  expect(card).toHaveTextContent("Save a page");
  expect(card).not.toHaveTextContent("local tool");
  expect(card).not.toHaveTextContent("Local save_page");
  fireEvent.click(within(card).getByRole("button", { name: "More options for this request" }));
  const menu = within(await screen.findByRole("menu", { name: "Request options" }));
  expect(menu.getByRole("menuitem", { name: "Tell the agent what to do instead" })).toBeInTheDocument();
  expect(menu.queryByRole("menuitem", { name: /Edit|Replace/ })).toBeNull();
  fireEvent.keyDown(document.body, { key: "Escape" });
  change(() => entries.splice(entries.findIndex((entry) => entry.id === "call1"), 1));
  await refresh();
});

it("lets the person edit an editable model proposal and click an ask_user choice button", async () => {
  location.hash = "#agents";
  // @ts-ignore The shell is plain JavaScript.
  const { refresh } = await import("../shell/state.js");
  const real = fetch;
  const posted: { path: string; body: Record<string, unknown> }[] = [];
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    if (init?.method === "POST" && url.includes("/action/job.respond")) {
      posted.push({ path: url, body: JSON.parse(String(init.body)) });
    }
    return real(url, init);
  });
  const editable = {
    id: "editcall1",
    wait: "approval",
    modelCall: { id: "toolu_edit", name: "save_page" },
    proposal: {
      tool: "save_page",
      name: "Save a page",
      text: "Original body",
      editable: true,
      title: "Draft",
      body: "Original body",
      verb: "Save page",
    },
    question: "Save Draft?",
  };
  try {
    change(() => entries.push(job("waiting", editable)));
    await refresh();
    const card = await screen.findByRole("region", { name: "Approval required" });
    fireEvent.click(within(card).getByRole("button", { name: "Edit" }));
    const titleInput = await screen.findByLabelText<HTMLInputElement>("Title");
    const bodyInput = screen.getByLabelText<HTMLTextAreaElement>("Contents");
    expect(titleInput.value).toBe("Draft");
    expect(bodyInput.value).toBe("Original body");
    fireEvent.input(titleInput, { target: { value: "Final Plan" } });
    fireEvent.input(bodyInput, { target: { value: "Corrected body" } });
    fireEvent.submit(titleInput.closest("form")!);
    await waitFor(() => expect(posted).toHaveLength(1));
    expect(posted[0].body).toMatchObject({
      id: "editcall1",
      choice: "edit",
      name: "Final Plan",
      text: "Corrected body",
    });

    const asked = {
      id: "askopt1",
      wait: "question",
      question: "Which day works best?",
      options: ["Monday", "Tuesday"],
    };
    change(() => entries.splice(entries.findIndex((entry) => entry.id === "editcall1"), 1, job("waiting", asked)));
    await refresh();
    const qCard = await screen.findByRole("region", { name: "Question" });
    expect(within(qCard).getByRole("button", { name: "Monday" })).toBeInTheDocument();
    expect(within(qCard).getByRole("button", { name: "Answer" })).toBeInTheDocument();
    fireEvent.click(within(qCard).getByRole("button", { name: "Tuesday" }));
    await waitFor(() => expect(posted).toHaveLength(2));
    expect(posted[1].body).toMatchObject({
      id: "askopt1",
      choice: "answer",
      text: "Tuesday",
    });
  } finally {
    vi.stubGlobal("fetch", real);
    change(() => {
      for (const id of ["editcall1", "askopt1"]) {
        const idx = entries.findIndex((entry) => entry.id === id);
        if (idx >= 0) entries.splice(idx, 1);
      }
    });
    await refresh();
  }
});

it("offers to allow a script for a chat or every time, to undo, and to stop a command", async () => {
  const { refresh } = await import("../shell/state.js");
  const call = {
    id: "run1",
    wait: "approval",
    modelCall: { id: "toolu_2", name: "run_command" },
    proposal: { tool: "run_command", name: "Run a command", text: "Command: ./build.sh", chat: true, always: true },
    question: "Allow run a command?",
  };
  change(() => entries.push(job("waiting", call)));
  await refresh();
  const card = await screen.findByRole("region", { name: "Approval required" });
  for (const name of ["Allow once", "Allow in this chat", "Always for this script"]) {
    expect(within(card).getByRole("button", { name, hidden: true })).toBeInTheDocument();
  }
  const command = { kind: "command", id: "cmd1", job: "run1", owner: workspace.actor, command: "./build.sh", folder: "/project", status: "running", left: false, output: "" };
  change(() => entries.splice(-1, 1, job("running", { id: "run1", version: 2, sendAt: Date.now() + 5000 }), command));
  await refresh();
  expect(await screen.findByRole("button", { name: "Undo" })).toBeInTheDocument();
  const running = screen.getByRole("region", { name: "Command ./build.sh" });
  expect(running).toHaveTextContent("stops after 60 minutes");
  expect(within(running).getByRole("button", { name: "Stop" })).toBeInTheDocument();
  expect(within(running).getByRole("button", { name: "Leave running" })).toBeInTheDocument();
  change(() => entries.splice(-2, 2));
  await refresh();
});

it("shows every file a reply made, not only the last one", async () => {
  const { refresh } = await import("../shell/state.js");
  const file = (id: string, name: string) => ({ kind: "artifact", id, name, owner: workspace.actor, workspace: "studio", version: 1, scope: "private", type: "Documents" });
  location.hash = "#agents";
  change(() => entries.push(file("word", "Notes.docx"), file("deck", "Talk.pptx"), job("completed", { result: "Here they are.", output: "deck", made: ["word", "deck"] })));
  await refresh();
  expect(await screen.findByRole("button", { name: "Notes.docx" })).toBeInTheDocument();
  expect(screen.getAllByRole("button", { name: "Talk.pptx" })).toHaveLength(1);
  change(() => entries.splice(-3, 3));
  await refresh();
});

it("offers to tidy folders only when notes are out of place, then moves them and can undo", async () => {
  const visit = async () => {
    location.hash = "#settings/devices";
    await screen.findByRole("heading", { name: "Storage on this computer" });
  };
  await visit();
  expect(screen.queryByText("Tidy folders")).toBeNull();
  location.hash = "#agents";
  await waitFor(() => expect(screen.queryByRole("heading", { name: "Storage on this computer" })).toBeNull());

  const move = { id: "n1", from: "Notes/Plan.md", to: "Notes/Work/Plan.md" };
  tidy = { ...none, moves: [move], skipped: [{ path: "Notes/Away.md", reason: "This file is in the cloud, not on this computer." }] };
  await visit();
  expect(await screen.findByText("1 note is not in its folder on disk.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Review…" }));
  const list = within(await screen.findByRole("dialog"));
  expect(list.getByText("Notes/Plan.md")).toBeInTheDocument();
  expect(list.getByText("to Notes/Work/Plan.md")).toBeInTheDocument();
  expect(list.getByText("This file is in the cloud, not on this computer.")).toBeInTheDocument();

  // The server answers a move with what it moved, and the next look finds nothing left.
  tidy = { ...none, moved: [move], canUndo: true };
  fireEvent.click(list.getByRole("button", { name: "Move files" }));
  expect(await screen.findByText("1 note moved.")).toBeInTheDocument();
  expect(await screen.findByText("Moved 1 note.")).toBeInTheDocument();
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Undo" }));
  expect(await screen.findByRole("heading", { name: "Moved back" })).toBeInTheDocument();
  expect(asked.mock.calls.some(([path]) => path === "tidy/undo")).toBe(true);
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Close" }));
  tidy = none;
  location.hash = "#agents";
});

it("offers a model that was started or chosen after Mercury opened", async () => {
  const { fire } = await import("../shell/ui.js" as string);
  const { s } = await import("../shell/state.js" as string);
  // Going to another page closes an open window.
  await waitFor(() => expect(screen.queryByRole("heading", { name: "Storage on this computer" })).toBeNull());
  models = ["Local tools", "Ollama · small:1b"];
  await fire("model", "agent|mercury");
  const list = within(await screen.findByRole("dialog"));
  expect(await list.findByRole("button", { name: "small:1b · Ollama" })).toBeEnabled();
  fireEvent.click(list.getByRole("button", { name: "Cancel" }));

  // Saving a model in the notes part tells the shell to look again.
  models = [...models, "Ollama · large:7b"];
  window.dispatchEvent(new CustomEvent("models-changed"));
  await waitFor(() => expect(s.session.capabilities.models).toEqual(models));

  models = ["Local tools"];
  window.dispatchEvent(new CustomEvent("models-changed"));
  await waitFor(() => expect(s.session.capabilities.models).toEqual(models));
});

const details = async (name: string) => {
  location.hash = "#marketplace/apps";
  const card = (await screen.findByRole("button", { name: new RegExp(name) })).closest("article") as HTMLElement;
  fireEvent.click(within(card).getByRole("button", { name: "Details" }));
  return { card, box: await screen.findByRole("dialog") };
};

it("offers Connect for an app in the connector directory and opens it under Connections", async () => {
  const { card, box } = await details("Ledger");
  expect(card).not.toHaveTextContent(/connected/i);
  expect(within(box).queryByRole("button", { name: "Connections" })).toBeNull();
  expect(box).not.toHaveTextContent(/connected/i);
  fireEvent.click(within(box).getByRole("button", { name: "Connect" }));
  await waitFor(() => expect(location.hash).toBe("#settings/connections"));
  const form = await screen.findByRole("dialog");
  expect(await within(form).findByRole("heading", { name: "Ledger" })).toBeInTheDocument();
  expect(within(form).getByText("You need a key.")).toBeInTheDocument();
  fireEvent.click(within(form).getByRole("button", { name: "Close" }));
});

it("says an app is connected only when it is", async () => {
  connections = [{ id: "c1", name: "Ledger", kind: "app", app: "Ledger", status: "needs_sign_in", blocked: false }];
  let { box } = await details("Ledger");
  expect(box).not.toHaveTextContent("Ledger is connected.");
  fireEvent.click(within(box).getByRole("button", { name: "Close" }));
  connections = [{ id: "c1", name: "Ledger", kind: "app", app: "Ledger", status: "connected", blocked: false }];
  ({ box } = await details("Ledger"));
  expect(box).toHaveTextContent("Ledger is connected.");
  fireEvent.click(within(box).getByRole("button", { name: "Close" }));
  connections = [];
});

it("says plainly that an app outside the directory cannot be connected, with no dead button", async () => {
  const { box } = await details("Basecamp");
  expect(box).toHaveTextContent("Mercury cannot connect Basecamp yet.");
  expect(within(box).getAllByRole("button").map((el) => el.textContent || el.getAttribute("aria-label"))).toEqual(["Close"]);
  fireEvent.click(within(box).getByRole("button", { name: "Close" }));
});

it("keeps the list of a narrow window behind one button", async () => {
  const root = document.querySelector("#app")!;
  location.hash = "#marketplace";
  await screen.findByRole("heading", { level: 1, name: "Marketplace" });
  expect(screen.queryByRole("button", { name: "Show the list" })).toBeNull();
  location.hash = "#settings/profile";
  const toggle = () => screen.getByRole("button", { name: "Show the list" });
  await waitFor(toggle);
  expect(toggle()).toHaveAttribute("aria-expanded", "false");
  fireEvent.click(toggle());
  await waitFor(() => expect(root).toHaveClass("show-list"));
  expect(toggle()).toHaveAttribute("aria-expanded", "true");
  fireEvent.keyDown(toggle(), { key: "Escape" });
  expect(root).not.toHaveClass("show-list");
  expect(toggle()).toHaveFocus();
  fireEvent.click(toggle());
  await waitFor(() => expect(root).toHaveClass("show-list"));
  fireEvent.click(document.querySelector('[data-key="settings/appearance"]')!);
  await waitFor(() => expect(location.hash).toBe("#settings/appearance"));
  expect(root).not.toHaveClass("show-list");
});

it("announces a request for a decision once", async () => {
  location.hash = "#agents";
  document.querySelector("#announcer")!.textContent = "";
  change(() => entries.push(job("waiting", { id: "job3", wait: "approval", proposal: { tool: "page", title: "Plan", text: "x" } })));
  const { refresh } = await import("../shell/state.js");
  await refresh(true);
  await waitFor(() => expect(document.querySelector('#alerts [data-notice="job3"]')).not.toBeNull());
  expect(document.querySelector("#announcer")).toHaveTextContent(/^$/);
});

it("names every button, and shows no developer words or made up records in settings", async () => {
  const nameless: string[] = [];
  const words: string[] = [];
  for (const page of ["profile", "appearance", "notifications", "devices", "privacy", "mercury", "notch", "plans", "run", "connected", "dock", "connections"]) {
    location.hash = "#settings/" + page;
    await waitFor(() => expect(document.querySelector(".settings-page")).toHaveAttribute("data-section", page));
    for (const el of document.querySelectorAll("#app button"))
      if (!(el.getAttribute("aria-label") || el.getAttribute("aria-labelledby") || el.textContent?.trim())) nameless.push(page + " " + el.outerHTML);
    const found = document.querySelector(".settings-page")!.textContent!.match(
      /local server|this server|this host|native host|in this build|--[a-z]|wherever you sign in|Example Co|keys cannot be added|Key storage is unavailable/i,
    );
    if (found) words.push(page + ": " + found[0]);
  }
  expect(nameless).toEqual([]);
  expect(words).toEqual([]);
});

it("stops repeating animations when motion is reduced", async () => {
  const css = (await import("../shell/style.css?raw")).default;
  expect(css).toMatch(/prefers-reduced-motion:reduce\)[^}]*animation-iteration-count:1!important/);
});

// WebKit, which the Mac app runs on, does not focus a button that is clicked with the mouse.
it("gives a clicked button the focus, so dialogs and questions can return to it", async () => {
  // @ts-ignore The shell is plain JavaScript.
  const ui = await import("../shell/ui.js");
  const button = document.body.appendChild(document.createElement("button"));
  button.textContent = "Open probe";
  fireEvent.click(button);
  expect(button).not.toHaveFocus();
  fireEvent.click(button, { detail: 1 });
  expect(button).toHaveFocus();
  ui.dialog("Probe", "<p>Body</p>", { form: false });
  ui.dismiss();
  expect(button).toHaveFocus();
  button.remove();
});

// A connected-app call that waits, as the server stores it.
const appCall = (id: string, thread: string, more: Record<string, unknown> = {}) =>
  job("waiting", {
    id,
    thread,
    wait: "approval",
    prompt: "File it",
    modelCall: { id: "toolu_" + id, name: "desk__create_issue", to: "Desk" },
    proposal: {
      tool: "desk__create_issue",
      name: "Desk · create_issue",
      text: "title: Broken link",
      verb: "Create issue",
      bulk: true,
      view: [["Title", "Broken link"]],
    },
    question: "Allow desk · create_issue?",
    ...more,
  });

// Earlier tests leave runs behind. These start with none waiting.
const settled = () =>
  change(() => {
    for (let i = entries.length - 1; i >= 0; i--) if (entries[i].status === "waiting") entries.splice(i, 1);
  });

const inbox = () => (workspace as unknown as { inbox: { ids: string[] } }).inbox;

it("names the yes for the action, shows the call as it arrives and only lets a secret be declined", async () => {
  location.hash = "#agents";
  const { refresh } = await import("../shell/state.js");
  settled();
  change(() => entries.push(appCall("app1", "main")));
  await refresh();
  let card = await screen.findByRole("region", { name: "Approval required" });
  expect(within(card).getByRole("button", { name: "Create issue", hidden: true })).toBeInTheDocument();
  expect(card.querySelector(".laid dt")).toHaveTextContent("Title");
  expect(card.querySelector(".laid dd")).toHaveTextContent("Broken link");
  expect(within(card).getByText("Arguments as sent")).toBeInTheDocument();

  const hidden = { tool: "desk__create_issue", name: "Desk · create_issue", text: "title: •••• hidden", secret: true, verb: "Create issue" };
  change(() => entries.splice(-1, 1, appCall("app1", "main", { version: 2, proposal: hidden })));
  await refresh();
  card = await screen.findByRole("region", { name: "Approval required" });
  expect(card).toHaveTextContent("can only be declined");
  expect(within(card).getByRole("button", { name: "No" })).toBeInTheDocument();
  expect(within(card).queryByRole("button", { name: "Create issue", hidden: true })).toBeNull();
  change(() => entries.splice(-1, 1));
  await refresh();
});

it("folds an answered request into what was done, where and what was not", async () => {
  const { refresh } = await import("../shell/state.js");
  const sent = [{ tool: "desk__send_email", done: "Sent", to: "Desk", at: Date.now(), state: "done", view: [["To", "ana@x.example"]], raw: "{}" }];
  const undone = [{ name: "Desk · delete_issue", to: "Desk", why: "no" }];
  change(() => entries.push(job("failed", { id: "done1", sent, undone, result: "It stopped." })));
  await refresh();
  const turn = await screen.findByRole("article", { name: "Mercury · failed" });
  expect(turn).toHaveTextContent("Sent in Desk");
  expect(turn).toHaveTextContent("Not done: Desk · delete_issue, because you said no.");
  expect(turn).toHaveTextContent("Retry does not repeat what already went out.");
  fireEvent.click(within(turn).getByRole("button", { name: "Show what was sent" }));
  const box = await screen.findByRole("dialog");
  expect(box).toHaveTextContent("ana@x.example");
  fireEvent.click(within(box).getByRole("button", { name: "Close" }));
  change(() => entries.splice(-1, 1));
  await refresh();
});

it("stacks waiting requests above the message box and answers equal ones once", async () => {
  const { refresh } = await import("../shell/state.js");
  const real = globalThis.fetch;
  const answers: Record<string, unknown>[] = [];
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    if (!url.endsWith("/action/job.respond")) return real(url, init);
    answers.push(JSON.parse(String(init?.body)));
    return Response.json({});
  });
  const pay = { tool: "desk__pay", name: "Desk · pay", text: "amount: 5", verb: "Pay, amount unknown", bulk: false };
  change(() => {
    entries.push(appCall("a1", "other1"), appCall("a2", "other2"),
      appCall("a3", "other3", { modelCall: { id: "t", name: "desk__pay", to: "Desk" }, proposal: pay }));
    inbox().ids.push("a1", "a2", "a3");
  });
  await refresh();
  const tray = await screen.findByRole("complementary", { name: "Waiting requests" });
  expect(tray).toHaveTextContent("3 requests wait for you");
  expect(tray).toHaveTextContent("2 times");
  expect(within(tray).getByRole("button", { name: "Create issue (2 times)" })).toBeInTheDocument();
  expect(within(tray).getByRole("button", { name: "Decline all" })).toBeInTheDocument();
  // The payment is never part of Allow all.
  fireEvent.click(within(tray).getByRole("button", { name: "Allow 2 of 3" }));
  await waitFor(() => expect(answers).toHaveLength(2));
  expect(answers.map((a) => [a.id, a.choice])).toEqual([["a1", "approve"], ["a2", "approve"]]);
  vi.stubGlobal("fetch", real);
  change(() => {
    entries.splice(-3, 3);
    inbox().ids.splice(-3, 3);
  });
  await refresh();
  expect(screen.queryByRole("complementary", { name: "Waiting requests" })).toBeNull();
});

it("holds a message written while a request waits, and can decline and send it", async () => {
  const { refresh } = await import("../shell/state.js");
  const real = globalThis.fetch;
  const answers: Record<string, unknown>[] = [];
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    if (!url.endsWith("/action/job.respond")) return real(url, init);
    answers.push(JSON.parse(String(init?.body)));
    return Response.json({});
  });
  settled();
  change(() => entries.push(appCall("h1", "main"), job("queued", { id: "h2", prompt: "Actually, wait", queuedFor: "chat", created: Date.now() + 5 })));
  await refresh();
  const turn = await screen.findByRole("article", { name: "Mercury · queued" });
  expect(turn).toHaveTextContent("Held until you answer the request above.");
  fireEvent.click(within(turn).getByRole("button", { name: "Decline and send now" }));
  await waitFor(() => expect(answers).toEqual([expect.objectContaining({ id: "h1", choice: "deny" })]));
  vi.stubGlobal("fetch", real);
  change(() => entries.splice(-2, 2));
  await refresh();
});

it("changes a fast status line at a readable pace", async () => {
  const { paced } = await import("../shell/pace.js" as string);
  const redraw = vi.fn();
  expect(paced("p", "Reading", redraw, 1000)).toBe("Reading");
  expect(paced("p", "Writing", redraw, 1100)).toBe("Reading");
  expect(paced("p", "Writing", redraw, 2600)).toBe("Writing");
});

it("acknowledges a run, details a failure and offers Just do it only on a plain private save", async () => {
  const { refresh } = await import("../shell/state.js");
  const lead = entries.find((entry) => entry.id === "mercury")!;
  const before = { ...lead };
  const card = {
    id: "plain1",
    scope: "private",
    wait: "approval",
    permission: "Ask me first",
    proposal: { tool: "page", name: "Plan", text: "Ship it" },
    question: "Save Plan?",
  };
  change(() => {
    Object.assign(lead, { scope: "private", permission: "Ask me first" });
    entries.push(
      job("running", { id: "ack1", ack: "On it" }),
      job("failed", { id: "fail1", result: "It broke.", failureDetail: "Local tools · Ask me first · Local" }),
      job("waiting", card),
    );
  });
  await refresh();
  const offer = { name: "Save, and set Mercury to Just do it", hidden: true };
  expect(document.querySelector('[data-job="ack1"]')).toHaveTextContent("On it · Thinking…");
  expect(document.querySelector('[data-job="fail1"]')).toHaveTextContent("Local tools · Ask me first · Local");
  expect(within(screen.getByRole("region", { name: "Approval required" })).getByRole("button", offer)).toBeInTheDocument();
  change(() => entries.splice(-1, 1, job("waiting", { ...card, version: 2, outsideWords: true })));
  await refresh();
  expect(screen.queryByRole("button", offer)).not.toBeInTheDocument();
  change(() => {
    entries.splice(-3, 3);
    for (const key of Object.keys(lead)) delete lead[key];
    Object.assign(lead, before);
  });
  await refresh();
});

it("applies the chosen language to navigation and direction", async () => {
  const { refresh } = await import("../shell/state.js");
  const personal = workspace.personal as Record<string, unknown>;
  change(() => (personal.language = "Arabic"));
  await refresh();
  expect(document.documentElement.dir).toBe("rtl");
  expect(screen.getByRole("button", { name: "الإعدادات" })).toBeInTheDocument();
  change(() => delete personal.language);
  await refresh();
  expect(document.documentElement.dir).toBe("ltr");
});
