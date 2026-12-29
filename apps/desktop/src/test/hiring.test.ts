/// <reference types="vite/client" />
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterAll, beforeAll, beforeEach, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

// Hiring as briefing: the draft, the setup cards, the team listing and the one suggestion.

const collector = { name: "Collector", title: "Specialist", face: "star", group: "Money", purpose: "Chase invoices.",
  job: "Find what is past due.", rules: ["Be polite.", "Never offer a discount."], stops: ["Sending a reminder"],
  apps: ["Gmail", "Stripe"], write: ["Gmail"],
  time: { name: "Weekly chase", at: "09:00", days: [0], prompt: "Show what is due", local: "/collections" } };
const sales = { name: "Sales team", purpose: "Sell.", apps: ["Gmail"], schedules: [], agents: [
  { ...collector, name: "Sales lead", apps: [], write: [] },
  { ...collector, name: "Prospector", apps: ["Gmail"], write: ["Gmail"] }] };
const catalog = { discoveryRules: [], agents: [collector], teams: [sales], skills: [],
  apps: [{ name: "Gmail", category: "Email", status: "listed" }, { name: "Stripe", category: "Money", status: "listed" }],
  areas: ["Business"], kinds: ["Pages"], faces: ["orbit", "star"] };

const me = fixture.workspace.actor;
let connections: any[] = [];
let drafted: any;
let data: any;
const posted: [string, any][] = [];
const now = () => Date.now();
const record = (kind: string, id: string, more: object = {}) => ({ kind, id, workspace: "studio", owner: me,
  scope: "private", version: 1, created: now() - 1000, updated: now() - 1000, ...more });
const agent = (id: string, name: string, more: object = {}) => record("agent", id, { name, title: "Specialist",
  face: "star", purpose: name + " purpose.", tools: ["Brain"], rules: "", instructions: "", model: "Local tools",
  effort: "Auto", permission: "Ask me first", reports: "", setup: "", template: "", apps: [], stops: [], references: [],
  skills: [], ...more });
const thread = (target: string) => record("thread", "thread-" + target, { target, type: "main", name: "Main chat" });
const job = (id: string, who: string, status: string, more: object = {}) => record("job", id, { thread: "thread-" + who,
  agent: who, agentName: who, status, prompt: id + " prompt", result: "", steps: [], attachments: [], citations: [],
  wait: "", model: "Local tools", location: "Local", permission: "Ask me first", started: now(), ended: 0, ...more });

function answer(path: string, body?: any): unknown {
  if (body !== undefined) {
    posted.push([path.replace("w/studio/", ""), body]);
    if (path === "w/studio/draft-agent") return drafted;
    if (path === "w/studio/action/team.hire") return { room: { id: "r1" } };
    if (path === "w/studio/action/agent.hire") return { id: "new1", version: 1 };
    if (path === "w/studio/action/settings") {
      Object.assign(data[body.group], body.values);
      data.revision += 1;
    }
    return {};
  }
  if (path === "catalog") return catalog;
  if (path === "session") return fixture.session;
  if (path === "connections") return { connections, pending: [], onDeviceOnly: false };
  if (path === "w/studio") return data;
  if (path === "w/studio/revision") return { workspace: data.revision, user: data.userRevision, listener: 1 };
}

let refresh: () => Promise<void>;
let fire: (name: string, key: string) => unknown;
const q = <T extends HTMLElement = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const dialog = () => within(q("#dialog"));
const click = (el: Element) => new Promise((resolve) => { fireEvent.click(el); setTimeout(resolve, 0); });
const press = (name: string | RegExp, scope = within(q("#app"))) => click(scope.getByRole("button", { name }));
const sent = (path: string) => posted.filter(([at]) => at === path).map(([, body]) => body);

async function go(route: string, records: object[] = [], more: object = {}) {
  Object.assign(data, more, { revision: data.revision + 1 });
  data.entries = [...structuredClone(fixture.workspace.entries), ...records];
  if (location.hash === "#" + route) window.dispatchEvent(new HashChangeEvent("hashchange"));
  else {
    const moved = new Promise((resolve) => window.addEventListener("hashchange", resolve, { once: true }));
    location.hash = "#" + route;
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
  vi.stubGlobal("setInterval", (run: () => void, ms: number) => (ms === 380 ? 0 : every(run, ms)));
  location.hash = "#canvas";
  await import("../shell/main.js");
  refresh = (await import("../shell/state.js")).refresh as never;
  fire = (await import("../shell/ui.js" as string)).fire;
  await waitFor(() => screen.getByRole("navigation", { name: "Main" }));
}, 60_000);

beforeEach(async () => {
  posted.length = 0;
  connections = [];
  drafted = { model: "" };
  const box = q<HTMLDialogElement>("#dialog");
  box.open = false;
  box.replaceChildren();
  document.querySelector("#popover")?.remove();
  const state = await import("../shell/state.js");
  state.s.filters = {};
  data = { ...structuredClone(fixture.workspace), revision: data.revision };
});
afterAll(() => vi.unstubAllGlobals());

async function brief(sentence: string) {
  await fire("hire", "");
  fireEvent.input(dialog().getByRole("textbox", { name: "Describe the job" }), { target: { value: sentence } });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(q("#dialog [name=instructions]")).not.toBeNull());
}

it("shows the model's draft for editing and hires only on a press, with the access that was chosen", async () => {
  await go("agents/mercury");
  drafted = { model: "Claude", draft: { name: "Invoice chaser", title: "Collector", purpose: "Chases invoices.",
    rules: ["Be polite."], apps: [{ name: "Stripe", access: "read" }], tools: ["Brain"], stops: ["Sending a reminder"],
    schedules: [{ name: "Monday chase", at: "09:00", days: [0], prompt: "Show what is due" }], dropped: ["Moneybot"] } };
  await brief("Chase late invoices every Monday");
  expect(q("#dialog")).toHaveTextContent("Drafted by Claude. Check it before you hire.");
  expect(q("#dialog")).toHaveTextContent("Left out because Mercury does not have it: Moneybot.");
  expect(q("#dialog")).toHaveTextContent("Sending, paying and deleting always ask.");
  expect(dialog().getByDisplayValue("Invoice chaser")).toBeTruthy();
  expect(sent("action/agent.hire")).toEqual([]);

  fireEvent.change(dialog().getByLabelText("Stripe"), { target: { value: "ask" } });
  fireEvent.change(dialog().getByLabelText("Add an app"), { target: { value: "Gmail" } });
  fireEvent.change(dialog().getByLabelText("Gmail"), { target: { value: "none" } });
  fireEvent.input(dialog().getByLabelText("Add more, one per line"), { target: { value: "Calling a client" } });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(sent("action/agent.hire")[0]).toMatchObject({ name: "Invoice chaser",
    rules: "Be polite.", tools: ["Brain"],
    apps: [{ name: "Stripe", access: "ask" }, { name: "Gmail", access: "none" }],
    stops: [{ text: "Sending a reminder", on: true }, { text: "Calling a client", on: true }],
    schedules: [{ name: "Monday chase", at: "09:00", days: [0], prompt: "Show what is due" }] }));
  const hired = sent("action/agent.hire")[0];
  expect(Object.keys(hired).filter((key) => /^(access:|time|stop$|moreStops|addApp)/.test(key))).toEqual([]);
  await waitFor(() => expect(location.hash).toBe("#agents/new1"));
});

it("says when a draft was made without a model", async () => {
  await go("agents/mercury");
  await brief("Water the plants");
  expect(q("#dialog")).toHaveTextContent("This draft was made without a model. No model is chosen.");
});

it("starts a ready-made agent's sheet from its own job, rules, stops and least access", async () => {
  await go("marketplace");
  await fire("agent-template", "Collector");
  expect(dialog().getByLabelText("Instructions")).toHaveValue("Find what is past due.");
  expect(dialog().getByLabelText("Rules")).toHaveValue("Be polite.\nNever offer a discount.");
  expect(dialog().getByLabelText("Gmail")).toHaveValue("ask");
  expect(dialog().getByLabelText("Stripe")).toHaveValue("read");
  expect(dialog().getByLabelText("Sending a reminder")).toBeChecked();
});

it("offers Connect beside each app, then the suggested time, then the stops as switches", async () => {
  const hired = (setup: string) => agent("c1", "Collector", { setup, template: "Collector",
    apps: [{ name: "Gmail", access: "ask" }, { name: "Stripe", access: "read" }],
    stops: [{ text: "Sending a reminder", on: true }] });
  const card = () => within(q(".setup-card"));
  connections = [{ id: "s1", app: "Stripe", blocked: false, who: [] }];
  await go("agents/c1", [hired("apps"), thread("c1")]);
  await waitFor(() => expect(card().getByRole("button", { name: "Connect Gmail" })).toBeTruthy());
  await waitFor(() => expect(card().getByRole("button", { name: "Let Collector use it" })).toBeTruthy());
  await press("Let Collector use it", card());
  await waitFor(() => expect(sent("connections/s1/agents")).toEqual([{ workspace: "studio", agent: "c1", allowed: true }]));

  await go("agents/c1", [hired("schedule"), thread("c1"),
    record("schedule", "w1", { agent: "c1", name: "Weekly chase", at: "09:00", days: [0], frequency: "Weekdays",
      prompt: "/collections", suggested: true, enabled: false, zone: "UTC" })]);
  expect(q(".setup-card")).toHaveTextContent("Weekly chase");
  expect(card().getByRole("button", { name: "Not now" })).toBeTruthy();
  await press("Set it", card());
  await waitFor(() => expect(sent("action/agent.setup")[0]).toMatchObject({ stage: "schedule", start: true }));

  posted.length = 0;
  await go("agents/c1", [hired("checks"), thread("c1")]);
  await click(card().getByRole("switch", { name: "Sending a reminder" }));
  expect(card().getByRole("switch", { name: "Sending a reminder" })).toHaveAttribute("aria-checked", "false");
  await press("Finish setup", card());
  await waitFor(() => expect(sent("action/agent.setup")[0]).toMatchObject({ stage: "checks", stops: [false] }));
});

const room = () => record("room", "r1", { name: "Sales", goal: "Sell.", agents: ["lead", "p1"], lead: "lead",
  members: [], shared: false, location: "Local",
  intro: { lead: "lead", members: [{ id: "lead", name: "Sales lead", does: "Plans the week." },
    { id: "p1", name: "Prospector", does: "Finds companies." }] } });
const team = (...more: object[]) => [room(), agent("lead", "Sales lead", { team: "r1" }),
  agent("p1", "Prospector", { team: "r1" }), agent("own", "Writer"), agent("ask", "Booker"), thread("r1"), ...more];
const names = () => [...q(".roster").querySelectorAll(".roster-row .roster-names > span")].map((el) => el.textContent);

it("lists a team's agents under their team until the person writes to one, and whoever waits comes first", async () => {
  const waiting = job("j1", "ask", "waiting", { wait: "question", question: "Which room?" });
  const running = job("j2", "own", "running", { steps: [{ text: "Reading the brief" }] });
  await go("agents/mercury", team(waiting, running), { inbox: { ...fixture.workspace.inbox, ids: ["j1"] } });
  expect(names()).toEqual(["Sales", "Sales lead", "Prospector", "Booker", "Writer"]);
  expect(q(".roster").querySelectorAll(".team-member")).toHaveLength(2);
  const line = (name: string) => [...q(".roster").querySelectorAll(".roster-row")].find((el) => el.textContent!.includes(name))!;
  expect(line("Booker")).toHaveTextContent("Needs you: Which room?");
  expect(line("Booker")).toHaveTextContent("since ");
  expect(line("Writer")).toHaveTextContent("Reading the brief");

  await click(q('[data-cmd="agent-filter"]'));
  await click(q('[data-cmd="agent-show"][data-key="team"]'));
  expect([...q(".roster").querySelectorAll(".list-group")].map((el) => el.textContent)).toEqual(["No team", "Sales"]);
  expect(q(".roster").querySelectorAll(".team-member")).toHaveLength(0);

  const state = await import("../shell/state.js");
  state.s.filters = {};
  await go("agents/mercury", team(job("j3", "p1", "completed")));
  expect(q(".roster").querySelectorAll(".team-member")).toHaveLength(1);
});

it("has the lead introduce the team in the new room, marked as written by the app", async () => {
  await go("agents/r1", team());
  const intro = q(".team-intro");
  expect(intro).toHaveTextContent("I’m Sales lead, the lead of this team.");
  expect(intro).toHaveTextContent("Prospector Finds companies.");
  expect(intro).toHaveTextContent("Written by Mercury, not by a model.");
});

it("says in the agent panel what it is doing now and who made it", async () => {
  const running = job("j2", "own", "running", { steps: [{ text: "Reading the brief" }] });
  await go("agents/own", [agent("own", "Writer", { template: "Collector" }), thread("own"), running]);
  await fire("panel", "Agent");
  expect(q(".about-agent")).toHaveTextContent("Right now");
  expect(q(".about-agent")).toHaveTextContent("Reading the brief");
  expect(q(".about-agent")).toHaveTextContent("You · from the Marketplace");
});

it("sets per app access for a new team member before hiring", async () => {
  await go("agents/mercury", [job("j9", "mercury", "completed", { teamProposal: "Sales team" })]);
  await fire("team-start", "j9");
  const next = () => fireEvent.submit(q("#dialog form"));
  next();
  await waitFor(() => expect(q("#dialog-title").textContent).toBe("What your team may do"));
  expect(dialog().getByLabelText("Gmail")).toHaveValue("ask");
  fireEvent.change(dialog().getByLabelText("Gmail"), { target: { value: "read" } });
  next();
  await waitFor(() => expect(q("#dialog-title").textContent).toBe("Where it works"));
  next();
  await waitFor(() => expect(q("#dialog-title").textContent).toBe("One last look"));
  next();
  await waitFor(() => expect(sent("action/team.hire")[0]).toMatchObject({ access: { Prospector: { Gmail: "read" } } }));
});

it("shows one suggestion with its reason, and it can be put away", async () => {
  connections = [{ id: "g1", app: "Gmail", blocked: false, who: [] }];
  await go("marketplace");
  await waitFor(() => expect(q(".suggested-agent")).toHaveTextContent("Collector"));
  expect(q(".suggested-agent")).toHaveTextContent("Works with Gmail, which you connected.");
  await press("Put away", within(q(".suggested-agent")));
  await waitFor(() => expect(document.querySelector(".suggested-agent")).toBeNull());
});

it("hires with a monthly time, and keeps the local command for an agent without a model", async () => {
  await go("marketplace");
  const listed = (await import("../shell/state.js" as string)).s.catalog.agents[0];
  const usual = listed.time;
  listed.time = { name: "Month close", at: "08:00", days: [], monthDay: 1, prompt: "Close the month",
    local: "/search month close" };
  await fire("agent-template", "Collector");
  listed.time = usual;
  expect(q("#dialog")).toHaveTextContent("Monthly on day 1 · 08:00");
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(sent("action/agent.hire")[0]?.schedules).toEqual([{ name: "Month close", at: "08:00",
    days: [], monthDay: 1, prompt: "Close the month", local: "/search month close" }]));
});

it("sends words the person rewrote as they are", async () => {
  await go("marketplace");
  await fire("agent-template", "Collector");
  fireEvent.input(dialog().getByLabelText("What it does then"), { target: { value: "Only the oldest ten" } });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(sent("action/agent.hire")[0]?.schedules).toEqual([{ name: "Weekly chase", at: "09:00",
    days: [0], prompt: "Only the oldest ten" }]));
});

it("stops listing an agent under a team it was taken out of", async () => {
  await go("agents/mercury", [{ ...room(), agents: ["lead"] }, agent("lead", "Sales lead", { team: "r1" }),
    agent("p1", "Prospector", { team: "r1" }), thread("r1")]);
  expect([...q(".roster").querySelectorAll(".team-member")].map((el) => el.textContent)).toHaveLength(1);
  expect(q(".roster").querySelector(".team-member")).toHaveTextContent("Sales lead");
  const { s, get } = await import("../shell/state.js" as string);
  const { heading } = await import("../shell/roster.js" as string);
  s.filters = { show: "team" };
  expect(heading(get("p1"))).toBe("No team");
});

it("does not call a team's times local searches when an agent will ask a model", async () => {
  const listed = (await import("../shell/state.js" as string)).s.catalog.teams[0];
  const usual = listed.schedules;
  listed.schedules = [{ name: "Monday list", role: "Prospector", at: "09:00", days: [0] }];
  await go("marketplace");
  await go("agents/mercury", [job("j9", "mercury", "completed", { teamProposal: "Sales team" })]);
  // A route change still queued by an earlier test would close the sheet.
  await new Promise((resolve) => setTimeout(resolve, 20));
  await fire("team-start", "j9");
  for (const title of ["What your team may do", "Where it works"]) {
    fireEvent.submit(q("#dialog form"));
    await waitFor(() => expect(q("#dialog-title").textContent).toBe(title));
  }
  listed.schedules = usual;
  expect(q("#dialog")).not.toHaveTextContent("local alternatives");
  expect(q("#dialog")).toHaveTextContent("An agent with a model is asked in plain words");
});

it("does not offer a page that only its room can read", async () => {
  const pageOf = (id: string, name: string, more: object = {}) =>
    record("artifact", id, { type: "Pages", name, text: "x", ...more });
  await go("agents/own", [agent("own", "Writer"), thread("own"), pageOf("pg1", "Price list"),
    pageOf("pg2", "Room notes", { room: "r1", scope: "room" })]);
  await fire("agent-edit", "own");
  expect(dialog().getByLabelText("Price list")).toBeTruthy();
  expect(dialog().queryByLabelText("Room notes")).toBeNull();
});

it("only says Business knowledge names an app when it does, as a word", async () => {
  const known = (text: string) =>
    record("knowledge", "k1", { area: "Business", state: "approved", title: "Plan", text });
  const listed = (await import("../shell/state.js" as string)).s.catalog.agents[0];
  const usual = listed.apps;
  listed.apps = ["Linear"];
  await go("marketplace", [known("We expect nonlinear, or even linear growth.")]);
  await waitFor(() => expect(q(".market-card")).not.toBeNull());
  await new Promise((resolve) => setTimeout(resolve, 20));
  await refresh();
  expect(document.querySelector(".suggested-agent")).toBeNull();
  await go("marketplace", [known("Work is tracked in Linear.")]);
  await waitFor(() => expect(q(".suggested-agent")).toHaveTextContent("which your Business knowledge names"));
  listed.apps = usual;
});
