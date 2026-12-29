/// <reference types="vite/client" />
// "Are we ready?": the answer in the chat, and the button on a room's page, drawn by the real shell.
import { fireEvent, screen, waitFor } from "@testing-library/react";
import { afterAll, beforeAll, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

const me = fixture.workspace.actor;
const main = fixture.workspace.entries.find((e: any) => e.kind === "thread" && e.type === "main")! as any;
const asked: any[] = [];
let data: any;
const record = (kind: string, id: string, more: object = {}) => ({
  kind, id, workspace: "studio", owner: me, scope: "private", version: 1, created: 1, updated: 1, ...more,
});
const room = record("room", "r1", { name: "Harbour launch", agents: [main.target], members: [], lead: main.target,
  goal: "", rules: "", shared: false, permission: "Ask me first", location: "Local" });
const run = record("job", "asked", { thread: main.id, room: "", agent: main.target, agentName: "Mercury",
  status: "completed", prompt: "Are we ready for the launch?", result: "Not yet.", steps: [], attachments: [],
  citations: [], wait: "", model: "Ollama · fixture", location: "Local", permission: "Ask me first", started: 1,
  ended: 2, proposal: null, decision: "", ready: { about: "the launch", until: "" } });

const line = (more: object) => ({ text: "", store: "board", source: "r1", sourceTitle: "Board of Harbour launch",
  who: "You", date: "", ...more });
const earlier = { ...run, id: "earlier", created: 0, ready: { about: "the yard", until: "" } };

const answer = {
  sentence: "Not yet: 1 thing is blocked, 1 is open, 1 is done.",
  taken: [{ kind: "room", id: "r1", name: "Harbour launch" }], words: [], until: "",
  others: [{ kind: "record", id: "rec1", name: "Harbour Ltd" }], lookedThrough: "", empty: false,
  counts: { done: 1, ticked: 1, open: 1, blocked: 1 },
  done: [line({ text: "Launch notes", proof: { kind: "file", name: "Notes.docx opened again", ref: "file1" } })],
  ticked: [line({ text: "Order the banner", store: "note", source: "n1", sourceTitle: "Yard" })],
  open: [line({ text: "Call the printer <img src=x>", who: "" })],
  blocked: [line({ text: "The permit", reason: "Came back: the date is wrong" })],
  cards: [], moreCards: 0,
};

function reply(path: string, body?: any): unknown {
  if (path === "w/studio/action/ready.read") {
    asked.push(body);
    return answer;
  }
  if (body !== undefined) return {};
  if (path === "catalog") return { discoveryRules: {}, agents: [], skills: {}, apps: [], areas: [], kinds: [], faces: [], teams: [] };
  if (path === "models") return { status: "ready", enabled: true, available: [], missing: [], models: ["Local tools"] };
  if (path === "session") return fixture.session;
  if (path === "w/studio") return data;
  if (path === "w/studio/revision") return { workspace: data.revision, user: data.userRevision, listener: 1 };
}

const q = <T extends HTMLElement = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;

beforeAll(async () => {
  data = structuredClone(fixture.workspace);
  data.entries = [...data.entries, room, earlier, run];
  document.body.innerHTML = page.split("<body>")[1].split("<script")[0];
  vi.stubGlobal("EventSource", class extends EventTarget { close() {} });
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    const body = reply(url.replace("/api/", ""), init?.body ? JSON.parse(String(init.body)) : undefined);
    return body ? Response.json(body) : Response.json({ detail: "Not here." }, { status: 404 });
  });
  location.hash = "#agents/" + main.target;
  await import("../shell/main.js" as string);
  await waitFor(() => screen.getByRole("navigation", { name: "Main" }));
}, 60_000);
afterAll(() => vi.unstubAllGlobals());

it("shows the answer under the question, in four parts, as text only", async () => {
  await waitFor(() => expect(q('[data-job="asked"] .ready-card h3').textContent).toBe(answer.sentence));
  const card = q('[data-job="asked"] .ready-card');
  expect(asked[0]).toMatchObject({ about: "the launch", until: "" });
  for (const part of ["Looked at the room Harbour launch.", "Came back: the date is wrong", "nobody · no date",
    "Ticked, nobody checked: 1", "Call the printer <img src=x>", "Harbour Ltd"]) expect(card.textContent).toContain(part);
  expect(card.querySelector("img")).toBeNull();
  // A ticked line is not among the done ones.
  const done = [...card.querySelectorAll("section")].find((s) => s.querySelector("h3")?.textContent === "Done")!;
  expect(done.textContent).toContain("Launch notes");
  expect(done.textContent).not.toContain("Order the banner");
  expect(done.querySelector('[aria-label="Proof of Launch notes: Notes.docx opened again"]')).not.toBeNull();
  expect(q('[data-job="asked"]').textContent).toContain("Mercury’s words. The answer is the list above.");
});

const redraw = async () => {
  data = { ...data, revision: data.revision + 1 };
  await ((await import("../shell/state.js" as string)) as any).refresh();
};

it("reads only the latest answer by itself, and an earlier one when asked", async () => {
  await waitFor(() => expect(q('[data-job="asked"] .ready-card h3')).not.toBeNull());
  asked.length = 0;
  await redraw();
  await waitFor(() => expect(asked.length).toBe(1));
  await new Promise((done) => setTimeout(done, 50));
  expect(asked.map((a) => a.about)).toEqual(["the launch"]);
  expect(document.querySelector('[data-job="earlier"] .ready-card h3')).toBeNull();
  fireEvent.click(q('[data-job="earlier"] [data-cmd="ready-look"]'));
  await waitFor(() => expect(q('[data-job="earlier"] .ready-card h3').textContent).toBe(answer.sentence));
});

it("keeps the ticked lines open when the page is drawn again", async () => {
  const ticked = () => q<HTMLDetailsElement>('[data-job="asked"] .ready-card details');
  ticked().open = true;
  fireEvent(ticked(), new Event("toggle"));
  await redraw();
  await new Promise((done) => setTimeout(done, 50));
  expect(ticked().open).toBe(true);
});

it("opens where a line comes from", async () => {
  fireEvent.click(q('[data-job="asked"] [aria-label="Open the source: Order the banner"]'));
  await waitFor(() => expect(location.hash).toBe("#mind/notes/open:n1"));
});

it("reads again after the person was on another page, where a note may have been locked", async () => {
  // Nothing about the workspace has moved, and the old lines must not be drawn again.
  const before = answer.sentence;
  answer.sentence = "Nothing was found about this.";
  asked.length = 0;
  location.hash = "#agents/" + main.target;
  await waitFor(() => expect(q('[data-job="asked"] .ready-card h3').textContent).toBe(answer.sentence));
  expect(asked.map((a) => a.about)).toEqual(["the launch"]);
  answer.sentence = before;
});

it("asks from the button on a room's page", async () => {
  location.hash = "#agents/r1";
  await waitFor(() => expect(document.querySelector('[data-cmd="ready-open"][data-key="r1"]')).not.toBeNull());
  asked.length = 0;
  fireEvent.click(q('[data-cmd="ready-open"][data-key="r1"]'));
  await waitFor(() => expect(q("#dialog .ready-card h3").textContent).toBe(answer.sentence));
  expect(asked[0]).toMatchObject({ id: "r1" });
});

it("opens the run that wrote a result from its proof, not the board", async () => {
  const proof = { kind: "answer", name: "The written result", ref: "asked" };
  answer.done = [line({ text: "Launch notes", proof })];
  location.hash = "#agents/r1";
  await redraw();
  fireEvent.click(q('[data-cmd="ready-open"][data-key="r1"]'));
  await waitFor(() => expect(q('#dialog [aria-label="Proof of Launch notes: The written result"]')).not.toBeNull());
  expect(q('#dialog [aria-label="Proof of Launch notes: The written result"]').dataset.key).toBe("job|asked");
});
