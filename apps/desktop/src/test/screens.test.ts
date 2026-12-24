/// <reference types="vite/client" />
// Screens on request and the weighing part of a decision card, drawn by the real shell.
import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

const me = fixture.workspace.actor;
const main = fixture.workspace.entries.find((e: any) => e.kind === "thread" && e.type === "main")! as any;
const posted: [string, any][] = [];
let data: any;
const now = () => Date.now();
const record = (kind: string, id: string, more: object = {}) => ({
  kind, id, workspace: "studio", owner: me, scope: "private", version: 1,
  created: now() - 1000, updated: now() - 1000, ...more,
});
const run = (id: string, more: object = {}) =>
  record("job", id, { thread: main.id, room: "", agent: main.target, agentName: "Mercury", status: "completed",
    prompt: id + " prompt", result: "Here it is.", steps: [], attachments: [], citations: [], wait: "",
    model: "Ollama · fixture", location: "Local", permission: "Ask me first", started: now() - 500, ended: now(),
    proposal: null, decision: "", ...more });

function answer(path: string, body?: any): unknown {
  if (body !== undefined) {
    posted.push([path.replace("w/studio/action/", ""), body]);
    return {};
  }
  if (path === "catalog") return { discoveryRules: {}, agents: [], skills: {}, apps: [], areas: [], kinds: [], faces: [], teams: [] };
  if (path === "models") return { status: "ready", enabled: true, available: [], missing: [], models: ["Local tools"] };
  if (path === "session") return fixture.session;
  if (path === "w/studio") return data;
  if (path === "w/studio/revision") return { workspace: data.revision, user: data.userRevision, listener: 1 };
}

let refresh: () => Promise<void>;
const q = <T extends HTMLElement = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const click = (el: Element) => new Promise((resolve) => { fireEvent.click(el); setTimeout(resolve, 0); });

async function go(records: object[], hash = "#agents/" + main.target, needs: string[] = []) {
  data.revision += 1;
  data.entries = [...structuredClone(fixture.workspace.entries), ...records];
  data.inbox = { ...data.inbox, ids: needs };
  data.admin = true;
  if (location.hash !== hash) {
    const moved = new Promise((resolve) => window.addEventListener("hashchange", resolve, { once: true }));
    location.hash = hash;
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
  if (box.open) box.close();
});

const source = record("knowledge", "offer", { title: "Hull offer", text: "4000", description: "", area: "Business",
  source: "s", state: "approved", room: "", agent: "" });
const shown = {
  title: "Offers <img src=x onerror=alert(1)>",
  blocks: [
    { type: "number", label: "Hull", value: 4000, unit: "EUR", source: 1, bare: false },
    { type: "number", label: "Guess", value: 12, unit: "", bare: true },
    { type: "table", title: "Side by side", columns: ["Offer", "Price"], rows: [{ cells: ["<b>A</b>", 40], bare: true }] },
    { type: "chart", kind: "bar", title: "Price", unit: "EUR",
      points: [{ label: "A", value: 40, source: 1, bare: false }, { label: "B", value: 47, bare: true }] },
    { type: "week", title: "", days: [{ day: "Monday", entries: [{ time: "09:00", text: "Standup", bare: false }] }] },
    { type: "slider", label: "Budget", min: 0, max: 100, step: 5, value: 50, unit: "EUR", bare: true },
    { type: "choice", label: "Day", options: ["Monday", "Friday"] },
    { type: "mail", to: ["ana@x.example"], cc: [], subject: "Friday", text: "Does Friday work?", card: "letter" },
    { type: "sources", title: "" },
  ],
};
const letter = record("job", "letter", { thread: main.id, room: "", agent: main.target, agentName: "Mercury",
  status: "waiting", wait: "draft", prompt: "p", result: "", steps: [], attachments: [], citations: [],
  question: "Email draft", proposal: { tool: "email", name: "Friday", text: "Does Friday work?", to: ["ana@x.example"],
  cc: [] }, senders: [], decision: "", started: now(), ended: now(), model: "Ollama · fixture" });
const offers = (more: object = {}) =>
  run("offers", { screen: shown, citations: [{ id: "offer", version: 1, title: "Hull offer" }], ...more });
const card = () => q('[data-job="offers"] .screen-card');

it("a screen is drawn as text only, with each figure linked to its source or marked", async () => {
  await go([source, letter, offers()]);
  expect(card().querySelector("img, b")).toBeNull();
  expect(card().textContent).toContain("Offers <img src=x onerror=alert(1)>");
  expect(card().textContent).toContain("<b>A</b>");
  expect(card().getAttribute("aria-label")).toBe("Screen: Offers <img src=x onerror=alert(1)>");
  const numbers = [...card().querySelectorAll(".screen-number")].map((n) => n.textContent!.trim());
  expect(numbers).toEqual(["4,000 EUR Hull [1]", "12 Guess no source"]);
  const link = card().querySelector('.screen-number [data-cmd="knowledge"]')!;
  expect([link.getAttribute("data-key"), link.getAttribute("aria-label")]).toEqual(["offer", "Source 1: Hull offer"]);
  // The drawing is for the eye only. The table says the same, with the sources.
  expect(card().querySelector("svg")!.getAttribute("aria-hidden")).toBe("true");
  expect(card().querySelectorAll("svg rect")).toHaveLength(2);
  const rows = [...card().querySelectorAll("table")[1].querySelectorAll("tbody tr")].map((r) => r.textContent);
  expect(rows).toEqual(["A40[1]", "B47no source"]);
  expect(card().textContent).toContain("Nothing is sent from here.");
  expect(card().querySelector('[data-cmd="job"][data-key="letter"]')).not.toBeNull();
  // A screen itself posts nothing.
  expect(posted.filter(([op]) => op !== "activity")).toEqual([]);
});

it("a changed slider or choice is asked about again only when pressed", async () => {
  await go([source, offers()]);
  const again = () => card().querySelector<HTMLButtonElement>('[data-cmd="screen-again"]')!;
  expect(again().disabled).toBe(true);
  const slider = card().querySelector<HTMLInputElement>('input[type="range"]')!;
  expect(slider.closest("label")!.textContent).toContain("Budget");
  fireEvent.input(slider, { target: { value: "75" } });
  expect(slider.getAttribute("aria-valuetext")).toBe("75 EUR");
  fireEvent.click(card().querySelector('input[type="radio"][value="Friday"]')!);
  expect(again().disabled).toBe(false);
  expect(posted).toEqual([]);
  // A redraw keeps what was moved and picked.
  await go([source, offers()]);
  expect(card().querySelector<HTMLInputElement>('input[type="range"]')!.value).toBe("75");
  expect(card().querySelector<HTMLInputElement>('input[value="Friday"]')!.checked).toBe(true);
  await click(again());
  await waitFor(() => expect(posted.find(([op]) => op === "job.send")?.[1]).toMatchObject({ thread: main.id,
    prompt: "Show “Offers <img src=x onerror=alert(1)>” again with Budget = 75 EUR, Day = Friday." }));
});

it("a screen can be kept on the Canvas and taken off", async () => {
  await go([source, offers()]);
  await click(card().querySelector('[data-cmd="screen-keep"]')!);
  expect(posted).toContainEqual(["screen.keep", { id: "offers", version: 1, keep: true }]);
  await go([source, offers({ screenKept: true })], "#canvas");
  const kept = q(".kept-screens .screen-card");
  expect(kept.textContent).toContain("Take off the Canvas");
  expect(kept.querySelector('[data-cmd="job"][data-key="offers"]')!.textContent).toBe("Open chat");
});

const weigh = { words: "The order never came.", waiting: [], suggestion: "They do not agree.", ask: ["Analyst", "Writer"],
  views: [{ who: "Writer", stance: "for", text: "Small sum." }, { who: "Analyst", stance: "against", text: "<i>Too soon</i>" }],
  may: { of: "discount", limit: 15, unit: "%", agent: main.target, name: "Mercury" } };
const waiting = run("discount", { status: "waiting", wait: "approval", question: "Apply discount?", modelCall: { id: "c" },
  ruled: [{}], weigh, proposal: { tool: "shop__apply_discount", name: "Shop · apply_discount", text: "percent_off: 15" } });

it("a decision card says what speaks for and against and by whom, and offers the ways on", async () => {
  await go([waiting], "#agents/" + main.target, ["discount"]);
  const box = q('[data-job="discount"] .weigh');
  const text = box.textContent!.replace(/\s+/g, " ");
  for (const part of ["With yes, this is done exactly as shown.", "With no, nothing is done and the run ends.",
    "Mercury, who asks: The order never came.", "For · Writer: Small sum.", "Against · Analyst: <i>Too soon</i>",
    "They do not agree.", "Analyst and Writer", "Let Mercury decide discounts next time, up to 15%"])
    expect(text).toContain(part);
  expect(box.querySelector("i")).toBeNull();
  await click(box.querySelector('[data-cmd="weigh-ask"]')!);
  expect(posted).toContainEqual(["decision.ask", { id: "discount", version: 1 }]);
  await click(q('[data-job="discount"] [data-cmd="weigh-later"]'));
  await waitFor(() => expect(posted.find(([op]) => op === "attention.set")?.[1]).toMatchObject({ id: "discount", choice: "tomorrow" }));
  await click(q('[data-job="discount"] [data-cmd="weigh-rule"]'));
  expect(q("#dialog").textContent).toContain("This card still waits for your yes or no.");
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted).toContainEqual(["decide.rule",
    { of: "discount", limit: 15, unit: "%", person: "", agent: main.target, backup: "" }]));
});

it("a colleague's decision card carries the same, and takes in an answer while it is open", async () => {
  const decision = (more: object) => record("decision", "decision-x", { job: "x", jobVersion: 7, agent: main.target,
    agentName: "Mercury", from: "Olle", why: "A rule says you decide.", question: "Refund?", text: "amount: 40",
    verb: "Refund 40 EUR", hidden: false, secret: false, asked: "Refund it", pieces: [], ...more });
  const empty = { words: "", views: [], waiting: ["Writer"], suggestion: "", ask: [], may: null };
  await go([decision({ weigh: empty })], "#canvas", ["decision-x"]);
  await click(q('[data-cmd="decision"][data-key="decision-x"]'));
  expect(q("#dialog").textContent).toContain("Waiting for Writer.");
  await go([decision({ weigh: { ...empty, waiting: [], views: [weigh.views[0]], suggestion: "Writer would say yes." } })],
    "#canvas", ["decision-x"]);
  expect(q("#dialog").textContent).toContain("Writer would say yes.");
  expect(q("#dialog [data-cmd='weigh-later']")).not.toBeNull();
});
