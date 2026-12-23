/// <reference types="vite/client" />
// The two Mercury buttons of the Brain start a real run, and the readers are counted from runs.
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
mercury.model = "Ollama · qwen";
const record = (kind: string, id: string, more: object) => ({
  kind, id, workspace: "studio", owner: workspace.actor, scope: "private", version: 1, created: 1, updated: 1, ...more,
});
workspace.entries.push(
  record("source", "src", { title: "Offer", type: "Memory", enabled: true, original: "o" }),
  record("knowledge", "offer", { title: "Offer", text: "Audits", description: "", area: "Business",
    slot: "What we sell", state: "approved", source: "src" }),
  { ...mercury, id: "writer", name: "Writer", lead: false, template: "" },
  record("job", "read", { thread: "other", agent: "writer", agentName: "Writer", status: "completed", prompt: "p",
    result: "r", steps: [], attachments: [], citations: [{ id: "offer" }], wait: "", model: "Ollama · qwen",
    location: "Local", permission: "Ask me first", started: 1, ended: 2 }),
);
const sent: [string, any][] = [];

function answer(path: string): unknown {
  if (path === "session") {
    return { ...fixture.session, capabilities: { ...fixture.session.capabilities, models: ["Local tools", "Ollama · qwen"] } };
  }
  if (path === "w/studio") return workspace;
  if (path === "w/studio/revision") {
    return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 };
  }
  return {};
}

const q = (selector: string) => document.querySelector<HTMLElement>(selector)!;
const main = () => within(document.body);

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
  location.hash = "#brain/business";
  await import("../shell/main.js" as string);
  await waitFor(() => expect(q(".brain-area")).not.toBeNull());
});

afterAll(async () => {
  const { s } = await import("../shell/state.js" as string);
  s.closed = true;
});

it("drafting asks for a real run about this area or section", async () => {
  fireEvent.click(main().getByRole("button", { name: /Edit with Mercury/ }));
  await waitFor(() => expect(sent.find(([path]) => path.endsWith("brain.draft"))?.[1]).toEqual(
    { area: "Business", slot: "" }));
  fireEvent.click(main().getByRole("button", { name: /Draft it with Mercury/ }));
  await waitFor(() => expect(sent.filter(([path]) => path.endsWith("brain.draft"))[1]?.[1]).toEqual(
    { area: "Business", slot: "Why customers choose us" }));
});

it("who uses it is counted from the runs that cite this area", () => {
  expect(q(".area-users")).toHaveTextContent("Writer1 run");
  expect(q(".area-users")).not.toHaveTextContent("Mercury");
});
