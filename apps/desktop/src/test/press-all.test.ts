/// <reference types="vite/client" />
// Presses every control of every screen and of the command menu, without a model and with one. A press
// that changes nothing, opens nothing, asks nothing and says nothing is a control without an effect.
import { fireEvent, waitFor } from "@testing-library/react";
import { afterAll, beforeAll, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

class Stream extends EventTarget {
  static CLOSED = 2;
  readyState = 0;
  onopen = () => {};
  onerror = () => {};
  close() {}
}

const me = fixture.workspace.actor;
const data = structuredClone(fixture.workspace) as any;
const session = structuredClone(fixture.session) as any;
const record = (kind: string, id: string, more: object = {}) => ({
  kind, id, workspace: "studio", owner: me, scope: "private", version: 1, created: 1, updated: 1, ...more,
});
const [mercury] = data.entries;
data.entries.push(
  { ...mercury, id: "helper", name: "Helper", lead: false, template: "" },
  record("thread", "helper-main", { target: "helper", type: "main", room: "", name: "Main chat", model: "", closed: false }),
  record("room", "room1", { name: "Launch", agents: ["mercury", "helper"], members: [me], lead: "mercury", goal: "",
    rules: "", archived: false }),
  record("thread", "room-main", { target: "room1", type: "main", room: "room1", name: "Main chat", model: "",
    closed: false }),
  record("source", "src", { title: "Offer", type: "Memory", enabled: true, original: "o", scope: "workspace" }),
  record("knowledge", "offer", { title: "Offer", text: "Audits", description: "", area: "Business", slot: "What we sell",
    state: "approved", source: "src", scope: "workspace" }),
  record("artifact", "plan", { name: "plan.md", type: "Text and code", text: "Plan", size: 4, mime: "text/markdown" }),
  record("job", "done", { thread: "main", agent: "mercury", agentName: "Mercury", status: "completed", prompt: "Plan",
    result: "Planned.", steps: [], attachments: [], citations: [{ id: "offer" }], wait: "", model: "Local tools",
    location: "Local", permission: "Ask me first", started: 1, ended: 2 }),
);
const catalog = { discoveryRules: [], agents: [], teams: [], skills: [], apps: [], areas: [], kinds: [], faces: [] };

function answer(path: string): unknown {
  if (path === "session") return session;
  if (path === "w/studio") return structuredClone(data);
  if (path === "w/studio/revision")
    return { workspace: data.revision, user: data.userRevision, archive: { state: "none" }, listener: 1 };
  if (path === "catalog") return catalog;
  if (path === "apps") return { apps: [], onDeviceOnly: false };
  if (path === "connections") return { connections: [], pending: [], onDeviceOnly: false };
  if (path === "models") return { status: "none", enabled: true, available: [], missing: [], models: ["Local tools"] };
  if (path === "model-setup") return { keys: [], others: [], onDeviceOnly: false };
  if (path === "model-setup/programs") return { programs: [] };
  if (path === "tidy") return { moves: [], skipped: [], canUndo: false };
  if (path === "computer") return { folders: {}, saveFolders: [], toolUrls: [], restartNeeded: false };
  if (path === "account/sessions") return [{ id: 1, port: 1, active: 1, here: true }];
  if (path === "diagnostics") return { files: [], logs: 2048 };
  if (path === "w/studio/storage")
    return { count: 1, measured: 1, revision: data.revision, total: 1, free: 1, sizes: {} };
  if (path === "w/studio/org") return { past: [] };
  if (path.startsWith("search?q=")) return { results: [] };
  if (path.startsWith("w/studio/item/")) return data.entries.find((e: any) => e.id === path.split("/").at(-1));
}

const ROUTES = [
  "agents", "agents/helper", "agents/room1", "marketplace", "brain", "brain/business", "brain/folders", "artifacts",
  "canvas", "mind/notes", "mind/meetings", "mind/tasks", "mind/graph", "mind/automations", "mind/connections",
  "mind/enterprise", "settings/profile", "settings/appearance", "settings/notifications", "settings/devices",
  "settings/privacy", "settings/mercury", "settings/hover", "settings/notch", "settings/plans", "settings/run",
  "settings/connected", "settings/dock", "settings/workspace", "settings/connections", "settings/secrets", "settings/about",
];
const CONTROLS = "button, [role=button], summary, a:not([href]), input[type=checkbox], input[type=radio]";
// The choice that is already made has nothing left to do.
const CHOSEN = "[aria-current], [aria-pressed=true], [aria-checked=true], [aria-selected=true], .selected";

let asked = 0;
let other = 0;
// A command that crashes, or that nothing answers, says so too, which would pass for an effect.
const crashes: string[] = [];
let app: any;
let ui: any;
let start: { filters: object; pane: unknown };
const pause = (ms: number) => new Promise((done) => setTimeout(done, ms));
const q = (selector: string) => document.querySelector<HTMLElement>(selector);

const seen = () =>
  [document.body.innerHTML, location.href, asked, other, JSON.stringify({ ...localStorage })].join("\n");

async function settled() {
  let last = "";
  for (let i = 0; i < 100; i++) {
    const now = seen();
    if (now === last) return;
    last = now;
    await pause(15);
  }
}

async function open(route: string) {
  ui.dismiss();
  q("#popover")?.remove();
  const alerts = q("#alerts");
  if (alerts) alerts.innerHTML = "";
  Object.assign(app.s, { filters: structuredClone(start.filters), pane: start.pane });
  if (location.hash !== "#" + route) {
    const moved = new Promise((done) => window.addEventListener("hashchange", done, { once: true }));
    location.hash = "#" + route;
    await moved;
  }
  app.draw();
  await settled();
}

// Days, sizes and counts differ only in their number or date, and one of them stands for all.
const name = (el: Element) =>
  el.classList.contains("day-dot") ? "activity-day" : `${(el as HTMLElement).dataset.cmd || el.tagName.toLowerCase()} "${
    (el.getAttribute("aria-label") || el.textContent || "").replace(/\s+/g, " ").replace(/\d+/g, "#").trim().slice(0, 40)}"`;

const usable = (root: string) =>
  [...document.querySelectorAll<HTMLElement>(root)]
    .flatMap((box) => [...box.querySelectorAll<HTMLElement>(CONTROLS)])
    .filter((el) => !el.matches(":disabled") && !el.matches(CHOSEN) && !el.closest("[hidden]"));

async function press(el: HTMLElement) {
  (document.activeElement as HTMLElement | null)?.blur();
  const before = seen();
  const focus = document.activeElement;
  fireEvent.click(el);
  for (let i = 0; i < 100; i++) {
    await pause(10);
    if (seen() !== before || document.activeElement !== focus) return true;
  }
  return false;
}

// The bars and the settings menu are the same on every screen, so each of their controls is pressed once.
const AROUND = ".nav-rail, .settings-menu, header.top, .statusbar";

/** Every control that `find` shows after `show`, pressed one at a time from the same start. */
async function pressAll(show: () => Promise<void>, find: () => HTMLElement[], where: string, done: Set<string>) {
  const dead: string[] = [];
  await show();
  const names = [...new Set(find().filter((el) => !done.has(name(el))).map((el) => {
    if (el.closest(AROUND)) done.add(name(el));
    return name(el);
  }))];
  for (const wanted of names) {
    await show();
    const el = find().find((found) => name(found) === wanted);
    if (el && !(await press(el))) dead.push(where + ": " + wanted);
  }
  return { dead, count: names.length };
}

beforeAll(async () => {
  document.body.innerHTML = new DOMParser().parseFromString(page, "text/html").body.innerHTML;
  vi.stubGlobal("EventSource", Stream);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  vi.stubGlobal("fetch", vi.fn(async (input: string) => {
    asked += 1;
    const body = answer(String(input).replace(/^\/(api\/)?/, ""));
    return body === undefined ? Response.json({ detail: "Not here." }, { status: 404 }) : Response.json(body);
  }));
  const counted = () => { other += 1; };
  vi.spyOn(HTMLInputElement.prototype, "click").mockImplementation(function (this: HTMLInputElement) {
    if (this.type === "file") counted();
    else this.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  });
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(counted);
  vi.spyOn(window, "open").mockImplementation(() => { counted(); return null; });
  Element.prototype.scrollIntoView = counted;
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText: async () => counted(), write: async () => counted() },
  });
  for (const way of ["error", "warn", "log"] as const) {
    const before = console[way].bind(console);
    vi.spyOn(console, way).mockImplementation((...said: unknown[]) => {
      // A refusal from the server carries a status. Anything else that is thrown is a fault of ours.
      const fault = said.find((one) => one instanceof Error && (one as { status?: number }).status === undefined &&
        one.constructor.name !== "ValidationError");
      if (fault) crashes.push(String(fault));
      before(...said);
    });
  }
  location.hash = "#agents";
  await import("../shell/main.js" as string);
  app = await import("../shell/state.js" as string);
  ui = await import("../shell/ui.js" as string);
  await waitFor(() => expect(q(".nav-rail")).not.toBeNull());
  start = { filters: structuredClone(app.s.filters), pane: app.s.pane };
}, 60_000);

afterAll(() => {
  app.s.closed = true;
});

async function everything(models: string[]) {
  session.capabilities.models = models;
  app.s.session.capabilities.models = models;
  const dead: string[] = [];
  const done = new Set<string>();
  let count = 0;
  for (const route of ROUTES) {
    const result = await pressAll(() => open(route), () => usable("#app"), route, done);
    dead.push(...result.dead);
    count += result.count;
  }
  const menu = async () => {
    await open("agents");
    fireEvent.click(q('[data-cmd="search"]')!);
    await waitFor(() => expect(q("#dialog[open] .matches button")).not.toBeNull());
    await settled();
  };
  const result = await pressAll(menu, () => usable("#dialog[open] .matches"), "command menu", done);
  return { dead: [...dead, ...result.dead], count: count + result.count };
}

it("every control does something without a model", async () => {
  const { dead, count } = await everything(["Local tools"]);
  expect(dead).toEqual([]);
  expect(crashes).toEqual([]);
  expect(count).toBeGreaterThan(300);
}, 600_000);

it("every control does something with a model", async () => {
  const { dead, count } = await everything(["Local tools", "Ollama · qwen"]);
  expect(dead).toEqual([]);
  expect(crashes).toEqual([]);
  expect(count).toBeGreaterThan(300);
}, 600_000);

it("has no billing page, language menu, old copies or cloud computer rows", async () => {
  for (const [route, gone] of [
    ["settings/billing", /Invoices|Billing/], ["settings/appearance", /Language/], ["settings/devices", /Old copies/],
    ["settings/run", /cloud/i], ["settings/workspace", /Billing|Plan/],
  ] as const) {
    await open(route);
    expect(q(".settings-page")!.textContent, route).not.toMatch(gone);
  }
  await open("settings/devices");
  expect(q(".settings-page")!.textContent).toContain("Pair a device" + "For this Mercury has to run on a server.");
  await waitFor(() => expect(q('[data-cmd="logs-clear"]')).not.toBeNull());
});
