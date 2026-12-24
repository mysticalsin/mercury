/// <reference types="vite/client" />
// Who decides, "do this for every" and the threads of a request, drawn by the real shell.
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
const run = (id: string, status: string, more: object = {}) =>
  record("job", id, { thread: main.id, room: "", agent: main.target, agentName: "Mercury", status, prompt: id + " prompt",
    result: "", steps: [], attachments: [], citations: [], wait: "", model: "Ollama · fixture", location: "Local",
    permission: "Ask me first", started: now() - 500, ended: now(), proposal: null, decision: "", ...more });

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
const command = (cmd: string, key: string) => click(q(`[data-cmd="${cmd}"][data-key="${key}"]`));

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
  HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) { this.open = true; };
  HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) { this.open = false; };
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

it("a card a rule gave to somebody else says why and offers only No", async () => {
  await go([run("refund", "waiting", { wait: "approval", question: "Refund in Shop?",
    modelCall: { name: "shop__refund", to: "Shop" }, proposal: { tool: "shop__refund", name: "Shop · refund", text: "amount: 40" },
    decider: { person: "ana@x.example", name: "Ana", why: "A rule says Ana decides refunds up to 500 EUR." } })]);
  const card = q('[data-job="refund"] .request');
  expect(card.textContent).toContain("A rule says Ana decides refunds up to 500 EUR. Ana decides. You can still say No.");
  const offered = [...card.querySelectorAll("[data-answers] button")].map((b) => b.textContent);
  expect(offered).toEqual(["No"]);
});

it("the person a rule names reads what would be sent and answers it", async () => {
  const decision = record("decision", "decision-x", { job: "x", jobVersion: 7, agent: main.target, agentName: "Mercury",
    from: "Olle", why: "A rule says you decide refunds.", question: "Refund in Shop?", text: "amount: 40", view: [["amount", "40"]],
    verb: "Refund 40 EUR", hidden: false, secret: false, asked: "Refund the double charge", pieces: [{ name: "Letter", text: "Dear Zed" }] });
  await go([decision], "#canvas", ["decision-x"]);
  await command("decision", "decision-x");
  const box = q("#dialog").textContent!;
  for (const part of ["asked by Olle", "A rule says you decide refunds.", "Refund the double charge", "40", "Dear Zed"])
    expect(box).toContain(part);
  await command("decide-yes", "decision-x");
  expect(posted).toContainEqual(["decision.answer", { id: "x", version: 7, choice: "approve" }]);
});

it("Settings lists the rules and saves a new one", async () => {
  await go([record("decisionRule", "r", { of: "refund", limit: 500, unit: "EUR", person: me, agent: "", backup: "" })],
    "#settings/deciding");
  expect(q(".settings-page").textContent).toContain("Refunds up to 500 EUR");
  await command("rule-add", "");
  q<HTMLSelectElement>('#dialog [name="of"]').value = "discount";
  q<HTMLInputElement>('#dialog [name="limit"]').value = "10";
  q<HTMLInputElement>('#dialog [name="unit"]').value = "%";
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted).toContainEqual(["decide.rule",
    { of: "discount", limit: 10, unit: "%", person: me, agent: "", backup: "" }]));
});

it("the list of every one is ticked and one is asked for first", async () => {
  const batch = ["Acme", "Birch", "Cedar"].map((title) => ({ title, detail: "", job: "" }));
  await go([run("every", "waiting", { wait: "approval", question: "Found 3. Which should be done?", batch,
    batchFind: "renewal", batchStage: "choose", proposal: { tool: "every", name: "renewal", text: "" } })]);
  const card = q('[data-job="every"] .every');
  const boxes = [...card.querySelectorAll<HTMLInputElement>("input[data-every]")];
  expect(boxes.map((b) => b.checked)).toEqual([true, true, true]);
  fireEvent.click(boxes[1]);
  expect(card.textContent).toContain("2 of 3 ticked");
  await command("every-example", "every|1");
  expect(posted).toContainEqual(["every.example", { id: "every", version: 1, ticked: [0, 2], stop: true }]);
});

it("finished work can be done for every one, and a request shows a line for each thread", async () => {
  await go([
    run("done", "completed", { result: "Drafted." }),
    run("split", "completed", { result: "Started both.", threads: [{ thread: "side", job: "child", title: "Flights" }] }),
    record("thread", "side", { target: main.target, type: "side", parent: main.id, room: "", name: "Flights", model: "",
      closed: false, cutoff: now() }),
    run("child", "running", { thread: "side" }),
  ]);
  const line = q('[data-job="split"] [data-cmd="beside-open"]').parentElement!;
  expect(line.textContent!.replace(/\s+/g, " ").trim()).toBe("Flights Working");
  await command("every-begin", "done");
  q<HTMLInputElement>('#dialog [name="what"]').value = "renewal";
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted).toContainEqual(["every.begin", { job: "done", what: "renewal" }]));
});

it("a view on a decision that failed has no Retry of its own", async () => {
  await go([run("view", "failed", { opinionOn: "x" }), run("other", "failed")]);
  expect(q('[data-job="other"] [data-cmd="retry-job"]')).not.toBeNull();
  expect(q('[data-job="view"] [data-cmd="retry-job"]')).toBeNull();
});
