/// <reference types="vite/client" />
// A room where the lead passes work on, drawn by the real shell.
import { fireEvent, screen, waitFor } from "@testing-library/react";
import { afterAll, beforeAll, beforeEach, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

const me = fixture.workspace.actor;
const posted: [string, any][] = [];
let data: any;
const now = () => Date.now();
const record = (kind: string, id: string, more: object = {}) => ({
  kind, id, workspace: "studio", owner: me, scope: "private", version: 1,
  created: now() - 1000, updated: now() - 1000, ...more,
});
const agent = (id: string, name: string, more: object = {}) =>
  ({ ...structuredClone(fixture.workspace.entries.find((e) => e.kind === "agent")!), id, name, lead: false, ...more });
const run = (id: string, status: string, more: object = {}) =>
  record("job", id, { thread: "room-chat", room: "r1", agent: "nora", agentName: "Nora", status, prompt: id + " prompt",
    result: "", steps: [], attachments: [], citations: [], wait: "", model: "Local tools", location: "Local",
    permission: "Ask me first", started: now() - 500, ended: now(), proposal: null, decision: "", ...more });
const room = (more: object = {}) =>
  record("room", "r1", { name: "Launch", agents: ["mercury", "nora"], members: [], lead: "mercury", goal: "Ship",
    rules: "", shared: false, location: "Agent default", permission: "Ask me first", ...more });
const chat = record("thread", "room-chat", { target: "r1", type: "main", room: "r1", name: "Main chat", model: "", closed: false });

const catalog = { discoveryRules: {}, agents: [], skills: {}, apps: [], areas: [], kinds: [], faces: [],
  teams: [{ name: "Customer support", purpose: "", apps: [], agents: [],
    schedules: [{ name: "Weekly room review", role: "Support lead", at: "09:00", days: [0], since: 2 }] }] };

function answer(path: string, body?: any): unknown {
  if (body !== undefined) {
    posted.push([path.replace("w/studio/action/", ""), body]);
    if (path.endsWith("room.rule-history")) return { versions: [{ version: 2, rules: "Cite sources.", by: me, at: now() }] };
    return {};
  }
  if (path === "catalog") return catalog;
  if (path === "models") return { status: "ready", enabled: true, available: [], missing: [], models: ["Local tools"] };
  if (path === "session") return fixture.session;
  if (path === "w/studio") return data;
  if (path === "w/studio/revision") return { workspace: data.revision, user: data.userRevision, listener: 1 };
}

let refresh: () => Promise<void>;
const q = <T extends HTMLElement = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const click = (el: Element) => new Promise((resolve) => { fireEvent.click(el); setTimeout(resolve, 0); });
const command = (cmd: string, key: string) => click(q(`[data-cmd="${cmd}"][data-key="${key}"]`));

async function go(records: object[]) {
  data.revision += 1;
  data.entries = [...structuredClone(fixture.workspace.entries), agent("nora", "Nora"), chat, ...records];
  if (location.hash !== "#agents/r1") {
    const moved = new Promise((resolve) => window.addEventListener("hashchange", resolve, { once: true }));
    location.hash = "#agents/r1";
    await moved;
  }
  await refresh();
}

beforeAll(async () => {
  data = structuredClone(fixture.workspace);
  document.body.innerHTML = page.split("<body>")[1].split("<script")[0];
  vi.stubGlobal("EventSource", class extends EventTarget { close() {} });
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    const body = answer(url.replace("/api/", ""), init?.body ? JSON.parse(String(init.body)) : undefined);
    return body ? Response.json(body) : Response.json({ detail: "Not here." }, { status: 404 });
  });
  const every = globalThis.setInterval;
  vi.stubGlobal("setInterval", (fn: () => void, ms: number) => (ms === 380 ? 0 : every(fn, ms)));
  location.hash = "#canvas";
  await import("../shell/main.js");
  refresh = (await import("../shell/state.js")).refresh as never;
  await waitFor(() => screen.getByRole("navigation", { name: "Main" }));
}, 60_000);

beforeEach(() => {
  posted.length = 0;
  const box = q<HTMLDialogElement>("#dialog");
  box.open = false;
  box.replaceChildren();
});
afterAll(() => vi.unstubAllGlobals());

it("says in the room's line which agent does what", async () => {
  await go([room(), run("draft", "running", { steps: [{ at: now(), text: "Read the brief", tool: "Tool" }] })]);
  expect(q('.roster-row[data-key="r1"]').textContent).toContain("Nora: Read the brief");
});

it("counts a yes whose card is gone the same way as a no", async () => {
  await go([room(),
    run("yes", "completed", { decisions: [{ at: now(), yes: true, edited: false }] }),
    run("no", "denied", { decision: "denied", proposal: { tool: "page", name: "x", text: "y" },
      decisions: [{ at: now(), yes: false, edited: false }] })]);
  await command("agent", "r1");
  const { fire } = await import("../shell/ui.js") as any;
  await fire("room-status", "r1");
  expect(q("#dialog").textContent).toContain("1 of 2 decisions approved as asked");
});

it("offers to make a rule of what was said from now on", async () => {
  await go([room(), run("rule", "completed", { prompt: "From now on cite sources", result: "Noted." })]);
  await command("rule-say", "rule");
  await waitFor(() => expect(posted).toContainEqual(["room.rule", { id: "r1", version: 1, text: "From now on cite sources" }]));
});

it("shows rules with their history, and offers the newer team and switched-off schedules", async () => {
  await go([room({ rules: "Cite sources.", template: "Customer support", teamVersion: 1 })]);
  await command("agent", "r1");
  const { fire } = await import("../shell/ui.js") as any;
  await fire("room-details", "r1");
  await waitFor(() => expect(q("#dialog").textContent).toContain("It adds Weekly room review. New schedules arrive paused."));
  await command("room-standing", "r1|review");
  await waitFor(() => expect(posted.map(([op, body]) => [op, body.kind])).toContainEqual(["room.review", "review"]));
  await fire("rules", "r1");
  await waitFor(() => expect(q("#dialog-title").textContent).toBe("Room rules"));
  expect(q("#dialog").textContent).toContain("Cite sources.");
});

it("offers the other ways of working by what starts them", async () => {
  await go([room()]);
  const { fire } = await import("../shell/ui.js") as any;
  await fire("flows", "r1");
  const text = q("#dialog").textContent!;
  expect(text.indexOf("Started when you ask")).toBeLessThan(text.indexOf("Started by a schedule or when you ask"));
  await command("way-ask", "r1|client");
  await waitFor(() => expect(q<HTMLTextAreaElement>(".conversation textarea").value).toBe("/way client "));
  // Typing goes on after the command, not in front of it.
  const box = q<HTMLTextAreaElement>(".conversation textarea");
  await waitFor(() => expect([document.activeElement, box.selectionStart]).toEqual([box, box.value.length]));
});

it("shows that an outside agent is in the room, and lets only its owner invite it", async () => {
  const scout = record("outside", "scout", { name: "Scout", endpoint: "https://scout.example/a2a" });
  await go([room({ guests: [{ id: "scout", name: "Scout", host: "scout.example", since: now() }] }), scout]);
  expect(q('.roster-row[data-key="r1"]').textContent).toContain("outside: Scout");
  const { fire } = await import("../shell/ui.js") as any;
  await fire("room-details", "r1");
  expect(q("#dialog").textContent).toContain("Scout is here from outside Mercury (scout.example)");
  q<HTMLDialogElement>("#dialog").open = false;
  await fire("room-form", "r1");
  expect(q<HTMLInputElement>('input[name="guests"][value="scout"]').checked).toBe(true);
});

it("keeps the decisions made before every yes and no was counted", async () => {
  await go([room(), run("old", "completed", { decision: "approved", proposal: { tool: "page", name: "x", text: "y" } })]);
  const { fire } = await import("../shell/ui.js") as any;
  await fire("room-status", "r1");
  expect(q("#dialog").textContent).toContain("1 of 1 decisions approved as asked");
});

it("does not draw words the lead or a plan wrote as the person's message", async () => {
  await go([room(), run("lead", "completed", { agent: "mercury", agentName: "Mercury", plan: [] }),
    run("task", "completed", { planJob: "lead", prompt: "Task 1 of a plan: look" }),
    run("passed", "completed", { handedBy: "Mercury", delegatedBy: "mercury", prompt: "Check the date" })]);
  for (const id of ["task", "passed"]) {
    expect(q(`.turn[data-job="${id}"]`).textContent).toContain("Mercury asked Nora");
    expect(q(`.turn[data-job="${id}"] .bubble.sent`)).toBeNull();
  }
});

it("holds an agent lower in a room made from a plan", async () => {
  await go([room(), run("plan", "completed", { room: "", roomPlan: "Autumn launch" })]);
  const { fire } = await import("../shell/ui.js") as any;
  await fire("room-form", "plan|plan");
  const nora = q<HTMLInputElement>('input[name="agents"][value="nora"]');
  fireEvent.click(nora);
  fireEvent.input(nora);
  q<HTMLSelectElement>('select[name="access-nora"]').value = "Read only";
  q<HTMLFormElement>("#dialog form").requestSubmit();
  await waitFor(() => expect(posted.map(([op]) => op)).toContain("room.save"));
  expect(posted.find(([op]) => op === "room.save")![1].access).toEqual({ nora: "Read only" });
});

it("offers the people of the workspace in a new room, by name, and asks about private agents first", async () => {
  data.members = [...fixture.workspace.members.filter((m) => m.address === me), { address: "sam@example.com", name: "Sam Reed" }];
  const together = room({ members: ["sam@example.com"], shared: true });
  await go([together]);
  expect(q('.roster-row[data-key="r1"]').textContent).toContain("2 agents · 2 people");
  await go([together, run("theirs", "completed", { owner: "sam@example.com", prompt: "Hello" })]);
  expect(q('.turn[data-job="theirs"] .sender').textContent).toBe("Sam Reed");

  posted.length = 0;
  const { fire } = await import("../shell/ui.js") as any;
  await fire("room-form", "");
  const save = q<HTMLButtonElement>("#dialog [type=submit]");
  q<HTMLInputElement>('#dialog input[name="name"]').value = "Autumn";
  const sam = q<HTMLInputElement>('#dialog input[name="members"][value="sam@example.com"]');
  expect(sam.closest("label")!.textContent).toContain("Sam Reed");
  fireEvent.click(sam);
  fireEvent.input(sam);
  // Mercury is the person's own, so it is taken out by itself, and nobody is left to lead yet.
  expect([save.disabled, q('#dialog [data-private="mercury"]').hidden]).toEqual([true, true]);
  const nora = q<HTMLInputElement>('#dialog input[name="agents"][value="nora"]');
  fireEvent.click(nora);
  fireEvent.input(nora);
  const share = q<HTMLInputElement>('#dialog input[name="shareAgents"][value="nora"]');
  if (share) {
    expect(save.disabled).toBe(true);
    fireEvent.click(share);
    fireEvent.input(share);
  }
  expect(save.disabled).toBe(false);
  q<HTMLFormElement>("#dialog form").requestSubmit();
  await waitFor(() => expect(posted.map(([op]) => op)).toContain("room.save"));
  const saved = posted.find(([op]) => op === "room.save")![1];
  expect([saved.members, saved.shared, saved.agents]).toEqual([["sam@example.com"], true, ["nora"]]);
});

it("picks the highlighted name on Enter while the list of names is open", async () => {
  await go([room()]);
  const box = q<HTMLTextAreaElement>(".conversation textarea");
  box.focus();
  box.value = "@Nor";
  box.setSelectionRange(4, 4);
  fireEvent.input(box);
  expect(q('#chat-suggestions [aria-selected="true"]').textContent).toContain("Nora");
  fireEvent.keyDown(box, { key: "Enter" });
  expect(document.querySelector("#chat-suggestions")).toBeNull();
  expect(q<HTMLTextAreaElement>(".conversation textarea").value).not.toContain("@Nor");
  expect(posted).toEqual([]);
});

it("marks an archived agent in the room's members", async () => {
  const sam = agent("sam", "Sam", { archived: 1 });
  await go([room({ agents: ["mercury", "nora", "sam"] }), sam]);
  const { fire } = await import("../shell/ui.js") as any;
  await fire("room-details", "r1");
  expect(q('#dialog [data-cmd="agent"][data-key="sam"]').textContent).toContain("Archived");
});

it("takes the private lead out of a new room when a colleague joins, and says so", async () => {
  data.members = [...fixture.workspace.members.filter((m) => m.address === me), { address: "sam@example.com", name: "Sam Reed" }];
  await go([room()]);
  const { fire } = await import("../shell/ui.js") as any;
  await fire("room-form", "");
  const tick = (selector: string) => {
    const el = q<HTMLInputElement>(selector);
    fireEvent.click(el);
    fireEvent.input(el);
  };
  const mercury = q<HTMLInputElement>('#dialog input[name="agents"][value="mercury"]');
  q<HTMLInputElement>('#dialog input[name="name"]').value = "Autumn";
  tick('#dialog input[name="members"][value="sam@example.com"]');
  expect(mercury.checked).toBe(false);
  expect(q("#dialog [data-lead-out]").textContent).toContain("is private to you, so it was taken out");
  expect(q("#dialog [data-lead-out]").hidden).toBe(false);
  // Nobody is left to lead, and the form says what to do.
  expect(q("#dialog [data-lead-out]").textContent).toContain("Tick an agent");
  tick('#dialog input[name="members"][value="sam@example.com"]');
  expect([mercury.checked, q("#dialog [data-lead-out]").hidden]).toEqual([true, true]);
});
