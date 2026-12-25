/// <reference types="vite/client" />
// A room's board, drawn by the real shell.
import { fireEvent, screen, waitFor } from "@testing-library/react";
import { afterAll, beforeAll, beforeEach, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

const me = fixture.workspace.actor;
const posted: [string, any][] = [];
let data: any;
const record = (kind: string, id: string, more: object = {}) => ({
  kind, id, workspace: "studio", owner: me, scope: "private", version: 1, created: 1, updated: 1, ...more,
});
const nora = { ...structuredClone(fixture.workspace.entries.find((e) => e.kind === "agent")!), id: "nora", name: "Nora", lead: false };
const room = record("room", "r1", { name: "Launch", agents: ["nora"], members: [], lead: "nora", goal: "", rules: "",
  shared: false, location: "Agent default", permission: "Ask me first" });
const chat = record("thread", "room-chat", { target: "r1", type: "main", room: "r1", name: "Main chat", model: "", closed: false });
const card = (id: string, title: string, state: string, more: object = {}) =>
  record("boardCard", id, { scope: "room", room: "r1", title, state, done: "it names the date", maker: "nora",
    person: "", plan: "", job: "", returns: 0, reason: "", decide: false, why: "", proof: null, checker: "", ...more });

const catalog = { discoveryRules: {}, agents: [], skills: {}, apps: [], areas: [], kinds: [], faces: [], teams: [] };
function answer(path: string, body?: any): unknown {
  if (body !== undefined) {
    posted.push([path.replace("w/studio/action/", ""), body]);
    return {};
  }
  if (path === "catalog") return catalog;
  if (path === "models") return { status: "ready", enabled: true, available: [], missing: [], models: ["Local tools"] };
  if (path === "session") return fixture.session;
  if (path === "w/studio") return data;
  if (path === "w/studio/revision") return { workspace: data.revision, user: data.userRevision, listener: 1 };
}

let refresh: () => Promise<void>;
let fire: (cmd: string, key: string) => Promise<void>;
const q = <T extends HTMLElement = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const click = (el: Element) => new Promise((resolve) => { fireEvent.click(el); setTimeout(resolve, 0); });
const column = (name: string) => q(`#dialog section[aria-label="${name}"]`);

async function open(records: object[]) {
  data.revision += 1;
  data.entries = [...structuredClone(fixture.workspace.entries), nora, chat, room, ...records];
  await refresh();
  await fire("board", "r1");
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
  fire = ((await import("../shell/ui.js")) as any).fire;
  await waitFor(() => screen.getByRole("navigation", { name: "Main" }));
}, 60_000);

beforeEach(() => {
  posted.length = 0;
  const box = q<HTMLDialogElement>("#dialog");
  box.open = false;
  box.replaceChildren();
});
afterAll(() => vi.unstubAllGlobals());

it("shows five columns, the proof of what is done and only counted numbers", async () => {
  await open([
    card("a", "Draft the note", "done", { proof: { kind: "file", name: "Note.docx opened again" }, checker: "Ada" }),
    card("b", "Check the date", "back", { returns: 3, decide: true, why: "It came back three times, so a person decides.",
      reason: "FAIL no date." }),
    card("c", "Look at it", "todo", { maker: "", person: me }),
  ]);
  expect(column("Done").textContent).toContain("Proof: Note.docx opened again · checked by Ada");
  expect(column("Came back").textContent).toContain("Waiting for a person. It came back three times");
  expect(column("Working").textContent).toContain("Nothing here.");
  expect(q("#dialog").textContent).toContain("Finished 1 · Returns 3 · Waiting for a person 2");
  // No proof, so there is nothing to accept.
  expect(q('[data-cmd="card-accept"]')).toBeNull();
});

it("sends what the person chooses on a card that waits for them", async () => {
  await open([card("b", "Check the date", "back", { returns: 1, decide: true, reason: "FAIL no date.",
    proof: { kind: "answer", name: "The written result" } })]);
  await click(q('[data-cmd="card-accept"][data-key="b"]'));
  await click(q('[data-cmd="card-rule"][data-key="b"]'));
  await waitFor(() => expect(posted).toContainEqual(["card.decide", { id: "b", version: 1, choice: "accept" }]));
  await waitFor(() => expect(posted).toContainEqual(["room.rule", { id: "r1", version: 1, text: "FAIL no date." }]));
});

it("adds a card with an owner and what shows that it is done", async () => {
  await open([]);
  await click(q('[data-cmd="card-new"]'));
  q<HTMLInputElement>('#dialog [name="title"]').value = "Publish";
  q<HTMLTextAreaElement>('#dialog [name="done"]').value = "It is online";
  q<HTMLSelectElement>('#dialog [name="proof"]').value = "page";
  q<HTMLInputElement>('#dialog [name="address"]').value = "https://example.com/guide";
  q<HTMLFormElement>("#dialog form").requestSubmit();
  await waitFor(() => expect(posted).toContainEqual(["card.add", { id: "r1", version: 1, title: "Publish",
    done: "It is online", who: "nora", proof: "page", address: "https://example.com/guide" }]));
});

it("lets the only person close their own card only for a mail found in Sent, and says so otherwise", async () => {
  const own = { maker: "", person: me, decide: true };
  await open([card("p", "Mine, mail found", "checking", { ...own, proof: { kind: "mail", name: "The mail, found in Sent" } }),
    card("q", "Mine, a written result", "checking", { ...own, proof: { kind: "answer", name: "The written result" } }),
    card("r", "Mine, a mail not found", "checking", { ...own, mail: "m1" })]);
  expect(q('[data-cmd="card-accept"][data-key="p"]')).not.toBeNull();
  expect(q('[data-cmd="card-accept"][data-key="q"]')).toBeNull();
  expect(q('[data-cmd="card-accept"][data-key="r"]')).toBeNull();
  expect(q('[data-board-card="q"]').textContent).toContain("You cannot accept your own work, and nobody else here can.");
  expect(q('[data-board-card="p"]').textContent).not.toContain("You cannot accept");
});

it("asks before a card is dropped, and keeps it on Cancel", async () => {
  await open([card("a", "Draft the note", "todo")]);
  await click(q('[data-cmd="card-drop"][data-key="a"]'));
  expect(q("#dialog").textContent).toContain("Draft the note");
  await click(screen.getByRole("button", { name: "Cancel", hidden: true }));
  expect(posted).toEqual([]);
  await fire("board", "r1");
  await click(q('[data-cmd="card-drop"][data-key="a"]'));
  q<HTMLFormElement>("#dialog form").requestSubmit();
  await waitFor(() => expect(posted).toContainEqual(["card.decide", { id: "a", version: 1, choice: "drop" }]));
});

it("offers no hand-in on a step the plan has not reached", async () => {
  const step = { maker: "", person: me, plan: "p1" };
  await open([card("e", "Later step", "todo", { ...step, task: "" }), card("f", "My step", "todo", { ...step, task: "t1" })]);
  expect(q('[data-cmd="card-hand"][data-key="e"]')).toBeNull();
  expect(q('[data-cmd="card-hand"][data-key="f"]')).not.toBeNull();
});
