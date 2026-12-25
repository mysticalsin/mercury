/// <reference types="vite/client" />
// The first model: one button to connect it, and one offer to the agents that have none.
import { fireEvent, waitFor, within } from "@testing-library/react";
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

const workspace = structuredClone(fixture.workspace) as any;
const [mercury] = workspace.entries;
workspace.member.modelOffer = "";
workspace.entries.push(
  { ...mercury, id: "writer", name: "Writer", lead: false, template: "" },
  { ...mercury, id: "analyst", name: "Analyst", lead: false, template: "", model: "Cloud · own" },
);
let models = ["Local tools"];
const sent: [string, any][] = [];

function answer(path: string): unknown {
  if (path === "session") return { ...fixture.session, capabilities: { ...fixture.session.capabilities, models } };
  if (path === "w/studio") return workspace;
  if (path === "models") return { models };
  if (path === "model-setup") return { keys: [], others: [], onDeviceOnly: false };
  if (path === "model-setup/programs") return { programs: [] };
  if (path === "w/studio/revision") {
    return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 };
  }
  return {};
}

const $ = (selector: string) => document.querySelector<HTMLElement>(selector)!;
const buttons = (name: string) => within(document.body).queryAllByRole("button", { name });
let app: any;
const redraw = async () => {
  app.draw();
  await new Promise((done) => setTimeout(done, 0));
};

beforeAll(async () => {
  document.body.innerHTML = new DOMParser().parseFromString(page, "text/html").body.innerHTML;
  vi.stubGlobal("EventSource", Stream);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.stubGlobal("fetch", vi.fn(async (input: string, init?: RequestInit) => {
    const path = input.replace("/api/", "");
    if (init?.method === "POST") sent.push([path, typeof init.body === "string" ? JSON.parse(init.body) : init.body]);
    return new Response(JSON.stringify(answer(path)), { headers: { "Content-Type": "application/json" } });
  }));
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  location.hash = "#agents";
  await import("../shell/main.js" as string);
  app = await import("../shell/state.js" as string);
  await waitFor(() => expect($(".model-chip")).not.toBeNull());
});

afterAll(() => {
  app.s.closed = true;
});

it("an empty chat without a model has one button that opens the model step", async () => {
  await waitFor(() => expect(buttons("Connect a model")).toHaveLength(1));
  expect($(".model-offer")).toBeNull();
  fireEvent.click(buttons("Connect a model")[0]!);
  await waitFor(() => expect(location.hash).toBe("#settings/plans"));
  location.hash = "#agents";
  window.dispatchEvent(new HashChangeEvent("hashchange"));
});

it("a failed reply without a model has the same button", async () => {
  app.s.ws.entries.push({
    kind: "job", id: "failed", workspace: "studio", owner: workspace.actor, scope: "private", version: 1,
    created: Date.now(), updated: Date.now(), thread: "main", agent: "mercury", agentName: "Mercury",
    status: "failed", prompt: "Plan my week", result: "Local tools found no matching knowledge.", steps: [],
    attachments: [], citations: [], wait: "", model: "Local tools", location: "Local",
    permission: "Ask me first", started: 1, ended: Date.now(),
  });
  await redraw();
  await waitFor(() => expect(buttons("Connect a model")).toHaveLength(1));
});

it("a model the server finds after the page loaded takes the button away by itself", async () => {
  models = ["Local tools", "Ollama · late"];
  vi.setSystemTime(Date.now() + 60_000);
  await redraw();
  await waitFor(() => expect(buttons("Connect a model")).toHaveLength(0));
  vi.useRealTimers();
  models = ["Local tools"];
  app.s.session.capabilities.models = models;
});

it("the first connected model is offered to the agents that have none, by name", async () => {
  models = ["Local tools", "Ollama · qwen"];
  app.s.session.capabilities.models = models;
  await redraw();
  await waitFor(() => expect($(".model-offer")).not.toBeNull());
  expect($(".model-offer")).toHaveTextContent("Mercury, Writer.");
  expect($(".model-offer")).not.toHaveTextContent("Analyst");
  expect(buttons("Connect a model")).toHaveLength(0);
  fireEvent.click(within($(".model-offer")).getByRole("button", { name: "Yes, use it" }));
  await waitFor(() => expect(sent.find(([path]) => path.endsWith("models.offer"))?.[1]).toEqual(
    { model: "Ollama · qwen", yes: true }));
});

it("an answered offer is not made again", async () => {
  app.s.ws.member.modelOffer = "no";
  await redraw();
  await waitFor(() => expect($(".model-offer")).toBeNull());
});
