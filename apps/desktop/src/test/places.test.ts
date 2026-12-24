/// <reference types="vite/client" />
// The places of the ledger (Canvas, Brain, Marketplace, Artifacts, pages), drawn by the real shell.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterAll, beforeAll, beforeEach, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

// Files of the repository outside this app, which the bundler does not serve.
const { readFileSync } = await vi.importActual<{ readFileSync(path: string, encoding: "utf8"): string }>("node:fs");
const repository = (path: string) => readFileSync(decodeURIComponent(new URL("../../../../" + path, import.meta.url).pathname), "utf8");
const ledger = repository("docs/rebuild/PARITY.md");
const listing = repository("crates/crew-core/data/apps.tsv");
const directory: { apps: { name: string; methods: unknown[] }[] } =
  JSON.parse(repository("crates/app-directory/data/apps.json"));

const style = (name: string) => repository("apps/desktop/src/shell/" + name);
const apps = listing.trim().split("\n").slice(1).map((line) => {
  const [name, category, status, position, icon, tint, description] = line.split("\t");
  const listed = status === "listed";
  return { name, category, status, sourcePosition: listed ? Number(position) : 0, icon, tint,
    description: listed ? description : "" };
});
const specialist = (name: string, group = "Operations") => ({
  name, group, face: "pen", title: name + " title", purpose: name + " purpose.", apps: ["Gmail"], task: "brief",
});
const catalog = {
  discoveryRules: {}, agents: [specialist("Meeting prep"), specialist("Company writer", "Making things")],
  teams: ["Sales", "Content", "Finance", "Support", "Hiring", "Investors"].map((name) => ({
    name: name + " team", purpose: name + " work.", apps: ["Gmail"], schedules: [],
    agents: [specialist(name + " lead"), specialist(name + " writer")],
  })),
  skills: { "Revenue report": "Organize revenue by source.", "x-post": "Write a concise social post." },
  apps,
  areas: ["Business", "Customers", "People", "Voice", "Playbooks", "Learnings"],
  kinds: ["Pages", "Images", "Video", "Audio", "Documents", "Text and code"],
  faces: ["orbit", "pen", "star", "search"],
};

const me = fixture.workspace.actor;
let connections: object[] = [];
const posted: [string, any][] = [];
let data: any;
const now = () => Date.now();

const record = (kind: string, id: string, more: object = {}) => ({
  kind, id, workspace: "studio", owner: me, scope: "private", version: 1,
  created: now() - 1000, updated: now() - 1000, ...more,
});
const job = (id: string, status: string, more: object = {}) =>
  record("job", id, { thread: "main", agent: "mercury", agentName: "Mercury", status, prompt: id + " prompt",
    result: "Done " + id, steps: [], attachments: [], citations: [], wait: "", model: "Local tools",
    location: "Local", permission: "Ask me first", started: now() - 500, ended: now(), ...more });
const knowledge = (id: string, area: string, slot: string, more: object = {}) =>
  record("knowledge", id, { title: id, text: id + " text", description: "", area, slot, state: "approved",
    source: "src", scope: "workspace", ...more });
const source = (id: string, more: object = {}) =>
  record("source", id, { title: id + " source", type: "Memory", enabled: true, original: "o", scope: "workspace", ...more });
const file = (id: string, type: string, more: object = {}) =>
  record("artifact", id, { name: id, type, text: "", size: 10, mime: "text/plain", ...more });

function answer(path: string, body?: any): unknown {
  if (body !== undefined) {
    posted.push([path.replace("w/studio/", ""), body]);
    if (path === "w/studio/action/settings") {
      Object.assign(data[body.group], body.values);
      data.revision += 1;
    }
    if (path === "w/studio/library-search") return ["report"];
    return path === "w/studio/action/team.hire" ? { room: { id: "r1" } } : {};
  }
  if (path === "catalog") return catalog;
  if (path === "actions?limit=8") return { entries: [{ kind: "send", destination: "ledger.example", agent: "Mercury", outcome: "done", at: now() - 90_000 }] };
  if (path === "models") return { status: "ready", enabled: true, available: [], missing: [], models: ["Local tools"] };
  if (path === "session") return fixture.session;
  if (path === "apps") return { apps: directory.apps.map((a) => ({ ...a, methods: [] })), onDeviceOnly: false };
  if (path === "connections") return { connections, pending: [], onDeviceOnly: false };
  if (path === "w/studio") return data;
  if (path === "w/studio/revision") return { workspace: data.revision, user: data.userRevision, listener: 1 };
  if (path === "w/studio/org") return { past: [] };
  if (path.startsWith("w/studio/item/")) return data.entries.find((e: any) => e.id === path.split("/").at(-1));
}

let refresh: (session?: boolean) => Promise<void>;
const minutely: (() => void)[] = [];
const q = <T extends HTMLElement = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const main = () => within(q("#app"));
const dialog = () => within(q("#dialog"));
// A command runs one turn after its click.
const click = (el: Element) => new Promise((resolve) => { fireEvent.click(el); setTimeout(resolve, 0); });
const press = (name: string | RegExp, scope = main()) => click(scope.getByRole("button", { name }));
const widget = (name: string) => q(`[data-widget="${name}"]`);
const text = (el: Element) => el.textContent!.replace(/\s+/g, " ").trim();

/** Puts these records in the workspace and opens the page. */
async function go(route: string, records: object[] = [], more: object = {}) {
  Object.assign(data, more, { revision: data.revision + 1 });
  data.entries = [...structuredClone(fixture.workspace.entries), ...records];
  if (location.hash === "#" + route) window.dispatchEvent(new HashChangeEvent("hashchange"));
  else {
    // The browser announces the change later, and that closes dialogs.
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
  // No polling: each test loads what it set up.
  const every = globalThis.setInterval;
  vi.stubGlobal("setInterval", (run: () => void, ms: number) => {
    if (ms === 60_000) minutely.push(run);
    return ms === 380 ? 0 : every(run, ms);
  });
  location.hash = "#canvas";
  await import("../shell/main.js");
  refresh = (await import("../shell/state.js")).refresh as never;
  await waitFor(() => screen.getByRole("navigation", { name: "Main" }));
}, 60_000);

beforeEach(async () => {
  vi.useRealTimers();
  posted.length = 0;
  connections = [];
  const box = q<HTMLDialogElement>("#dialog");
  box.open = false;
  box.replaceChildren();
  document.querySelector("#popover")?.remove();
  data = { ...structuredClone(fixture.workspace), revision: data.revision };
});
afterAll(() => vi.unstubAllGlobals());

// Apps

it("shows every app of the ledger in the marketplace with an honest state", { timeout: 60_000 }, async () => {
  const rows = [...ledger.matchAll(/^\| (App\d+) \|[^|]*\| (.+?) · (.+?) · (listed|coming)(?: · position (\d+))? \|/gm)]
    .map(([, id, name, category, status, position]) => ({ id, name, category, status, position: Number(position ?? 0) }));
  expect(rows).toHaveLength(apps.length);
  const ways = new Map(directory.apps.map((a) => [a.name, a]));
  await go("marketplace/apps");
  const cards = new Map([...document.querySelectorAll(".app-card")].map((c) => [c.querySelector("b")!.textContent, c]));
  for (const row of rows) {
    const card = cards.get(row.name)!;
    expect(card, row.id).toBeTruthy();
    expect(card.querySelector("small")!.textContent, row.id).toBe(row.category);
    expect(card.textContent!.includes("Not available yet"), row.id).toBe(row.status === "coming");
    // A listed app has a way in that the server offers; an announced one has none.
    expect(ways.get(row.name)?.methods.length ?? 0, row.id).toBeGreaterThanOrEqual(row.status === "listed" ? 1 : 0);
    expect(ways.has(row.name), row.id).toBe(row.status === "listed");
  }

  await go("brain/sources");
  await press(/Add a source/);
  const offered = [...document.querySelectorAll("#dialog section")].at(-1)!.querySelectorAll(".pick-row b");
  const listed = rows.filter((r) => r.status === "listed").sort((a, b) => a.position - b.position);
  expect([...offered].map((b) => b.textContent)).toEqual(listed.map((r) => r.name));
});

it("says for one app whether it works here, needs a sign-in or is not available yet", async () => {
  await go("marketplace/apps");
  const open = async (name: string) => {
    q<HTMLDialogElement>("#dialog").open = false;
    await click(q(`[data-cmd="app-detail"][data-key="${name}"]`));
    await waitFor(() => expect(q("#dialog-title").textContent).toBe(name));
    return q("#dialog");
  };
  expect(await open("Slack")).toHaveTextContent("Needs your sign-in or key.");
  expect(await open("Basecamp")).toHaveTextContent("Mercury cannot connect Basecamp yet.");
  expect(within(q("#dialog")).queryByRole("button", { name: "Connect" })).toBeNull();
  connections = [{ app: "Slack", status: "connected", blocked: false }];
  expect(await open("Slack")).toHaveTextContent("Slack is connected.");
  connections = [{ app: "Slack", status: "needs_sign_in", blocked: false }];
  expect(await open("Slack")).toHaveTextContent("Slack needs you to sign in again.");
});

// Canvas

it("opens Canvas with its title, layout controls, a greeting and zero counts", async () => {
  await go("canvas");
  expect(main().getByRole("heading", { level: 4, name: "Canvas" })).toBeInTheDocument();
  expect(main().getByText("Layout")).toBeInTheDocument();
  expect(main().getByRole("button", { name: /Overview/ })).toBeInTheDocument();
  expect(main().getByRole("button", { name: /Customize/ })).toBeInTheDocument();
  expect(q(".greetings h1")).toHaveTextContent(/^Good (morning|afternoon|evening), you\. Quiet so far\./);
  expect([...document.querySelectorAll(".counters button")].map(text))
    .toEqual(["0 need you", "0 working", "0 handled today"]);
});

it("adds, removes, moves, resizes and restores widgets and saves the layout for the member", async () => {
  await go("canvas");
  const saved = () => posted.filter(([path]) => path === "action/settings").at(-1)![1];
  const names = () => [...document.querySelectorAll("[data-widget]")].map((w) => (w as HTMLElement).dataset.widget);
  const start = names();
  await press(/Customize/);
  const settle = async (check: () => void) => waitFor(check);
  await press("Remove Brain");
  await settle(() => expect(names()).not.toContain("Brain"));
  expect(saved().group).toBe("member");
  await press("Brain", within(q(".customize")));
  await settle(() => expect(names()).toContain("Brain"));
  await press("Move later Needs you");
  await settle(() => expect(names().slice(0, 2)).toEqual(["Working now", "Needs you"]));
  await press("Widen Needs you");
  await settle(() => expect(saved().values.layout[1]).toEqual({ name: "Needs you", width: 6, height: 2 }));
  await press("Taller Needs you");
  await settle(() => expect(saved().values.layout[1].height).toBe(3));
  await press("Undo");
  await settle(() => expect(saved().values.layout[1].height).toBe(2));
  await press("Reset layout");
  await settle(() => expect(names()).toEqual([...start, "Ask"]));
  await press(/Done/);
});

it("adds widgets for sources, newest files and the record of actions", async () => {
  await go("canvas", [source("src"), file("report", "Documents"), file("older", "Documents", { updated: now() - 9000 })]);
  expect(widget("Sources")).toBeNull();
  await press(/Customize/);
  for (const name of ["Sources", "New files", "Record"]) {
    await press(name, within(q(".customize")));
    await waitFor(() => expect(widget(name)).not.toBeNull());
  }
  expect(widget("Sources")).toHaveTextContent("src source");
  expect([...widget("New files")!.querySelectorAll(".ticket strong")].map(text)).toEqual(["report", "older"]);
  await waitFor(() => expect(widget("Record")).toHaveTextContent("ledger.example · Mercury · done"));
  await press(/Done/);
  // Read again each minute, with the rows left on screen meanwhile.
  minutely.forEach((run) => run());
  expect(widget("Record")).toHaveTextContent("ledger.example · Mercury · done");
  await press(/Customize/);
  await press("Reset layout");
  await waitFor(() => expect(widget("Record")).toBeNull());
  await press(/Done/);
});

it("shows empty Needs you, Working now and Handled, then running work and receipts that open", async () => {
  await go("canvas");
  expect(widget("Needs you")).toHaveTextContent("Nothing needs you yet");
  expect(widget("Working now")).toHaveTextContent("Nobody is working right now");
  expect(widget("Working now").querySelector("svg")).toBeTruthy();
  expect(widget("Handled")).toHaveTextContent("Nothing handled yet");
  await go("canvas", [job("running", "running"), job("done", "completed")]);
  expect(widget("Working now")).toHaveTextContent("Mercury · Working");
  expect(widget("Working now")).toHaveTextContent("running prompt");
  await click(within(widget("Handled")).getByRole("button", { name: /done prompt/ }));
  await waitFor(() => expect(dialog().getByRole("heading", { name: "Run receipt" })).toBeInTheDocument());
  await click(within(widget("Working now")).getByRole("button", { name: /running prompt/ }));
  await waitFor(() => expect(location.hash).toBe("#agents/mercury/main"));
});

it("queues decisions, shows four with All on a narrow Canvas and lists them by agent", async () => {
  const waiting = [1, 2, 3, 4, 5].map((n) => job("ask" + n, "waiting", { wait: "approval" }));
  await go("canvas", waiting, { inbox: { ids: waiting.map((j) => j.id), version: 1, expires: 0, learned: false } });
  expect(within(widget("Needs you")).getAllByRole("button", { name: /ask\d prompt/ })).toHaveLength(5);
  expect(style("canvas.css")).toMatch(/@container \(max-width:580px\) \{\s*\.attention-tickets>\.ranked-row:nth-child\(n\+5\) \{display:none\}\s*\.all-needs \{display:inline-flex\}/);
  await press("All", within(widget("Needs you")));
  await press("By agent", dialog());
  expect(dialog().getByRole("heading", { name: /Mercury\s*5/ })).toBeInTheDocument();
});

it("offers the site, the daily briefing, the Brain count and the calendar from an empty Canvas", async () => {
  await go("canvas");
  expect(widget("Site health")).toHaveTextContent("No website yet");
  expect(widget("Site health")).toHaveTextContent(/response time, accessibility signals and the basics search engines/);
  // One small box: the empty state alone, or its words are cut off.
  expect(widget("Brain")).not.toHaveTextContent("things known");
  expect(widget("Brain")).toHaveTextContent("Nothing saved yet");
  expect(within(widget("Brain")).getByRole("button", { name: "Open" })).toBeInTheDocument();
  expect(widget("Schedules")).toHaveTextContent("Brief me every morning at 7 AM");
  await press("Add", within(widget("Schedules")));
  expect(dialog().getByLabelText("Name")).toHaveValue("Brief me every morning at 7 AM");
  expect(dialog().getByLabelText("Time")).toHaveValue("07:00");
  expect(within(widget("Today")).getByRole("button", { name: "Connect your calendar" })).toBeInTheDocument();
  await go("canvas", [knowledge("fact", "Business", "What we sell"), source("src")]);
  expect(widget("Brain")).toHaveTextContent("1things known");
  expect(widget("Brain")).toHaveTextContent("fact");
});

it("draws the day by agent with its hours, now, overlaps and links, and lists it as an agenda", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2027, 0, 5, 13, 0));
  const at = (h: number) => new Date(2027, 0, 5, h, 0).getTime();
  await go("canvas", [
    job("early", "completed", { started: at(6), created: at(6) }),
    job("noon", "completed", { started: at(12), created: at(12) }),
    job("same", "completed", { started: at(12), created: at(12) }),
    record("schedule", "hourly", { name: "Hourly sweep", agent: "mercury", enabled: true, next: at(21),
      occurrences: [at(14), at(21)] }),
  ]);
  const today = widget("Today");
  expect(within(today).getByRole("button", { name: /Day/ })).toBeInTheDocument();
  expect(today).toHaveTextContent("Team and calendar");
  expect(today).toHaveTextContent("Meetings");
  expect([...today.querySelectorAll(".times span")].map(text))
    .toEqual(["8 am", "9 am", "10 am", "11 am", "12 pm", "1 pm", "2 pm", "3 pm", "4 pm", "5 pm", "6 pm", "7 pm"]);
  expect(today.querySelector(".now")).toBeTruthy();
  expect(today.querySelector<HTMLElement>(".timeline-scale")!.style.getPropertyValue("--pos")).not.toBe("");
  expect(style("canvas.css")).toContain("var(--pos)");
  const blocks = [...today.querySelectorAll<HTMLElement>(".timeline-item")];
  expect(blocks).toHaveLength(5);
  expect(blocks[0].style.left).toBe("0.3%");
  expect(blocks.at(-1)!.style.left).toBe("86.1%");
  expect(blocks[1].style.top).not.toBe(blocks[2].style.top);
  expect(blocks.map((b) => b.dataset.cmd)).toEqual(["job", "job", "job", "schedule", "schedule"]);
  await click(within(today).getByRole("button", { name: /Day/ }));
  await click(screen.getByRole("menuitem", { name: "Agenda" }));
  await waitFor(() => expect(widget("Today").querySelector(".timeline")).toBeNull());
  expect(widget("Today").querySelectorAll('[data-scroll="agenda"] button')).toHaveLength(5);
  vi.setSystemTime(new Date(2027, 0, 9, 13, 0));
  await go("canvas");
  expect(widget("Today")).toHaveTextContent("Nothing on today’s list.");
  await click(within(widget("Today")).getByRole("button", { name: /Agenda/ }));
  await click(screen.getByRole("menuitem", { name: "Day" }));
});

// Brain

it("says on the card, the item and the source that another program wrote them", async () => {
  await go("brain/review", [
    source("src", { outside: "Tool B" }),
    knowledge("Refunds", "Business", "What we sell", { state: "pending", inferred: true, outside: "Tool B" }),
  ]);
  const said = "First written by Tool B, outside Mercury. Read all of it before you keep it.";
  expect(q(".review-card")).toHaveTextContent(said);
  await click(q('.review-card [data-cmd="knowledge"]'));
  expect(q("#dialog")).toHaveTextContent(said);
  await click(q('.review-card [data-cmd="source"]'));
  await waitFor(() => expect(q("#dialog")).toHaveTextContent("Original text"));
  expect(q("#dialog")).toHaveTextContent("First written by Tool B, outside Mercury.");
});

it("tells a new person in the guide about the steps setup really has", () => {
  const stages = [...style("first-run.js").matchAll(/^  \w+:\['([^']+)',\w+,/gm)].map((found) => found[1]);
  const guide = repository("docs/user.md");
  expect(stages).toContain("About you");
  for (const title of stages.filter((title) => title !== "What that model learned")) expect(guide).toContain("**" + title + ".**");
  expect(guide).toContain("Settings, Models and keys");
});

const brain = [
  source("src"),
  knowledge("Widgets", "Business", "What we sell"),
  knowledge("Acme", "Customers", "Accounts", { description: "Gold", text: "$12,000" }),
  knowledge("Ada", "People", "Customers", { description: "Buyer" }),
  knowledge("Grace", "People", "Team"),
  knowledge("Guess", "Voice", "How we sound", { state: "pending", inferred: true }),
];

it("draws the Brain overview from sources through areas to agents, with counts", async () => {
  await go("brain", brain);
  expect(main().getByRole("button", { name: /Ask the Brain/ })).toBeInTheDocument();
  expect(main().getByRole("heading", { level: 1, name: "Studio’s Brain" })).toBeInTheDocument();
  expect(q(".brain-overview")).toHaveTextContent("4 things from 2 sources");
  expect([...document.querySelectorAll(".map-title")].map((t) => text(t).replace(/All .*|\d+$/, "")))
    .toEqual(["Sources", "What it knows", "Agents"]);
  expect([...document.querySelectorAll(".map-area")].map(text)).toContain("People2");
  expect(main().getByRole("button", { name: /Connect another AI/ })).toBeInTheDocument();
  expect(q(".map-lines path")).toBeTruthy();
  await press(/1 thing to review|Review$/);
  await waitFor(() => expect(location.hash).toBe("#brain/review"));
  await go("brain", brain);
  await click(q('.brain-overview [data-cmd="source-picker"]'));
  expect(q("#dialog-title").textContent).toBe("Add a source");
});

it("shows each Brain area with its sections, saved items and who read them", async () => {
  const slots: Record<string, string[]> = {
    business: ["What we sell", "Why customers choose us"],
    customers: ["Accounts", "Who we target", "Who we compete with"],
    voice: ["How we sound", "Preferences and things to avoid"],
    playbooks: ["How to do the work", "What good work looks like"],
    learnings: ["What we have learned", "What we have decided"],
  };
  const writer = record("agent", "writer", { ...structuredClone(fixture.workspace.entries[0]), id: "writer",
    name: "Writer", lead: false });
  for (const [area, titles] of Object.entries(slots)) {
    await go("brain/" + area, [writer]);
    expect([...document.querySelectorAll(".brain-slot h3")].map(text)).toEqual(titles);
    // Without a model there is nothing to draft with, so there are no such buttons.
    expect(main().queryByRole("button", { name: /with Mercury/ })).toBeNull();
    expect(q(".area-content aside")).toHaveTextContent("Saved here");
    expect(q(".area-users")).toHaveTextContent("No run has read anything from here yet.");
    await click(main().getAllByRole("button", { name: "Add it" })[0]);
    expect(dialog().getByRole("heading", { name: "Add knowledge" })).toBeInTheDocument();
    expect(q("#dialog").className).toContain("side-sheet");
    expect(q("#dialog .knowledge-context").textContent).toBeTruthy();
  }
  await go("brain/customers");
  expect([...document.querySelectorAll(".accounts small")].map(text)).toEqual(["Company", "Plan", "A year"]);
  await go("brain/customers", brain);
  expect(q(".accounts")).toHaveTextContent("AcmeGold$12,000");
  await go("brain/learnings", [source("src"), knowledge("Ship weekly", "Learnings", "What we have decided",
    { updated: new Date(2026, 4, 3).getTime() })]);
  expect(q(".area-content aside")).toHaveTextContent(/Ship weekly.*May 3/);
});

it("searches the people directory and filters it by relationship", async () => {
  await go("brain/people");
  expect(q(".brain-directory")).toHaveTextContent("No one here yet. Add people in Sources › Company profile.");
  await go("brain/people", brain);
  const chips = within(main().getByRole("group", { name: "Relationship" }));
  expect(chips.getAllByRole("button").map((b) => b.textContent!.replace(/\s*\d+$/, "")))
    .toEqual(["Everyone", "Team", "Customers", "Prospects", "Partners", "Investors", "Vendors"]);
  const shown = () => [...document.querySelectorAll(".knowledge-line span.clip")].map(text).sort();
  expect(shown()).toEqual(["Ada", "Grace"]);
  await press(/^Customers/, chips);
  await waitFor(() => expect(shown()).toEqual(["Ada"]));
  await press(/^Everyone/, within(main().getByRole("group", { name: "Relationship" })));
  await waitFor(() => expect(shown()).toEqual(["Ada", "Grace"]));
  fireEvent.input(main().getByRole("searchbox"), { target: { value: "buyer" } });
  await waitFor(() => expect(shown()).toEqual(["Ada"]));
  fireEvent.input(main().getByRole("searchbox"), { target: { value: "" } });
});

it("lists what the Brain learns from and offers a source", async () => {
  await go("brain/sources", [source("src")]);
  for (const name of [/Folders on this computer/, /Company profile/, /All documents/, /Your notes/, /Add a source/])
    expect(main().getAllByRole("button", { name }).length).toBeGreaterThan(0);
  expect(main().getByRole("button", { name: /Folders on this computer/ })).toHaveTextContent("Not synced");
  await press(/Add a source/);
  expect(dialog().getByRole("button", { name: "Close" })).toBeInTheDocument();
  expect(dialog().getByRole("searchbox")).toHaveFocus();
  for (const name of [/Files and notes/, /Import from ChatGPT or Claude/, /Website/])
    expect(dialog().getByRole("button", { name })).toBeInTheDocument();
  expect(dialog().getAllByRole("button", { name: /Connect$/ }).length).toBe(83);
  expect(style("brain.css")).toContain(".source-choices section>div {display:grid;grid-template-columns:repeat(2,");
  fireEvent.input(dialog().getByRole("searchbox"), { target: { value: "hubspot" } });
  expect(q('#dialog [role="status"]')).toHaveTextContent("1 result");
});

it("adds a memory, a web page, documents and images from one drawer with their limits", async () => {
  await go("brain");
  const open = async () => {
    await click(q('[data-cmd="source-picker"]'));
    await press(/Files and notes/, dialog());
  };
  await open();
  const submit = () => q<HTMLButtonElement>('#dialog [type="submit"]');
  expect(dialog().getByLabelText("What should Mercury know?")).toHaveAttribute("placeholder");
  expect(dialog().getByText("Title and description")).toBeInTheDocument();
  expect(dialog().getByLabelText("Who can use this?")).toHaveValue("workspace");
  expect(submit()).toBeDisabled();
  expect(submit()).toHaveTextContent("Add memory");
  expect(dialog().getByRole("button", { name: "Cancel" })).toBeInTheDocument();
  expect(dialog().getByRole("button", { name: "Close" })).toBeInTheDocument();
  fireEvent.input(dialog().getByLabelText("What should Mercury know?"), { target: { value: "We ship on Friday." } });
  expect(submit()).toBeEnabled();

  await press("Webpage", dialog());
  expect(submit()).toBeDisabled();
  expect(submit()).toHaveTextContent("Add webpage");
  await press("The whole site", dialog());
  expect(submit()).toHaveTextContent("Add website");
  await press("Just this page", dialog());
  expect(dialog().getByRole("button", { name: "Just this page" })).toHaveAttribute("aria-pressed", "true");
  expect(dialog().getByRole("button", { name: "The whole site" })).toBeInTheDocument();
  expect(dialog().getByText("Keep it up to date")).toBeInTheDocument();

  await press("Document", dialog());
  expect(q('#dialog [data-type="Document"]')).toHaveTextContent(
    "PDF, DOCX, XLSX, PPTX, CSV, TSV, MD, TXT, JSON, YAML, HTML, Pages · up to 50 MB each");
  expect(dialog().getByRole("button", { name: "Browse files" })).toBeInTheDocument();
  const drop = (name: string, size: number) => {
    const file = new File(["x"], name);
    Object.defineProperty(file, "size", { value: size });
    const zone = document.querySelector<HTMLElement>("#dialog fieldset:not([disabled]) .add-drop")!;
    fireEvent.drop(zone, { dataTransfer: { files: [file], getData: () => "" } });
    fireEvent.submit(submit().closest("form")!);
  };
  drop("big.pdf", 50_000_001);
  await waitFor(() => expect(q("#dialog .form-error")).toHaveTextContent("Check the size of big.pdf."));

  await press("Image", dialog());
  expect(q('#dialog [data-type="Image"]')).toHaveTextContent("PNG, JPEG, GIF, WebP · up to 3.75 MB each");
  expect(submit()).toHaveTextContent("Add image");
  drop("big.png", 3_750_001);
  await waitFor(() => expect(q("#dialog .form-error")).toHaveTextContent("Check the size of big.png."));
  expect(posted).toEqual([]);
});

it("imports pasted memories from another assistant and shows progress that can be resumed", async () => {
  await go("brain/review", [record("import", "i1", { status: "paused", processed: 2, total: 5, added: 1,
    skipped: 1, error: "" })]);
  expect(q(".import-notice")).toHaveTextContent("2 of 5 · 1 new · 1 skipped");
  await press("Resume");
  await waitFor(() => expect(posted[0]).toEqual(["action/import.control", { id: "i1", operation: "resume" }]));
  await go("brain/sources");
  await press(/Add a source/);
  await press(/Import from ChatGPT or Claude/, dialog());
  expect(dialog().getByRole("button", { name: /Copy prompt/ })).toBeInTheDocument();
  posted.length = 0;
  fireEvent.input(dialog().getByLabelText("One memory per line"), { target: { value: "- Likes tea\n2) Short mails" } });
  expect(q("#dialog [data-count]")).toHaveTextContent("2 memories");
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted[0]?.[0]).toBe("action/import.begin"));
  expect(posted[0][1].memories).toEqual(["Likes tea", "Short mails"]);
});

it("holds inferred knowledge for review with Keep it, Not right and Edit, and says when all is caught up", async () => {
  await go("brain/review");
  expect(q(".brain-upkeep")).toHaveTextContent("All caught up.");
  await go("brain/review", [...brain, source("scan", { type: "File", notice: "No text could be read." }),
    knowledge("Unreadable", "Business", "", { state: "pending", source: "scan", text: "" })]);
  const card = (title: string) => within(main().getByRole("button", { name: title }).closest("article")!);
  expect(card("Unreadable").getByText("No text could be read.")).toBeInTheDocument();
  expect(card("Unreadable").getByRole("button", { name: "Keep it" })).toBeDisabled();
  expect(card("Guess").getByRole("button", { name: /Edit/ })).toBeInTheDocument();
  await press("Keep it", card("Guess"));
  await waitFor(() => expect(posted[0]).toEqual(["action/brain.review",
    { id: "Guess", version: 1, decision: "approved" }]));
  await press("Not right", card("Guess"));
  await waitFor(() => expect(posted[1][1].decision).toBe("rejected"));
  await go("brain/voice", brain);
  expect(main().queryByText("Guess text")).toBeNull();
});

it("shows the org chart with search, reporting lines, the chain and the room filter", async () => {
  const member = (address: string, name: string, manager: string | null) =>
    ({ address, name, manager, role: "member", title: "" });
  await go("brain/org", [record("room", "r1", { name: "Launch", agents: [], members: [], owner: "bo@x" })], {
    members: [...fixture.workspace.members, member("ann@x", "Ann", me), member("bo@x", "Bo", "ann@x")],
  });
  const card = (name: string) => main().getByRole("button", { name: new RegExp("^\\w " + name) }).closest("article")!;
  expect(card("Bo").closest("ul")!.parentElement!.closest("li")!.querySelector("article")).toBe(card("Ann"));
  expect(main().getByRole("slider")).toBeDisabled();
  await press(/^B Bo/);
  await waitFor(() => expect(q(".org-chain")).toHaveTextContent("you › Ann › Bo"));
  fireEvent.input(main().getByLabelText("Rooms"), { target: { value: "r1" } });
  await waitFor(() => expect(card("Ann")).toHaveClass("dim"));
  expect(card("Bo")).not.toHaveClass("dim");
  fireEvent.input(main().getByLabelText("Rooms"), { target: { value: "" } });
  fireEvent.input(main().getByRole("searchbox"), { target: { value: "ann" } });
  await waitFor(() => expect(card("Bo")).toHaveClass("dim"));
  fireEvent.input(main().getByRole("searchbox"), { target: { value: "" } });
});

it("moves an agent in the org chart without changing its owner", async () => {
  const members = [...fixture.workspace.members, { address: "ann@x", name: "Ann", manager: me, role: "member", title: "" }];
  await go("brain/org", [], { members });
  await click(main().getByRole("button", { name: /Move Mercury to someone else/ }));
  expect(q("#dialog")).toHaveTextContent("Ownership and permissions stay the same.");
  fireEvent.change(dialog().getByLabelText("Reports to"), { target: { value: "ann@x" } });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted[0]).toEqual(["action/agent.change",
    { id: "mercury", version: 1, changes: { reports: "ann@x" } }]));
});

// Artifacts

const files = [
  file("report", "Documents", { updated: now() }),
  file("notes", "Text and code", { maker: "mercury", agent: "mercury", text: "hello" }),
  file("scratch", "Text and code", { working: true }),
  file("plan", "Pages", { text: "# Plan\n```chart\nA | 2\n```\n```diagram\nA -> B\n```\n```dashboard\n```" }),
  file("deck", "Pages", { text: "#!slides\n# One\n---\n# Two" }),
];
const names = () => [...document.querySelectorAll(".file-tile .file-meta b")].map(text);

it("filters Artifacts by type, kind and maker, and switches between a blank Grid and List", async () => {
  await go("artifacts");
  expect(q(".file-contents")).toHaveTextContent("Nothing here yet");
  expect([...document.querySelectorAll(".library-nav button")].slice(0, 7).map(text))
    .toEqual(["All files", "Pages", "Images", "Video", "Audio", "Documents", "Text and code"]);
  expect(q(".library-nav")).toHaveTextContent("Made by");
  expect(main().getByRole("button", { name: "More" })).toHaveAttribute("aria-haspopup", "menu");
  for (const view of ["Grid", "List"]) expect(main().getByRole("button", { name: view })).toBeInTheDocument();

  await go("artifacts", files);
  expect(names()[0]).toBe("report");
  expect(names()).not.toContain("scratch");
  await press(/^Kind/);
  expect(screen.getAllByRole("menuitem").map(text))
    .toEqual(["All", "Pages", "Images", "Video", "Audio", "Documents", "Text and code"]);
  expect(screen.getByRole("menuitem", { name: "All" }).querySelector("svg")).toBeTruthy();
  await click(screen.getByRole("menuitem", { name: "Documents" }));
  await waitFor(() => expect(names()).toEqual(["report"]));
  await press(/^Kind/);
  await click(screen.getByRole("menuitem", { name: "All" }));
  await press(/^Made by/);
  expect(screen.getAllByRole("menuitem").map(text))
    .toEqual(["Anyone", "Me", "Any agent", "Mercury"]);
  await click(screen.getByRole("menuitem", { name: "Any agent" }));
  await waitFor(() => expect(names()).toEqual(["notes"]));
  await press(/^Made by/);
  await click(screen.getByRole("menuitem", { name: "Anyone" }));

  await waitFor(() => expect(names().length).toBe(4));
  await press("List");
  await waitFor(() => expect(q(".file-results")).toHaveClass("list"));
  await press("Grid");
  await waitFor(() => expect(q(".file-results")).toHaveClass("grid"));
  await press("More");
  await click(screen.getByRole("menuitem", { name: "Show working files" }));
  await waitFor(() => expect(names()).toContain("scratch"));
  await press("More");
  await click(screen.getByRole("menuitem", { name: "Search files" }));
  fireEvent.input(main().getByRole("searchbox"), { target: { value: "rep" } });
  await waitFor(() => expect(names()).toEqual(["report"]));
  await press("Close search");
  await go("artifacts", [...files, job("made", "completed"), file("fromChat", "Documents",
    { maker: "mercury", agent: "mercury", job: "made", updated: now() + 1000 })]);
  expect(names()[0]).toBe("fromChat");
  await press("From Mercury");
  await waitFor(() => expect(location.hash).toBe("#agents/mercury/main"));
});

it("previews a file with its author, neighbors, download and delete, and uploads more", async () => {
  await go("artifacts", files);
  await click(q('[data-cmd="preview"][data-key="notes"]'));
  await waitFor(() => expect(q("#dialog-title").textContent).toBe("notes"));
  expect(q("#dialog")).toHaveTextContent("Mercury");
  expect(q("#dialog pre")).toHaveTextContent("hello");
  expect(dialog().getByRole("link", { name: /Download/ })).toHaveAttribute("download");
  expect(dialog().getByRole("button", { name: "Delete file" })).toBeInTheDocument();
  expect(q("#dialog")).toHaveTextContent(/\d of 4/);
  const step = dialog().getByRole("button", { name: /Previous file/ });
  await click(step);
  await waitFor(() => expect(q("#dialog-title").textContent).not.toBe("notes"));
  await click(dialog().getByRole("button", { name: "Next file" }));
  await waitFor(() => expect(q("#dialog-title").textContent).toBe("notes"));
  fireEvent.keyDown(q("#dialog .preview-frame"), { key: "ArrowLeft" });
  await waitFor(() => expect(q("#dialog-title").textContent).not.toBe("notes"));
  fireEvent.keyDown(q("#dialog .preview-frame"), { key: "ArrowRight" });
  await waitFor(() => expect(q("#dialog-title").textContent).toBe("notes"));
  await go("artifacts", [file("shared", "Text and code", { room: "r1", owner: "other@x", scope: "room" })]);
  q<HTMLDialogElement>("#dialog").open = false;
  await click(q('[data-cmd="preview"][data-key="shared"]'));
  await waitFor(() => expect(q("#dialog")).toHaveTextContent("Read-only"));
  expect(dialog().queryByRole("button", { name: "Delete file" })).toBeNull();
  await press("Close", dialog());
  await press("More");
  await click(screen.getByRole("menuitem", { name: "Upload files…" }));
  expect(dialog().getByLabelText("Files")).toHaveAttribute("multiple");
});

it("offers a page its editor, history, sharing, exports and page chat", async () => {
  await go("artifacts", files);
  await click(q('[data-cmd="preview"][data-key="plan"]'));
  await waitFor(() => expect(q("#dialog-title").textContent).toBe("plan"));
  for (const name of ["Edit", "Earlier versions", "Page chat"])
    expect(dialog().getByRole("button", { name: new RegExp(name) })).toBeInTheDocument();
  await press(/Just me/, dialog());
  expect(screen.getByRole("menuitem", { name: /Everyone in the workspace/ })).toBeInTheDocument();
  await press(/Export/, dialog());
  const formats = [...document.querySelectorAll<HTMLAnchorElement>("#popover a")];
  expect(formats.map(text)).toEqual(["Markdown", "Plain text", "PDF", "Word"]);
  expect(q(".preview-frame .page-chart")).toHaveTextContent("A 2");
  expect(q(".preview-frame .page-diagram")).toHaveTextContent(/A\s*B/);
  expect(q(".preview-frame .page-dashboard")).toHaveTextContent("Needs you");
  q<HTMLDialogElement>("#dialog").open = false;
  await click(q('[data-cmd="preview"][data-key="deck"]'));
  await waitFor(() => expect(q("#dialog-title").textContent).toBe("deck"));
  expect(q(".slides footer span")).toHaveTextContent("1 / 2");
  await click(dialog().getByRole("button", { name: "Next slide" }));
  expect(q(".slides footer span")).toHaveTextContent("2 / 2");
});

// Marketplace

it("browses the marketplace in cards with search, sections and agents already hired", async () => {
  const hired = record("agent", "writer", { ...structuredClone(fixture.workspace.entries[0]), id: "writer",
    name: "Company writer", template: "Company writer", lead: false });
  await go("marketplace", [hired]);
  expect(q(".market-grid")).toBeTruthy();
  expect(q(".market-scroll").dataset.scroll).toBe("market-browse");
  expect(style("marketplace.css")).toContain(".market-grid {display:grid;grid-template-columns:repeat(3,");
  expect(main().getByRole("button", { name: /Open Company writer/ })).toBeInTheDocument();
  expect(main().getByRole("button", { name: /Add agent/ })).toBeInTheDocument();
  fireEvent.input(main().getByRole("searchbox"), { target: { value: "meeting prep" } });
  await waitFor(() => expect(main().queryByText("Company writer purpose.")).toBeNull());
  fireEvent.input(main().getByRole("searchbox"), { target: { value: "zzzz" } });
  await waitFor(() => expect(q(".market-body")).toHaveTextContent("No results"));
  await press("Clear filters");
  await waitFor(() => expect(main().getByText("Company writer purpose.")).toBeInTheDocument());
  await press("Add agent");
  await waitFor(() => expect(posted[0]).toEqual(["action/catalog.hire", { template: "Meeting prep" }]));
});

it("shows three ready teams at a time with arrows, faces, app marks and counts", async () => {
  await go("marketplace");
  const cards = () => [...document.querySelectorAll<HTMLElement>(".ready-team")];
  expect(cards().map((c) => c.querySelector("h3")!.textContent)).toEqual(["Sales team", "Content team", "Finance team"]);
  expect(main().getByRole("button", { name: "All 6" })).toBeInTheDocument();
  expect(cards()[0].querySelectorAll(".team-faces svg").length).toBeGreaterThanOrEqual(2);
  expect(cards()[0].querySelector('[aria-label="Gmail"]')).toBeTruthy();
  expect(cards()[0]).toHaveTextContent("2 agents");
  expect(within(cards()[0]).getByRole("button", { name: /Build with Mercury/ })).toBeInTheDocument();
  expect(within(cards()[0]).getByRole("button", { name: "See the team" })).toBeInTheDocument();
  expect(main().getByRole("button", { name: "Previous teams" })).toBeDisabled();
  await press("Next teams");
  await waitFor(() => expect(cards()[0]).toHaveTextContent("Support team"));
  await press("Previous teams");
});

it("builds from your chats or your own words, and hires nothing before the confirmation", async () => {
  await go("marketplace");
  expect(main().getByRole("button", { name: /Find my agents/ })).toBeInTheDocument();
  await press(/Build a team with Mercury/);
  fireEvent.input(dialog().getByLabelText("Team name"), { target: { value: "Desk" } });
  fireEvent.input(dialog().getByLabelText("What does the team do?"), { target: { value: "Answer" } });
  await press(/Build an agent/);
  expect(dialog().getByLabelText("Describe the job")).toBeInTheDocument();
  expect(posted).toEqual([]);
  q<HTMLDialogElement>("#dialog").open = false;
  await press("Build with Mercury", within(q(".ready-team")));
  await waitFor(() => expect(posted[0]?.[0]).toBe("action/job.send"));
  expect(posted[0][1].prompt).toBe("/team Sales team");
  await waitFor(() => expect(location.hash).toBe("#agents/mercury"));
  expect(posted).toHaveLength(1);
});

it("lists your agents by Mine, Workspace and Archived, with restore and share", async () => {
  const agent = (id: string, more: object) => record("agent", id,
    { ...structuredClone(fixture.workspace.entries[0]), id, name: id, lead: false, ...more });
  await go("marketplace/yours", [agent("Mine", {}), agent("Ours", { scope: "workspace" }),
    agent("Theirs", { scope: "workspace", owner: "bo@x" }), agent("Old", { archived: true })]);
  const shown = () => [...document.querySelectorAll(".yours-card b")].map(text).sort();
  const pick = (value: string) => fireEvent.input(main().getByLabelText("Filter"), { target: { value } });
  pick("Mine");
  await waitFor(() => expect(shown()).toEqual(["Mercury", "Mine", "Ours"]));
  pick("Workspace");
  await waitFor(() => expect(shown()).toEqual(["Ours", "Theirs"]));
  await press(/Ours/);
  expect(dialog().getByRole("button", { name: "Share a copy" })).toBeInTheDocument();
  q<HTMLDialogElement>("#dialog").open = false;
  pick("Archived");
  await waitFor(() => expect(shown()).toEqual(["Old"]));
  await press(/Restore/);
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted[0]).toEqual(["action/agent.archive",
    { id: "Old", version: 1, archived: false }]));
});

it("switches built-in skills and writes, imports, edits, removes and assigns skills", async () => {
  await go("marketplace/skills", [record("skill", "mine", { name: "House style", instructions: "Be brief." }),
    record("activation", "a1", { key: "mine", enabled: true, scope: "workspace" })]);
  expect(q(".market-body")).toHaveTextContent("1 on · limit 25");
  for (const name of [/New skill/, /Import/]) expect(main().getAllByRole("button", { name }).length).toBeGreaterThan(0);
  await click(main().getByRole("switch", { name: "Revenue report" }));
  await waitFor(() => expect(posted[0]).toEqual(["action/skill.set",
    { key: "Revenue report", enabled: true, previous: false }]));
  await press(/House style/);
  for (const name of ["Edit", "Remove", "Earlier versions"])
    expect(dialog().getByRole("button", { name })).toBeInTheDocument();
  expect(dialog().getByRole("switch", { name: "House style for Mercury" })).toBeEnabled();
});

it("orders decisions by keyboard, resets the order and explains the ranking", async () => {
  const waiting = [1, 2].map((n) => job("ask" + n, "waiting", { wait: "approval" }));
  await go("canvas", waiting, { inbox: { ids: ["ask1", "ask2"], version: 3, expires: now() + 1000, learned: true } });
  fireEvent.keyDown(q('[data-priority="ask1"] button'), { key: "ArrowDown", altKey: true });
  await waitFor(() => expect(posted[0]).toEqual(["action/attention.move",
    { id: "ask1", position: 1, version: 3, previous: ["ask1", "ask2"] }]));
  await click(q('[data-cmd="attention-menu"]'));
  await click(screen.getByRole("menuitem", { name: /Change order/ }));
  await press("Reset order and preferences", dialog());
  await waitFor(() => expect(posted.at(-1)).toEqual(["action/attention.reset", { version: 3 }]));
});

const todo = (id: string, more: object = {}) => record("todo", id, { title: id, text: "", type: "todo",
  state: "open", available: true, agent: "mercury", due: "", zone: "UTC", ...more });

it("offers every to-do choice, Clear all, Check now and the handled and deferred lists", async () => {
  const records = [job("finished", "completed"), todo("Call Ada"), todo("Promise", { type: "mine", note: "fact" }),
    todo("Later", { state: "snoozed", wake: now() + 1000 })];
  await go("canvas", records, { inbox: { ids: ["Call Ada", "Promise"], version: 1, expires: 0, learned: false } });
  expect(widget("Needs you")).toHaveTextContent("A promise is past due");
  await click(q('[data-cmd="task-options"]'));
  expect(screen.getAllByRole("menuitem").map(text)).toEqual(["Mark done", "Remind me tomorrow", "Next week",
    "Dismiss", "Delegate with instructions", "Pin to the top", "Edit to-do", "Open in chat"]);
  await click(screen.getByRole("menuitem", { name: "Next week" }));
  await waitFor(() => expect(posted[0]?.[1]).toMatchObject({ id: "Call Ada", choice: "week" }));
  const menu = async (name: RegExp) => {
    q<HTMLDialogElement>("#dialog").open = false;
    await click(q('[data-cmd="attention-menu"]'));
    await click(screen.getByRole("menuitem", { name }));
  };
  await menu(/Clear all/);
  expect(q("#dialog")).toHaveTextContent("Dismiss these 1 to-dos?");
  expect(q("#dialog")).toHaveTextContent("Promises, questions, drafts and approvals stay in Needs you.");
  posted.length = 0;
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted[0]).toEqual(["action/todo.clear", { items: [{ id: "Call Ada", version: 1 }] }]));
  await menu(/How it ranks/);
  expect(q("#dialog")).toHaveTextContent("Recent direct requests come first.");
  await press(/Filtered, snoozed and handled/, dialog());
  expect(q("#dialog .attention-list")).toHaveTextContent("Later");
  await press("Restore", dialog());
  await waitFor(() => expect(posted.at(-1)![1]).toMatchObject({ id: "Later", choice: "restore" }));
  await press("Handled", dialog());
  expect(q("#dialog .attention-list")).toHaveTextContent("Most recent runs");
  await menu(/Check now/);
  await waitFor(() => expect(q("#alerts")).toHaveTextContent("Updated from this workspace."));
});

it("shows an out-of-date note with old and new values, source, dates and the choice", async () => {
  await go("canvas", [source("src"), knowledge("Note", "Learnings", ""), knowledge("Cedar", "Customers", "Accounts"),
    record("noteCheck", "check", { note: "Note", account: "Cedar", field: "Discount", previous: "15%",
      current: "10%", sentence: "Cedar gets 15% off.", corrected: "Cedar gets 10% off." })],
    { inbox: { ids: ["check"], version: 1, expires: 0, learned: false } });
  await press(/Out-of-date note/, within(widget("Needs you")));
  for (const value of ["Cedar · Discount", "15%", "10%", "Account source", "src source", "Cedar gets 10% off."])
    expect(q("#dialog")).toHaveTextContent(value);
  expect(dialog().getByRole("button", { name: "Discard" })).toBeInTheDocument();
  await press("Update the note", dialog());
  await waitFor(() => expect(posted[0]).toEqual(["action/note.decide", { id: "check", choice: "update" }]));
});

it("shows a website read with its progress, excluded pages and controls", async () => {
  const site = (status: string, more: object = {}) => record("website", "site", { title: "Docs",
    url: "https://docs.example", status, cadence: "Daily", passId: "p", due: 0, checked: now(), error: "",
    scope: "private", addresses: ["https://docs.example/", "https://docs.example/gone"],
    excluded: ["https://docs.example/gone"], todo: [], capped: true,
    report: [{ url: "https://docs.example/", outcome: "Added", detail: "A warning", checked: now() }], ...more });
  const controls = () => [...document.querySelectorAll(".site-actions button")].map(text);
  Object.assign(fixture.session.capabilities, { anySite: true });
  await refresh(true);
  await go("brain/website/site", [site("reading")], {});
  expect(q(".site-reader")).toHaveTextContent("1 of 2 checked");
  for (const value of ["Removed", "A warning", "partial result"]) expect(q(".site-reader")).toHaveTextContent(value);
  expect(controls()).toEqual(["Pause", "Cancel read", "Disconnect"]);
  await go("brain/website/site", [site("paused")]);
  expect(controls()).toEqual(["Resume", "Cancel read", "Disconnect"]);
  await go("brain/website/site", [site("completed")]);
  expect(controls()).toEqual(["Check now", "Change frequency", "Disconnect"]);
  await press("Check now");
  await waitFor(() => expect(posted[0]?.[1]).toMatchObject({ id: "site", operation: "refresh" }));
  await press("Change frequency");
  expect(dialog().getByLabelText("Check for changes")).toBeInTheDocument();
  delete (fixture.session.capabilities as { anySite?: boolean }).anySite;
  await refresh(true);
});

const folder = (more: object = {}) => record("folder", "f1", { name: "Handouts", paused: false, status: "Sync complete",
  checked: now(), changes: 1, manifest: {}, skipped: { "old.doc": "Old Office format" }, omitted: 2, ...more });

it("lists folders with their state and offers the folder menu and file-change runs", async () => {
  const capabilities = fixture.session.capabilities as { folders: string[] };
  capabilities.folders = ["Handouts", "Pictures"];
  try {
    await refresh(true);
    await go("brain/folders", [folder(), record("schedule", "s1", { name: "Refresh", agent: "mercury",
      enabled: true, prompt: "/search x", room: "", next: now() })]);
    expect(main().getByRole("button", { name: /Connect folder/ })).toBeInTheDocument();
    expect(q(".folder-hub")).toHaveTextContent(/Handouts.*0 files.*Sync complete/);
    await go("brain/folder/f1", [folder(), record("schedule", "s1", { name: "Refresh", agent: "mercury",
      enabled: true, prompt: "/search x", room: "", next: now() })]);
    expect(q(".folder-hub")).toHaveTextContent("View reasons · 3 skipped");
    await press("Folder menu");
    expect(screen.getAllByRole("menuitem").map(text))
      .toEqual(["Sync now", "Choose files…", "On file changes…", "Pause", "Disconnect"]);
    await click(screen.getByRole("menuitem", { name: "Pause" }));
    await waitFor(() => expect(posted[0]).toEqual(["action/folder.control", { id: "f1", version: 1, mode: "pause" }]));
    await press("Choose schedule");
    fireEvent.change(dialog().getByLabelText("Choose an active schedule"), { target: { value: "s1" } });
    expect(q("#dialog")).toHaveTextContent("at most once a minute");
    fireEvent.submit(q("#dialog form"));
    await waitFor(() => expect(posted.at(-1)![0]).toBe("action/folder.trigger"));
    await go("brain/folders", [folder({ name: "Missing" })]);
    expect(q(".folder-hub")).toHaveTextContent("Needs attention");
  } finally {
    capabilities.folders = [];
    await refresh(true);
  }
});

it("names the agent that edited a page and undoes the edit after a yes", async () => {
  await go("artifacts", [file("board", "Pages", { text: "# B", version: 3,
    lastEdit: { agent: "mercury", job: "j", revision: 2 } })]);
  await click(q('[data-cmd="preview"][data-key="board"]'));
  await waitFor(() => expect(q("#dialog")).toHaveTextContent("Edited by Mercury"));
  expect(dialog().getByRole("button", { name: "Earlier versions" })).toBeInTheDocument();
  await press("Undo", dialog());
  expect(posted).toEqual([]);
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted[0]).toEqual(["action/restore", { id: "board", version: 3, revision: 2 }]));
});

it("walks a team hire through roles, tools, place and a last look before hiring", async () => {
  await go("marketplace/teams");
  await press("See the team", within(q(".ready-team")));
  expect(q("#dialog")).toHaveTextContent("Who’s on it");
  q<HTMLDialogElement>("#dialog").open = false;
  await go("agents/mercury", [job("plan", "completed", { teamProposal: "Sales team" })]);
  await press("Hire team");
  const next = () => fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(q("#dialog-title").textContent).toBe("Who fills each role"));
  fireEvent.change(dialog().getByLabelText("Fill role"), { target: { value: "skip" } });
  next();
  await waitFor(() => expect(q("#dialog-title").textContent).toBe("What your team may do"));
  next();
  await waitFor(() => expect(q("#dialog-title").textContent).toBe("Where it works"));
  expect(q("#dialog")).toHaveTextContent("This computer");
  next();
  await waitFor(() => expect(q("#dialog-title").textContent).toBe("One last look"));
  expect(posted).toEqual([]);
  next();
  await waitFor(() => expect(posted[0]?.[0]).toBe("action/team.hire"));
  expect(posted[0][1]).toMatchObject({ template: "Sales team", proposal: "plan",
    choices: { "Sales writer": "skip" } });
  await waitFor(() => expect(location.hash).toBe("#agents/r1"));
});

it("previews an import, leaves sensitive files and lines out, and hires only after a yes", async () => {
  await go("marketplace");
  await press(/Import an agent/);
  fireEvent.input(q('#dialog textarea[name="instructions"]'),
    { target: { value: "Answer kindly.\npassword: hunter2hunter2" } });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(q("#dialog-title").textContent).toBe("Review the import"));
  expect(q("#dialog")).toHaveTextContent("Sensitive lines were removed.");
  expect(q("#dialog")).not.toHaveTextContent("hunter2");
  await press("Cancel", dialog());
  expect(posted).toEqual([]);
  await press(/Import an agent/);
  const input = q<HTMLInputElement>('#dialog input[name="source"]');
  const chosen = [new File(["Answer kindly."], "AGENTS.md"), new File(["KEY=1"], ".env"),
    new File(["x"], "credentials.txt")];
  for (const item of chosen) {
    const bytes = new TextEncoder().encode(item.name === "AGENTS.md" ? "Answer kindly." : "x");
    Object.defineProperty(item, "arrayBuffer", { value: async () => bytes });
  }
  Object.defineProperty(input, "files", { value: chosen, configurable: true });
  fireEvent.change(input);
  await waitFor(() => expect(q("#dialog .form-error").textContent || q("#dialog-title").textContent).toBe("Review the import"));
  expect(q("#dialog")).toHaveTextContent("2 entries omitted");
  expect(q("#dialog")).toHaveTextContent("Hidden or sensitive file name");
});

it("offers to read an unreadable file again and to open its original", async () => {
  await go("brain/review", [source("scan", { type: "File", artifact: "orig", notice: "No text could be read." }),
    file("orig", "Documents"), knowledge("Unreadable", "Business", "", { state: "pending", source: "scan", text: "" })]);
  expect(main().getByRole("button", { name: "Open original" })).toBeInTheDocument();
  await press("Retry");
  await waitFor(() => expect(posted[0]).toEqual(["action/brain.retry-file", { id: "Unreadable", version: 1 }]));
});
