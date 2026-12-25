/// <reference types="vite/client" />
// The agent side of the window, driven the way a person drives it, against a stand-in server.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

const base = structuredClone(fixture);
const main = base.workspace.entries.find((e) => e.kind === "agent") as Record<string, any>;
const made = { workspace: "studio", owner: base.workspace.actor, scope: "private", created: Date.now(), updated: Date.now(), version: 1 };
const agent = (id: string, name: string, more = {}) => ({ ...main, ...made, kind: "agent", id, name, lead: false, title: "Specialist", face: "star", ...more });
const thread = (id: string, target: string, more = {}) => ({ ...made, kind: "thread", id, target, type: "main", room: "", name: "Main chat", model: "", closed: false, ...more });
const job = (id: string, status: string, more = {}) => ({
  ...made, kind: "job", id, thread: "main", room: "", agent: "mercury", agentName: "Mercury", prompt: "Say hello", status, result: "",
  steps: [{ at: made.created, text: "Queued", tool: "" }], attachments: [], citations: [], wait: "", question: "", proposal: null, decision: "", ...more,
});
const models = ["Local tools", ...Array.from({ length: 13 }, (_, i) => "Ollama · model-" + String.fromCharCode(97 + i))];
const session = { ...base.session, capabilities: { ...base.session.capabilities, models } };
const skill = { ...made, kind: "skill", id: "s1", name: "Meeting notes", instructions: "Write meeting notes.", scope: "private" };
const on = { ...made, kind: "activation", id: "on1", key: "s1", enabled: true };

let workspace: any;
let posts: [string, any][] = [];
let held: (() => void)[] | null = null;
let accepted: string[] = [];
let lose = false;
let ids: string[] = [];

function world(...entries: object[]) {
  workspace = structuredClone(base.workspace);
  workspace.entries.push(...entries);
}
const answer = (path: string, body: any): unknown => {
  if (path === "session") return session;
  if (path === "catalog") return { discoveryRules: [], agents: [], teams: [], skills: {}, apps: [], areas: {}, kinds: [], faces: [] };
  if (path === "models") return { status: "ready", enabled: true, available: models.slice(1), missing: [], models };
  if (path === "w/studio") return workspace;
  if (path.startsWith("w/studio/revision")) return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" } };
  if (path === "w/studio/confirmations") return { accepted };
  if (path.startsWith("w/studio/action/")) return { id: body?.id || "new", workspace: "studio", target: "mercury" };
  if (path.startsWith("search?")) return { results: [] };
};
const sent = (op: string) => posts.filter(([path]) => path === "w/studio/action/" + op).map(([, body]) => body);

const $ = <T extends HTMLElement = HTMLElement>(sel: string) => document.querySelector<T>(sel)!;
const all = (sel: string) => [...document.querySelectorAll<HTMLElement>(sel)];
const press = (name: string | RegExp, root: HTMLElement = document.body) => fireEvent.click(within(root).getAllByRole("button", { name })[0]);
const box = (context = "main") => $<HTMLTextAreaElement>(`.composer[data-context="${context}"] textarea`);
const type = (el: Element, value: string) => fireEvent.input(el, { target: { value } });
const dialog = () => $("#dialog[open]") as HTMLDialogElement;
const opened = async () => {
  await waitFor(() => expect(dialog()).not.toBeNull());
  return dialog();
};
const menuItem = (name: string | RegExp) => within($("#popover")).getByRole("menuitem", { name });
const choose = async (name: string | RegExp) => {
  await waitFor(() => menuItem(name));
  fireEvent.click(menuItem(name));
};
const shut = () => waitFor(() => expect(dialog()).toBeNull());
const panel = () => $(".panel-body");
/** Opens a panel of the right strip. */
const rail = async (name: string) => {
  fireEvent.click($(`.tool-rail [aria-label="${name}"]`));
  await waitFor(() => expect(panel()).not.toBeNull());
};

let state: typeof import("../shell/state.js");
/** The window's own memory. The shell is plain JavaScript, so it has no types. */
let s: any;
/** A fresh window over the same page: new records, nothing open, nothing typed. */
async function fresh(...entries: object[]) {
  dialog()?.close();
  $("#popover")?.remove();
  const { refresh, draw } = state;
  const revision = (s.ws.revision || 0) + 1;
  world(...entries);
  workspace.revision = revision;
  location.hash = "#agents";
  // jsdom reports the new address later, and a change of address closes dialogs.
  await new Promise((done) => setTimeout(done, 20));
  s.offline = false;
  s.drafts.clear();
  Object.assign(s, { id: "", sub: "", rail: "", pane: null, branch: null, extra: [], paneThreads: {}, filters: {}, float: "", panelCheck: null });
  sessionStorage.clear();
  await refresh(true);
  draw();
  posts = [];
}

beforeAll(async () => {
  document.body.innerHTML = page.split("<body>")[1].split("<script")[0];
  vi.stubGlobal("EventSource", class { static CLOSED = 2; readyState = 0; addEventListener() {} close() {} });
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  vi.stubGlobal("fetch", async (url: string, init: RequestInit = {}) => {
    const path = url.replace("/api/", "");
    const data = typeof init.body === "string" ? JSON.parse(init.body) : undefined;
    if (data !== undefined) posts.push([path, data]);
    const id = (init.headers as Record<string, string> | undefined)?.["X-Request-Id"];
    if (id) ids.push(id);
    if (lose && path === "w/studio/action/job.send") {
      lose = false;
      throw new TypeError("connection lost");
    }
    if (held && path.startsWith("w/studio/revision?panel")) await new Promise<void>((go) => held!.push(go));
    const body = answer(path, data);
    return body ? Response.json(body) : Response.json({ detail: "Not here." }, { status: 404 });
  });
  // No polling: each test says when the server changed.
  const every = globalThis.setInterval;
  vi.stubGlobal("setInterval", (run: () => void, ms: number) => (ms === 380 ? 0 : every(run, ms)));
  world();
  location.hash = "#agents";
  await import("../shell/main.js");
  state = await import("../shell/state.js");
  s = state.s;
  await waitFor(() => expect(box()).not.toBeNull());
}, 60_000);
beforeEach(async () => {
  held = null;
  accepted = [];
  lose = false;
  await fresh();
  ids = [];
});

/** Types a message and presses Return. */
const say = (text: string, context = "main") => {
  type(box(context), text);
  fireEvent.keyDown(box(context), { key: "Enter" });
};

it("new schedule puts the opening words in the message and sends nothing", async () => {
  await rail("Schedules");
  await waitFor(() => within(panel()).getByRole("button", { name: "New schedule" }));
  await waitFor(() => expect(panel().querySelector(".skeleton")).toBeNull());
  press("New schedule", panel());
  await waitFor(() => expect(box().value).toBe("Set up a schedule to "));
  expect(document.activeElement).toBe(box());
  expect(sent("job.send")).toEqual([]);
});

it.each([
  ["Every Monday at 8, summarize the week", "Weekdays", "08:00", ["0"], "summarize the week"],
  ["Set up a schedule to brief me every weekday at 9", "Weekdays", "09:00", ["0", "1", "2", "3", "4"], "Brief me"],
  ["every 2 hours check the queue", "Hourly", "08:00", null, "check the queue"],
  ["on the 3rd of every month at 7pm send the close", "Monthly", "19:00", null, "send the close"],
])("previews how often and when for: %s", async (text, frequency, at, days, task) => {
  say(text);
  await waitFor(() => expect(dialog()).not.toBeNull());
  const form = dialog().querySelector("form")!;
  expect(form.elements.namedItem("frequency")).toHaveValue(frequency);
  expect(form.elements.namedItem("at")).toHaveValue(at);
  expect(form.elements.namedItem("prompt")).toHaveValue(task);
  if (days) expect(new FormData(form).getAll("days")).toEqual(days);
  expect(sent("schedule.save")).toEqual([]);
});

it("the composer offers adding, the permission, the model, the microphone and send or stop", async () => {
  const form = box().form!;
  for (const name of ["Add to message", /Ask me first/, /Local tools/, "Dictate"]) within(form).getByRole("button", { name });
  expect(within(form).getByRole("button", { name: "Send" })).toBeDisabled();
  type(box(), "Hi");
  expect(within(form).getByRole("button", { name: "Send" })).toBeEnabled();
  await fresh(job("j1", "running"));
  expect(box().placeholder).toBe("Queue a message for when Mercury finishes");
  press("Stop", box().form!);
  await waitFor(() => expect(sent("job.stop")).toEqual([{ id: "j1", version: 1 }]));
});

it("Return sends and Shift Return does not, or Command Return when chosen", async () => {
  type(box(), "Hello");
  fireEvent.keyDown(box(), { key: "Enter", shiftKey: true });
  expect(sent("job.send")).toEqual([]);
  fireEvent.keyDown(box(), { key: "Enter" });
  await waitFor(() => expect(sent("job.send")).toMatchObject([{ thread: "main", prompt: "Hello" }]));
  await waitFor(() => expect(box().value).toBe(""));
  posts = [];
  s.ws.personal.send = "Mod+Enter";
  type(box(), "Again");
  fireEvent.keyDown(box(), { key: "Enter" });
  expect(sent("job.send")).toEqual([]);
  fireEvent.keyDown(box(), { key: "Enter", metaKey: true });
  await waitFor(() => expect(sent("job.send")).toMatchObject([{ prompt: "Again" }]));
  await fresh(job("j1", "completed", { result: "Done." }));
  expect($(".steps ol")).toBeNull();
  s.ws.personal.steps = true;
  state.draw();
  expect($(".steps ol")).toHaveTextContent("Queued");
});

it("a link in a reply opens in Mercury or, when chosen, asks to open the browser", async () => {
  const reply = job("j1", "completed", { result: "See https://example.com/a" });
  await fresh(reply);
  s.ws.personal.links = "Your browser";
  press("https://example.com/a", $('[data-job="j1"]'));
  await opened();
  expect(within(dialog()).getByRole("link", { name: "Open website" })).toHaveAttribute("href", "https://example.com/a");
  await fresh(reply);
  press("https://example.com/a", $('[data-job="j1"]'));
  await waitFor(() => expect(panel()).not.toBeNull());
  expect($('.tool-rail [aria-label="Browser"]')).toHaveAttribute("aria-pressed", "true");
});

it("tell it something has a way back, two fields and a save that needs words", async () => {
  await rail("Memory");
  const form = () => panel().querySelector<HTMLFormElement>(".memory-form");
  const open = async () => {
    await waitFor(() => within(panel()).getByRole("button", { name: "Tell it something" }));
    press("Tell it something", panel());
    await waitFor(() => expect(form()).not.toBeNull());
  };
  await open();
  const save = () => within(panel()).getByRole("button", { name: "Save" });
  expect(save()).toBeDisabled();
  press("Cancel", panel());
  await waitFor(() => expect(form()).toBeNull());
  await open();
  press("Tell it something", panel()); // the Back control carries the heading
  await waitFor(() => expect(form()).toBeNull());
  await open();
  type(within(panel()).getByRole("textbox", { name: "Title" }), "Pricing");
  type(within(panel()).getByRole("textbox", { name: "Text" }), "Start with scope.");
  expect(save()).toBeEnabled();
  fireEvent.submit(form()!);
  await waitFor(() => expect(sent("brain.add")).toMatchObject([{ title: "Pricing", text: "Start with scope.", scope: "private", agent: "mercury" }]));
});

it("a new room focuses its purpose, ticks Mercury and waits for a name", async () => {
  await fresh(agent("nadia", "Nadia"), thread("nt", "nadia"));
  location.hash = "#rooms";
  await waitFor(() => screen.getByText(/Put agents and people in one room/));
  press("New room", $(".rooms-empty"));
  await opened();
  const name = within(dialog()).getByRole("textbox", { name: "Room name" });
  expect(name).toHaveAttribute("autofocus");
  const ticks = within(dialog()).getAllByRole("checkbox");
  expect(ticks.map((el) => (el as HTMLInputElement).checked)).toEqual([true, false]);
  const create = within(dialog()).getByRole("button", { name: "Create room" });
  expect(create).toBeDisabled();
  type(name, "Launch");
  expect(create).toBeEnabled();
  press("Cancel", dialog());
  await shut();
  press("New room", $(".rooms-empty"));
  await opened();
  press("Close", dialog());
  await shut();
  press("New room", $(".rooms-empty"));
  await opened();
  type(within(dialog()).getByRole("textbox", { name: "Room name" }), "Launch");
  fireEvent.click(within(dialog()).getAllByRole("checkbox")[1]);
  fireEvent.submit(dialog().querySelector("form")!);
  await waitFor(() => expect(sent("room.save")).toMatchObject([{ name: "Launch", agents: ["mercury", "nadia"] }]));
  await shut();
});

it("the first ticked agent leads and a room takes no thirteenth agent", async () => {
  await fresh(...Array.from({ length: 12 }, (_, i) => agent("a" + i, "Agent " + i)));
  press("New room", $(".roster"));
  await opened();
  const ticks = within(dialog()).getAllByRole("checkbox") as HTMLInputElement[];
  for (const tick of ticks) if (!tick.checked && !tick.disabled) fireEvent.click(tick);
  expect(ticks.filter((el) => el.checked)).toHaveLength(12);
  expect(ticks.filter((el) => el.disabled)).toHaveLength(1);
  expect(within(dialog()).getByText("A room can have up to 12 agents.")).toBeVisible();
  type(within(dialog()).getByRole("textbox", { name: "Room name" }), "Full");
  fireEvent.submit(dialog().querySelector("form")!);
  await waitFor(() => expect(sent("room.save")[0]).toMatchObject({ lead: "mercury" }));
});

it("the hire prompt asks for the job, shows six examples and can be left", async () => {
  press("Hire an agent", $(".roster"));
  await opened();
  const job = within(dialog()).getByRole("textbox", { name: "Describe the job" });
  expect(job).toHaveAttribute("autofocus");
  const examples = dialog().querySelector<HTMLElement>(".hire-examples")!;
  expect(examples.querySelectorAll("button")).toHaveLength(6);
  const draft = within(dialog()).getByRole("button", { name: "Draft" });
  expect(draft).toBeDisabled();
  press("Sort my inbox", examples);
  await waitFor(() => expect(job).toHaveValue("Sort my inbox"));
  expect(examples.hidden).toBe(true);
  expect(draft).toBeEnabled();
  press("Not now", dialog());
  await shut();
});

it("the model sheet searches, shows three then all, and saves only a change", async () => {
  press(/Local tools/, box().form!);
  const sheet = await opened();
  const rows = () => [...sheet.querySelectorAll("[data-model]")].map((el) => el.getAttribute("data-model")).filter(Boolean);
  const save = within(sheet).getByRole("button", { name: "Save" });
  // "Local tools" uses no model, so it is offered apart and not counted as one.
  expect(rows()).toHaveLength(4);
  expect(save).toBeDisabled();
  press(/Show all 13/, sheet);
  expect(rows()).toHaveLength(14);
  press(/Show fewer/, sheet);
  expect(rows()).toHaveLength(4);
  const search = within(sheet).getByRole("searchbox", { name: "Search models" });
  type(search, "model-k");
  expect(rows()).toEqual(["Ollama · model-k"]);
  type(search, "nothing like it");
  expect(within(sheet).getByText("No matching models")).toBeInTheDocument();
  fireEvent.keyDown(search, { key: "Escape" });
  expect(search).toHaveValue("");
  type(search, "model-k");
  fireEvent.click(sheet.querySelector('[data-model="Ollama · model-k"]')!);
  expect(save).toBeEnabled();
  press("Cancel", sheet);
  await shut();
  expect(sent("thread.change")).toEqual([]);
});

it("agent settings open how hard it thinks and what it may do", async () => {
  await rail("Agent settings");
  await waitFor(() => expect(panel()).not.toBeNull());
  for (const row of ["Model", "Thinking", "Permission"]) within(panel()).getByRole("button", { name: new RegExp("^" + row) });
  for (const row of ["Tell me", "While it works", "Plan"]) expect(panel()).toHaveTextContent(row);
  // There is one place to run, so there is no row about it.
  expect(panel()).not.toHaveTextContent("Runs on");
  press(/^Thinking/, panel());
  await waitFor(() => within(panel()).getByRole("button", { name: "High" }));
  expect(within(panel()).getAllByRole("button").map((el) => el.textContent)).toEqual(expect.arrayContaining(["Auto", "Low", "Medium", "High"]));
  press("High", panel());
  await waitFor(() => expect(sent("agent.change")).toMatchObject([{ id: "mercury", changes: { effort: "High" } }]));
});

it("the permission page offers three rights and marks the current one", async () => {
  await rail("Agent settings");
  await waitFor(() => expect(panel()).not.toBeNull());
  press(/^Permission/, panel());
  await waitFor(() => within(panel()).getByRole("button", { name: /Ask me first/ }));
  press(/Ask me first/, panel());
  await waitFor(() => expect($("#popover")).not.toBeNull());
  const menu = $("#popover");
  expect([...menu.querySelectorAll("button")].map((el) => el.textContent)).toEqual(["Ask me first", "Read only", "Just do it"]);
  expect(menu.querySelector("button")!.querySelector("svg")).not.toBeNull();
  await choose(/Read only/);
  await waitFor(() => expect(sent("agent.change")).toMatchObject([{ changes: { permission: "Read only" } }]));
  press("Permission", panel());
  await waitFor(() => within(panel()).getByRole("button", { name: /^Permission/ }));
});

it("a shared agent is never offered Just do it, and only its owner can change it", async () => {
  await fresh(agent("nadia", "Nadia", { scope: "workspace" }), thread("nt", "nadia"), agent("kofi", "Kofi", { owner: "other@example.com", scope: "workspace" }), thread("kt", "kofi"));
  location.hash = "#agents/nadia";
  await waitFor(() => screen.getByRole("textbox", { name: "Message Nadia" }));
  press(/Ask me first/, box().form!);
  await waitFor(() => expect($("#popover")).not.toBeNull());
  await waitFor(() => expect(menuItem(/Just do it/)).toBeDisabled());
  location.hash = "#agents/kofi";
  await waitFor(() => screen.getByRole("textbox", { name: "Message Kofi" }));
  expect(within(box().form!).getByRole("button", { name: /Ask me first/ })).toBeDisabled();
});

it("an agent shared with a team is never offered Just do it", async () => {
  await fresh(agent("nadia", "Nadia", { sharedTeam: "t1" }), thread("nt", "nadia"));
  location.hash = "#agents/nadia";
  await waitFor(() => screen.getByRole("textbox", { name: "Message Nadia" }));
  press(/Ask me first/, box().form!);
  await waitFor(() => expect($("#popover")).not.toBeNull());
  await waitFor(() => expect(menuItem(/Just do it/)).toBeDisabled());
});

it("up to eight chats open side by side, and each closes or opens alone", async () => {
  const names = ["a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8"];
  await fresh(...names.flatMap((id) => [agent(id, "Agent " + id), thread("t" + id, id)]));
  const row = (id: string) => $(`.roster [data-key="${id}"]`);
  const panes = () => all(".conversation").map((el) => el.dataset.target);
  fireEvent.click(row("a1"), { metaKey: true });
  await waitFor(() => expect(panes()).toEqual(["mercury", "a1"]));
  fireEvent.contextMenu(row("a2"));
  await choose("Open side by side");
  await waitFor(() => expect(panes()).toHaveLength(3));
  const carried = new Map<string, string>();
  const dataTransfer = { setData: (k: string, v: string) => carried.set(k, v), getData: (k: string) => carried.get(k) ?? "", get types() { return [...carried.keys()]; } };
  fireEvent.dragStart(row("a3"), { dataTransfer });
  fireEvent.drop($(".panes"), { dataTransfer });
  await waitFor(() => expect(panes()).toHaveLength(4));
  for (const id of ["a4", "a5", "a6", "a7"]) fireEvent.click(row(id), { ctrlKey: true });
  await waitFor(() => expect(panes()).toHaveLength(8));
  fireEvent.click(row("a8"), { metaKey: true });
  await screen.findByText("Up to eight chats can be open.");
  expect(panes()).toHaveLength(8);
  press("Close pane", $('.conversation[data-target="a2"]'));
  await waitFor(() => expect(panes()).toHaveLength(7));
  press("Open on its own", $('.conversation[data-target="a3"]'));
  await waitFor(() => expect(panes()).toEqual(["a3"]));
});

const side = thread("side1", "mercury", { type: "side", name: "Pricing tangent", parent: "main", cutoff: Date.parse("2026-12-23T12:00:00Z") });

it("a side chat starts from the panel and has its own message field", async () => {
  await rail("Side chat");
  await waitFor(() => within(panel()).getByRole("button", { name: "Start a side chat" }));
  press("Start a side chat", panel());
  await waitFor(() => expect(sent("thread.new")).toEqual([{ parent: "main" }]));
  await fresh(side);
  await rail("Side chat");
  await waitFor(() => within(panel()).getByRole("button", { name: /Pricing tangent/ }));
  press("New", panel());
  await waitFor(() => expect(sent("thread.new")).toHaveLength(1));
  press(/Pricing tangent/, panel());
  await waitFor(() => expect(box("side")).not.toBeNull());
  expect(panel()).toHaveTextContent(/Picks up from Mercury’s chat as of \d/);
  type(box("side"), "Only here");
  expect(box("main").value).toBe("");
  press("Side chats", panel());
  await waitFor(() => within(panel()).getByRole("button", { name: /Pricing tangent/ }));
});

it("a side chat opens as a page or closes from its menu, and leads back to the main chat", async () => {
  await fresh(side);
  await rail("Side chat");
  await waitFor(() => within(panel()).getByRole("button", { name: /Pricing tangent/ }));
  press(/Pricing tangent/, panel());
  await waitFor(() => within(panel()).getByRole("button", { name: "Side chat menu" }));
  press("Side chat menu", panel());
  await choose("Close");
  await waitFor(() => expect(sent("thread.change")).toMatchObject([{ id: "side1", changes: { closed: true } }]));
  press("New", panel());
  await fresh(side);
  await rail("Side chat");
  await waitFor(() => within(panel()).getByRole("button", { name: /Pricing tangent/ }));
  press(/Pricing tangent/, panel());
  await waitFor(() => within(panel()).getByRole("button", { name: "Side chat menu" }));
  press("Side chat menu", panel());
  await choose("Open as a page");
  await waitFor(() => expect(location.hash).toBe("#agents/mercury/side1"));
  await waitFor(() => expect(box().closest("form")!.dataset.thread).toBe("side1"));
  expect($(".thread-name")).toBeNull();
  expect(panel()).toBeNull();
  press("Chat options", $(".chat-title"));
  await choose("Back to main chat");
  await waitFor(() => expect(box().closest("form")!.dataset.thread).toBe("main"));
});

it("slash and the plus menu offer assigned skills, until the skill is taken away", async () => {
  await fresh(skill, on);
  s.ws.entries.find((e: any) => e.id === "mercury").skills = ["s1"];
  state.draw();
  box().focus();
  type(box(), "/meet");
  const option = () => screen.queryByRole("option", { name: /Meeting notes/ });
  expect(option()).not.toBeNull();
  fireEvent.keyDown(box(), { key: "ArrowDown" });
  fireEvent.keyDown(box(), { key: "Enter" });
  expect(box().value).toBe("/meeting-notes ");
  expect(sent("job.send")).toEqual([]);
  press("Add to message", box().form!);
  await waitFor(() => menuItem("Use a skill"));
  await fresh(skill);
  s.ws.entries.find((e: any) => e.id === "mercury").skills = ["s1"];
  state.draw();
  box().focus();
  type(box(), "/meet");
  expect(option()).toBeNull();
  press("Add to message", box().form!);
  await waitFor(() => menuItem("Attach files"));
  expect(within($("#popover")).queryByRole("menuitem", { name: "Use a skill" })).toBeNull();
});

it("@ picks a member for a direct request or gives a person a task", async () => {
  const nadia = agent("nadia", "Nadia");
  const room = { ...made, kind: "room", id: "r1", name: "Launch", agents: ["mercury", "nadia"], members: ["pat@example.com"], lead: "mercury", goal: "", rules: "", shared: true, permission: "Ask me first", location: "Agent default" };
  await fresh(nadia, thread("nt", "nadia"), room, thread("rt", "r1", { room: "r1" }));
  location.hash = "#agents/r1";
  await waitFor(() => screen.getByRole("textbox", { name: "Message Launch" }));
  box().focus();
  type(box(), "@nad");
  fireEvent.click(screen.getByRole("option", { name: /Nadia/ }));
  expect(within(box().form!).getByRole("button", { name: /Nadia/ })).toBeInTheDocument();
  type(box(), "Check the list");
  fireEvent.keyDown(box(), { key: "Enter" });
  await waitFor(() => expect(sent("job.send")).toMatchObject([{ thread: "rt", delegate: "nadia", prompt: "Check the list" }]));
  await waitFor(() => expect(box().value).toBe(""));
  box().focus();
  type(box(), "@pat");
  fireEvent.click(screen.getByRole("option", { name: /pat@example.com/ }));
  await waitFor(() => expect(dialog()).not.toBeNull());
  expect(dialog()).toHaveTextContent("pat@example.com");
});

it("the count in the list of agents opens what waits, grouped by agent", async () => {
  const waiting = job("w1", "waiting", { agent: "nadia", agentName: "Nadia", thread: "nt", wait: "approval", question: "Save the plan?", proposal: { tool: "page", name: "Plan", text: "Body" } });
  await fresh(agent("nadia", "Nadia"), thread("nt", "nadia"), waiting);
  s.ws.inbox = { ...s.ws.inbox, ids: ["w1"] };
  state.draw();
  press(/Needs you/, $(".roster"));
  await opened();
  expect(dialog()).toHaveTextContent("Nadia");
  expect(dialog()).toHaveTextContent("Save the plan?");
});

it("an empty Drafts panel shows its loading card and then says nothing is waiting", async () => {
  held = [];
  await rail("Drafts");
  expect(within(panel()).getByRole("status", { name: "Loading Drafts" })).toBeInTheDocument();
  await waitFor(() => expect(held).toHaveLength(1));
  held.splice(0).forEach((go) => go());
  await waitFor(() => expect(panel()).toHaveTextContent("Nothing waiting. Mercury never sends on its own."));
});

it.each([
  ["Files", 4, [["230px", "115px"], ["207px", "115px"], ["184px", "115px"], ["161px", "115px"]]],
  ["Schedules", 3, null],
  ["Skills", 3, null],
  ["Apps", 3, null],
])("%s shows its placeholders while loading", async (name, rows, widths) => {
  held = [];
  await rail(name as string);
  const loading = within(panel()).getByRole("status", { name: "Loading " + name });
  const drawn = [...loading.children];
  expect(drawn).toHaveLength(rows as number);
  const lines = drawn.map((el) => [...el.querySelectorAll("span")].map((s) => s.style.width));
  expect(lines.every((line) => line.length === 2)).toBe(true);
  if (widths) expect(lines).toEqual(widths);
  if (name === "Schedules") {
    expect(drawn.every((el) => el.querySelector("b"))).toBe(true);
    within(panel()).getByRole("button", { name: "New schedule" });
  }
  await waitFor(() => expect(held).toHaveLength(1));
  held.splice(0).forEach((go) => go());
  await waitFor(() => expect(panel().querySelector(".skeleton")).toBeNull());
  if (name === "Skills") expect(panel()).toHaveTextContent("No skills on yet");
  if (name === "Apps") expect(panel()).toHaveTextContent("No apps yet");
});

it("Command Return approves a focused request and Escape declines it", async () => {
  const waiting = job("w1", "waiting", { wait: "approval", question: "Save the plan?", proposal: { tool: "page", name: "Plan", text: "Body" } });
  // jsdom has no layout. The whole text is in view.
  const height = vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(40);
  for (const [key, choice] of [[{ key: "Enter", ctrlKey: true }, "approve"], [{ key: "Escape" }, "deny"]] as const) {
    await fresh(waiting);
    const card = $(".request");
    card.focus();
    fireEvent.keyDown(card, key);
    await waitFor(() => expect(sent("job.respond")).toMatchObject([{ id: "w1", choice }]));
  }
  height.mockRestore();
});

it("unsent words stay with their own chat across a reload", async () => {
  const { restoreDrafts } = await import("../shell/session-drafts.js");
  const id = "a".repeat(32);
  await fresh(thread(id, "mercury", { type: "job", name: "Job thread", parent: "main" }));
  location.hash = "#agents/mercury/" + id;
  await waitFor(() => expect(box().closest("form")!.dataset.thread).toBe(id));
  type(box(), "Not sent yet");
  s.drafts.clear(); // what a reload forgets
  restoreDrafts(s);
  state.draw();
  expect(box().value).toBe("Not sent yet");
  location.hash = "#agents";
  await waitFor(() => expect(box().value).toBe(""));
});

const waitingJob = (id: string, more = {}) =>
  job(id, "waiting", { wait: "approval", question: "Save the plan?", proposal: { tool: "page", name: "Plan", text: "Body of the plan" }, ...more });
const needs = (...ids: string[]) => {
  s.ws.inbox = { ...s.ws.inbox, ids };
  state.draw();
};

it("an approval puts No on the left, the action on the right, and only a press approves", async () => {
  const height = vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(40);
  await fresh(waitingJob("w1"));
  needs("w1");
  const answers = within($(".request").querySelector<HTMLElement>("[data-answers]")!);
  expect(answers.getAllByRole("button").map((el) => el.textContent)).toEqual(["No", "Edit", "Save page"]);
  say("yes, approve it");
  await waitFor(() => expect(sent("job.send")).toHaveLength(1));
  expect(sent("job.respond")).toEqual([]);
  press("Edit", $(".request"));
  await opened();
  type(within(dialog()).getByRole("textbox", { name: "Contents" }), "New body");
  fireEvent.submit(dialog().querySelector("form")!);
  await waitFor(() => expect(sent("job.respond")).toMatchObject([{ id: "w1", version: 1, choice: "edit", text: "New body" }]));
  height.mockRestore();
});

it("a long request is read to the end before it can be approved, and a changed one closes", async () => {
  let scrolled = 0;
  const height = vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(40);
  const full = vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockReturnValue(400);
  const top = vi.spyOn(HTMLElement.prototype, "scrollTop", "get").mockImplementation(() => scrolled);
  await fresh(waitingJob("w1"));
  needs("w1");
  const card = $(".request");
  expect(card.querySelector('[data-cmd="approve"]')).not.toBeVisible();
  card.focus();
  fireEvent.keyDown(card, { key: "Enter", ctrlKey: true }); // the keyboard opens the whole text first
  await opened();
  const save = () => within(dialog()).getByRole("button", { name: "Save page" });
  expect(save()).toBeDisabled();
  expect(dialog()).toHaveTextContent("Read to the end to enable Save page.");
  scrolled = 360;
  fireEvent.scroll(dialog().querySelector("pre")!);
  expect(save()).toBeEnabled();
  workspace.entries.find((e: any) => e.id === "w1").version = 2;
  workspace.revision += 1;
  await state.refresh();
  await shut();
  expect(sent("job.respond")).toEqual([]);
  height.mockRestore();
  full.mockRestore();
  top.mockRestore();
});

it("a request can be replaced with other words, or declined so it folds to its result", async () => {
  await fresh(waitingJob("w1"));
  needs("w1");
  press("More options for this request", $(".request"));
  await choose("Tell the agent what to do instead");
  const instead = await waitFor(() => screen.getByRole("textbox", { name: "What should Mercury do instead?" }));
  expect(within($(".request")).getByRole("button", { name: "Send" })).toBeDisabled();
  type(instead, "Make it shorter");
  press("Send", $(".request"));
  await waitFor(() => expect(sent("job.redirect")).toEqual([{ id: "w1", version: 1, text: "Make it shorter" }]));
  await fresh(job("w1", "denied", { result: "Declined. No changes were made.", decision: "denied" }));
  expect($(".request")).toBeNull();
  expect($('[data-job="w1"]')).toHaveTextContent("Declined. No changes were made.");
});

it("a question is answered on its card and counts as needing you", async () => {
  await fresh(job("q1", "waiting", { wait: "question", question: "Which quarter?" }));
  needs("q1");
  expect($(".statusbar")).toHaveTextContent("1 needs you");
  press("Answer", $(".request"));
  await opened();
  type(dialog().querySelector("textarea")!, "The fourth");
  fireEvent.submit(dialog().querySelector("form")!);
  await waitFor(() => expect(sent("job.respond")).toMatchObject([{ id: "q1", choice: "answer", text: "The fourth" }]));
});

it("the status bar counts what is working and lists it", async () => {
  expect($(".statusbar")).toHaveTextContent("0 working");
  await fresh(job("j1", "running"));
  press(/1 working/, $(".statusbar"));
  await waitFor(() => menuItem(/Mercury · running/));
});

it("a floating chat has the shared messages and draft, closes, and opens in full", async () => {
  await fresh(agent("nadia", "Nadia"), thread("nt", "nadia"), job("n1", "completed", { agent: "nadia", agentName: "Nadia", thread: "nt", result: "1. First\n2. Second", ended: made.created }));
  // On the server, so that a saved choice does not undo it.
  Object.assign(workspace.personal, { dock: true });
  Object.assign(workspace.member, { pins: ["nadia"] });
  workspace.revision += 1;
  await state.refresh(true);
  const face = () => $('.dock-face[data-key="nadia"]');
  const float = () => $(".float-chat");
  const open = async () => {
    fireEvent.click(face());
    await waitFor(() => expect(float()).not.toBeNull());
  };
  expect($(".new-dot")).not.toBeNull();
  fireEvent.contextMenu(face());
  await choose("Mark as read");
  await waitFor(() => expect(JSON.stringify(posts.at(-1))).toContain("n1"));
  fireEvent.contextMenu(face());
  await choose("Remove from dock");
  await waitFor(() => expect(posts.at(-1)![1]).toMatchObject({ values: { pins: [] } }));
  $("#popover")?.remove();
  await open();
  expect(float().querySelectorAll(".bubble ol li")).toHaveLength(2);
  const steps = within(float()).getByRole("button", { name: /1 step/ });
  expect(steps).toHaveAttribute("aria-expanded", "false");
  press(/1 step/, float());
  await waitFor(() => expect(float().querySelector(".steps ol")).not.toBeNull());
  expect(within(float()).getByRole("button", { name: "Send" })).toBeDisabled();
  type(box("float"), "Half typed");
  press("Conversation menu", float());
  await choose("Open in Mercury");
  await waitFor(() => expect(location.hash).toBe("#agents/nadia"));
  await waitFor(() => expect(box("main").value).toBe("Half typed"));
  location.hash = "#agents";
  await new Promise((done) => setTimeout(done, 20));
  s.float = "";
  state.draw();
  await open();
  press("Close floating chat", float());
  await waitFor(() => expect(float()).toBeNull());
  await open();
  fireEvent.pointerDown($("#app"));
  expect(float()).toBeNull();
});

it("a message whose reply was lost is checked, not sent twice", async () => {
  lose = true;
  say("Hello");
  await waitFor(() => expect(s.offline).toBe(true));
  expect(box().value).toBe("Hello");
  const first = ids.at(-1);
  accepted = [first!];
  await state.refresh();
  await waitFor(() => expect(box().value).toBe(""));
  expect(sent("job.send")).toHaveLength(1);
});

it("a message that never arrived stays typed until it is sent again, under the same number", async () => {
  lose = true;
  say("Hello");
  await waitFor(() => expect(s.offline).toBe(true));
  await state.refresh();
  expect(box().value).toBe("Hello");
  expect(sent("job.send")).toHaveLength(1);
  fireEvent.keyDown(box(), { key: "Enter" });
  await waitFor(() => expect(sent("job.send")).toHaveLength(2));
  expect(new Set(ids).size).toBe(1);
});

it("words typed while the connection comes back are kept", async () => {
  lose = true;
  say("Hello");
  await waitFor(() => expect(s.offline).toBe(true));
  type(box(), "Hello again");
  accepted = [ids.at(-1)!];
  await state.refresh();
  expect(s.offline).toBe(false);
  expect(box().value).toBe("Hello again");
});

it("an older copy of the workspace arriving late changes nothing", async () => {
  await fresh(side);
  workspace = { ...structuredClone(workspace), revision: workspace.revision - 1, entries: base.workspace.entries };
  await state.refresh();
  expect(state.all("thread").map((t: any) => t.id)).toContain("side1");
});

it("Mercury leads the list as chief of staff and a click opens the chat", async () => {
  await fresh(agent("nadia", "Nadia"), thread("nt", "nadia"));
  location.hash = "#agents/nadia";
  await waitFor(() => screen.getByRole("textbox", { name: "Message Nadia" }));
  const card = $(".lead-card");
  expect(card).toHaveTextContent("MercuryChief of staff");
  expect(card.querySelector(".face.orbit")).not.toBeNull();
  fireEvent.click(card);
  await waitFor(() => screen.getByRole("textbox", { name: "Message Mercury" }));
});

it("the skill panel has a switch for each agent", async () => {
  await fresh(skill, on);
  await rail("Skills");
  expect($('.tool-rail [aria-label="Skills"] use').getAttribute("href")).toContain("#WandSparkles");
  expect($('.tool-rail [aria-label="Memory"] use').getAttribute("href")).toContain("#Brain");
  await waitFor(() => within(panel()).getByRole("switch", { name: "Meeting notes for Mercury" }));
  fireEvent.click(within(panel()).getByRole("switch", { name: "Meeting notes for Mercury" }));
  await waitFor(() => expect(posts.filter(([path]) => path.includes("/action/"))).toHaveLength(1));
  expect(posts.at(-1)![1]).toMatchObject({ id: "mercury" });
});

const mail = (id: string, name: string) => waitingJob(id, { wait: "draft", question: name, proposal: { tool: "email", name, to: ["pat@example.com"], cc: [], text: "Line one\nLine two" } });

it("an email draft is written with recipient, copy, subject and the whole text, and nothing is sent", async () => {
  press("Add to message", box().form!);
  await choose("Prepare email draft");
  await opened();
  for (const [name, value] of [["to", "pat@example.com"], ["cc", "lee@example.com"], ["subject", "Hello"], ["text", "Line one\nLine two"]])
    type(dialog().querySelector(`[name="${name}"]`)!, value);
  for (const label of ["To", "Cc", "Subject", "Message"]) expect(dialog()).toHaveTextContent(label);
  expect(dialog()).toHaveTextContent("Nothing is sent from here.");
  fireEvent.submit(dialog().querySelector("form")!);
  await waitFor(() =>
    expect(sent("mail.prepare")).toEqual([{ thread: "main", to: ["pat@example.com"], cc: ["lee@example.com"], subject: "Hello", text: "Line one\nLine two" }]));
});

it("drafts are reviewed one by one, edited, dismissed, and a long one is read first", async () => {
  const height = vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(40);
  const full = vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockReturnValue(400);
  await fresh(mail("m1", "First note"), mail("m2", "Second note"));
  needs("m1", "m2");
  within($('[data-job="m1"]')).getByRole("button", { name: "Show whole draft" });
  await rail("Drafts");
  await waitFor(() => within(panel()).getByRole("button", { name: "One by one" }));
  press("One by one", panel());
  await opened();
  expect(dialog()).toHaveTextContent("1 of 2");
  expect(within(dialog()).getByRole("button", { name: "Save locally" })).toBeDisabled();
  press("Next", dialog());
  await waitFor(() => expect(dialog()).toHaveTextContent("2 of 2"));
  press("Edit", dialog());
  await waitFor(() => expect(dialog().querySelector('[name="text"]')).toHaveValue("Line one\nLine two"));
  press("Close", dialog());
  await shut();
  press("Review", panel());
  await opened();
  press("More options for this request", dialog());
  await choose("Replace draft");
  await waitFor(() => expect(dialog()).toHaveTextContent("The previous version will close unsent"));
  expect(dialog().querySelector('[name="text"]')).toHaveValue("Line one\nLine two");
  press("Close", dialog());
  await shut();
  press("Review", panel());
  await opened();
  press("Dismiss", dialog());
  await waitFor(() => expect(sent("job.respond")).toMatchObject([{ choice: "deny" }]));
  height.mockRestore();
  full.mockRestore();
});

it("a change to a schedule typed in the chat shows before and after, and saves only the reviewed version", async () => {
  const schedule = { ...made, kind: "schedule", id: "sc1", name: "Morning", prompt: "/today", agent: "mercury", thread: "main", room: "", zone: "UTC", frequency: "Daily", at: "07:00",
    onDate: "", interval: 1, endHour: 20, days: [0, 1, 2, 3, 4], monthDay: 1, enabled: true, away: "Wait", notify: true, skipWeekends: false, leadJob: false, ask: false, gaps: [], occurrences: [], version: 3 };
  await fresh(schedule);
  say("Change the schedule “Morning” to every Monday at 9");
  await opened();
  expect(dialog()).toHaveTextContent("Before and after");
  expect(dialog().querySelector(".schedule-delta del")).toHaveTextContent("07:00");
  expect(dialog().querySelector(".schedule-delta")).toHaveTextContent("09:00");
  expect(sent("schedule.save")).toEqual([]);
  fireEvent.submit(dialog().querySelector("form")!);
  await waitFor(() => expect(sent("schedule.save")).toMatchObject([{ id: "sc1", version: 3, at: "09:00", frequency: "Weekdays", days: [0] }]));
});

it("shows a change asked of Mercury with its own button, and lets it be asked differently", async () => {
  const nadia = agent("nadia", "Nadia", { version: 3 });
  const card = { pins: { nadia: 3 }, text: "Agent · Nadia\nName · Nadia → Nina", button: "Change Nadia", said: "Here is the change." };
  const waiting = job("w1", "waiting", { wait: "approval", question: "Change Nadia?", leadCard: card, proposal: { tool: "lead", name: "Change Nadia", text: card.text } });
  await fresh(nadia, waiting);
  const request = await waitFor(() => $(".request"));
  expect(request).toHaveTextContent("Name · Nadia → Nina");
  expect(request).toHaveTextContent("Here is the change.");
  expect(within(request).getByRole("button", { name: "Change Nadia" })).toBeInTheDocument();
  expect(within(request).queryByRole("button", { name: "Edit" })).toBeNull();
  press("Change something", request);
  await waitFor(() => expect($(".new-request input")).not.toBeNull());
  type($(".new-request input"), "Call her Noor");
  press("Send", request);
  await waitFor(() => expect(sent("job.redirect")).toEqual([{ id: "w1", version: 1, text: "Call her Noor" }]));
});

it("says when what a change card was made from has changed, and offers no yes", async () => {
  const nadia = agent("nadia", "Nadia", { version: 4 });
  const card = { pins: { nadia: 3 }, text: "Name · Nadia → Nina", button: "Change Nadia", said: "" };
  const waiting = job("w1", "waiting", { wait: "approval", question: "Change Nadia?", leadCard: card, proposal: { tool: "lead", name: "Change Nadia", text: card.text } });
  await fresh(nadia, waiting);
  const request = await waitFor(() => $(".request"));
  expect(request).toHaveTextContent("Nothing was changed");
  expect(within(request).queryByRole("button", { name: "Change Nadia" })).toBeNull();
  expect(within(request).getByRole("button", { name: "No" })).toBeInTheDocument();
  expect(within(request).getByRole("button", { name: "Change something" })).toBeInTheDocument();
});

it("shows the memory to forget from the Brain, and asks once more before deleting it", async () => {
  const nadia = agent("nadia", "Nadia", { version: 3 });
  const memory = { id: "k1", version: 1, kind: "knowledge", workspace: "w", owner: "me", scope: "private", created: 1, updated: 1, title: "Door code", text: "It is in the blue folder." };
  const card = { pins: { k1: 1 }, text: "Also · Forgetting deletes it.", button: "Forget memory", said: "", forgets: ["k1"] };
  const waiting = job("w1", "waiting", { wait: "approval", question: "Forget memory?", leadCard: card, proposal: { tool: "forget", name: "Forget memory", text: card.text } });
  const height = vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(40);
  await fresh(nadia, memory, waiting);
  const request = await waitFor(() => $(".request"));
  expect(request).toHaveTextContent("It is in the blue folder.");
  await waitFor(() => expect(within(request).getByRole("button", { name: "Forget memory…" })).toBeEnabled());
  press("Forget memory…", request);
  await waitFor(() => expect($("#dialog")).toHaveTextContent("Forget this memory?"));
  expect($("#dialog")).toHaveTextContent("It is in the blue folder.");
  expect(sent("job.respond")).toEqual([]);
  press("Forget permanently", $("#dialog"));
  await waitFor(() => expect(sent("job.respond")).toEqual([{ id: "w1", version: 1, choice: "forget" }]));
  height.mockRestore();
});

const card = (id: string, type: string, title: string, more = {}) => ({ ...made, kind: "received", id, type, title, agentName: "Claude Code", prompt: title, status: "waiting", wait: "to review", warning: "", ...more });
/** Opens a card the way Needs you does. */
const openCard = async (...entries: { id: string }[]) => {
  await fresh(...entries);
  const ui = await import("../shell/ui.js");
  ui.fire("received", entries[0].id);
  return opened();
};

it("a summary from another program is kept only as the person left it", async () => {
  const sum = card("c1", "conversation", "Lease talk", { summary: "We looked at the lease.", decisions: ["Sign in May"], sources: ["lease.pdf"] });
  const box = await openCard(sum);
  expect(box).toHaveTextContent("Claude Code, a program outside Mercury, sent this.");
  expect(sent("received.save")).toEqual([]);
  type(within(box).getByLabelText("Summary"), "We agreed the lease.");
  fireEvent.submit(box.querySelector("form")!);
  await waitFor(() => expect(sent("received.save")).toMatchObject([{ id: "c1", version: 1, title: "Lease talk", summary: "We agreed the lease.", decisions: "Sign in May", sources: "lease.pdf", scope: "private" }]));
});

it("an agent from another program opens the import preview and hires nothing by itself", async () => {
  const box = await openCard(card("c2", "agent", "Clerk", { text: "You are Clerk. <b>Keep</b> the books." }));
  expect(box.querySelector("pre")!.textContent).toBe("You are Clerk. <b>Keep</b> the books.");
  press("Open", box);
  await waitFor(() => expect(dialog()).toHaveTextContent("Clerk"));
  await waitFor(() => expect(dialog().querySelector("form")).not.toBeNull());
  expect(posts.filter(([path]) => path.includes("/action/"))).toEqual([]);
});

it("a skill from another program is shown in full before it is saved, and can be dismissed", async () => {
  const sent_ = card("c3", "skill", "Minutes", { text: "Write short minutes." });
  let box = await openCard(sent_);
  press("Open", box);
  await waitFor(() => expect(within(dialog()).getByDisplayValue("Write short minutes.")).toBeInTheDocument());
  expect(posts.filter(([path]) => path.includes("/action/"))).toEqual([]);
  box = await openCard(sent_);
  press("Dismiss", box);
  await waitFor(() => expect(sent("received.dismiss")).toMatchObject([{ id: "c3", version: 1 }]));
});

it("says an agent may not use other apps until ticked, and lists what was done there", async () => {
  await fresh(job("mac1", "completed", { ended: Date.now(), steps: [{ at: made.created, tool: "Mac", text: "✓ Step 1: Press Send Message" }] }));
  await rail("Computer");
  expect(panel()).toHaveTextContent("May not use other apps");
  expect(within(panel()).getByRole("list", { name: "Steps on this Mac" })).toHaveTextContent("✓ Step 1: Press Send Message");
});

it("offers other apps only to a private agent, and says so for a shared one", async () => {
  await fresh(agent("nadia", "Nadia", { scope: "workspace", tools: ["Brain", "Mac"] }), thread("nt", "nadia"));
  location.hash = "#agents/nadia";
  await waitFor(() => expect($(".tool-rail")).not.toBeNull());
  await rail("Computer");
  await waitFor(() => expect(panel()).toHaveTextContent("Only a private agent can use other apps"));
  expect(panel()).not.toHaveTextContent("May use other apps");
});

it("takes the box for other apps out of the form once the agent is shared", async () => {
  const members = [{ ...base.workspace.members[0], role: "owner" }];
  await fresh(agent("nadia", "Nadia", { tools: ["Brain", "Mac"] }), thread("nt", "nadia"));
  s.ws.members = members;
  location.hash = "#agents/nadia";
  await waitFor(() => expect($(".tool-rail")).not.toBeNull());
  await rail("Agent");
  press("Change look", panel());
  const form = await opened();
  const other = () => within(form).queryByRole("checkbox", { name: /Use other apps on this Mac/ });
  expect(other()).toBeChecked();
  const scope = within(form).getByRole("combobox", { name: "Who can use it" });
  fireEvent.change(scope, { target: { value: "workspace" } });
  expect(other()).toBeNull();
  fireEvent.change(scope, { target: { value: "private" } });
  expect(other()).toBeChecked();
});

it("gives an agent a seat under a person, and the person takes it away", async () => {
  const sam = "sam@example.com";
  base.workspace.members.push({ address: sam, name: "Sam", role: "member" } as (typeof base.workspace.members)[number]);
  await fresh(agent("a-seat", "Scout", { scope: "workspace" }));
  const ui = await import("../shell/ui.js");
  ui.fire("org-move", "a-seat");
  let box = await opened();
  fireEvent.change(within(box).getByRole("combobox"), { target: { value: sam } });
  fireEvent.click(within(box).getByRole("checkbox", { name: /takes work only from them/ }));
  fireEvent.submit(box.querySelector("form")!);
  await waitFor(() => expect(sent("agent.seat")).toEqual([{ id: "a-seat", version: 1, person: sam }]));
  expect(sent("agent.change")).toEqual([]);

  // Somebody else's agent with a seat under the person who looks.
  await fresh(agent("a-mine", "Helper", { scope: "workspace", owner: sam, seat: base.workspace.actor }));
  ui.fire("agent-details", "a-mine");
  box = await opened();
  expect(box).toHaveTextContent("Sits under");
  press("Take the seat away", box);
  await waitFor(() => expect(sent("agent.seat")).toEqual([{ id: "a-mine", version: 1, person: "" }]));
});

it("choosing Read only while a card waits is asked first", async () => {
  await fresh(waitingJob("w1"));
  press("Ask me first", $('.composer[data-context="main"]'));
  await choose(/Read only/);
  await opened();
  expect(dialog()).toHaveTextContent("what its card asks is dropped");
  expect(sent("agent.change")).toEqual([]);
  fireEvent.submit(dialog().querySelector("form")!);
  await waitFor(() => expect(sent("agent.change")).toMatchObject([{ changes: { permission: "Read only" } }]));
});

it("Just do it names everything that stops asking", async () => {
  await fresh();
  press("Ask me first", $('.composer[data-context="main"]'));
  await choose(/Just do it/);
  await opened();
  for (const word of ["pages", "files", "notes", "tasks", "drafts", "memory"]) expect(dialog()).toHaveTextContent(word);
});

it("a closed side chat is still listed, marked closed", async () => {
  await fresh(thread("side1", "mercury", { type: "side", name: "Pricing tangent", closed: true, cutoff: made.created }));
  await rail("Side chat");
  await waitFor(() => within(panel()).getByRole("button", { name: /Pricing tangent · Closed/ }));
});

it("the items of a list are named, without the words Mercury wrote for them", async () => {
  const batch = { id: "b1", thread: "main" };
  await fresh(job("b1", "completed", { result: "Done", batch: [] }),
    job("i1", "completed", { planJob: batch.id, batchItem: "Acme", prompt: "Do the finished piece of work shown to you", result: "ok" }),
    job("p1", "completed", { prompt: "plain" }));
  expect($('[data-job="i1"]')).toHaveTextContent("For every one · Acme");
  expect($('[data-job="i1"]')).not.toHaveTextContent("Do the finished piece of work");
});

it("my own message can be copied, or put back into the message box", async () => {
  await fresh(job("j1", "completed", { prompt: "Summarize the Acme call", result: "Done" }));
  type(box(), "First");
  press("Edit and send again", $('[data-job="j1"]'));
  await waitFor(() => expect(box().value).toBe("First\nSummarize the Acme call"));
  expect(within($('[data-job="j1"]')).getByRole("button", { name: "Copy message" })).toBeInTheDocument();
});

it("a thread under a reply shows that reply", async () => {
  await fresh(job("j1", "completed", { prompt: "hello", result: "The reply itself" }),
    thread("t1", "mercury", { type: "branch", name: "hello", job: "j1", cutoff: made.created }));
  location.hash = "#agents/mercury/t1";
  await waitFor(() => expect($(".branch-intro")).not.toBeNull());
  expect($(".history")).toHaveTextContent("The reply itself");
});

it("a deleted file can be restored, or deleted for good", async () => {
  await fresh({ ...made, kind: "deletedFile", id: "deleted-f1", file: "f1", name: "Offer", type: "Pages", until: Date.now() + 9e8 });
  location.hash = "#artifacts";
  await waitFor(() => screen.getByRole("region", { name: "Recently deleted" }));
  press("Restore", screen.getByRole("region", { name: "Recently deleted" }));
  await waitFor(() => expect(sent("artifact.restore")).toEqual([{ id: "f1" }]));
  press("Delete for good", screen.getByRole("region", { name: "Recently deleted" }));
  await opened();
  fireEvent.submit(dialog().querySelector("form")!);
  await waitFor(() => expect(sent("artifact.purge")).toEqual([{ id: "f1" }]));
});
