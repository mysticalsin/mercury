/// <reference types="vite/client" />
// The Records page of the Brain: each line with its source, and what can be done about it.
import { fireEvent, waitFor } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";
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
const sent: [string, any][] = [];
const line = (more: object) => ({
  id: "c1", type: "decision", text: "We keep the old supplier", value: "", date: "", speaker: "", says: "",
  store: "note", source: "n1", title: "Call with Acme", start: 0, end: 24, statedOn: 1, by: "rules", record: null, ...more,
});
const list = {
  records: [{ id: "r1", kind: "company", name: "Acme", claims: 2 }],
  decisions: [line({})],
  promises: [line({ id: "c2", type: "promise", text: "I will send it", speaker: "You", store: "knowledge", source: "k1", title: "Offer" })],
  dates: [],
  waiting: [line({ id: "c3", type: "mention", says: "The client is unhappy", by: "model" })],
  concluded: [line({ id: "c4", type: "mention", text: "Delivery moves", says: "They are worried", by: "model" })],
  offers: [{ from: "r2", fromName: "Acme", to: "r3", toName: "Acme Ltd" }],
};

function answer(path: string): unknown {
  if (path === "session") return fixture.session;
  if (path === "w/studio") return workspace;
  if (path === "w/studio/revision") {
    return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 };
  }
  if (path === "w/studio/action/records.list") return list;
  if (path === "w/studio/action/records.page") {
    return { id: "r1", kind: "company", name: "Acme", claims: [line({ type: "amount", value: "40 EUR" })], joined: [{ key: "acme sas" }] };
  }
  return {};
}

const q = (selector: string) => document.querySelector<HTMLElement>(selector)!;
const press = (label: string) => fireEvent.click(q(`[aria-label="${label}"]`));
const last = (path: string) => sent.filter(([to]) => to === "w/studio/action/" + path).at(-1)?.[1];

beforeAll(async () => {
  document.body.innerHTML = new DOMParser().parseFromString(page, "text/html").body.innerHTML;
  vi.stubGlobal("EventSource", Stream);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.stubGlobal("fetch", vi.fn(async (input: string, init?: RequestInit) => {
    const path = input.replace("/api/", "");
    if (init?.method === "POST") sent.push([path, typeof init.body === "string" ? JSON.parse(init.body) : init.body]);
    // The page of a note opens at the end. It has no notes here and says so.
    if (path === "overview") return Response.json({ detail: "Not here." }, { status: 404 });
    return new Response(JSON.stringify(answer(path)), { headers: { "Content-Type": "application/json" } });
  }));
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  location.hash = "#brain/records";
  await import("../shell/main.js" as string);
  await waitFor(() => expect(q(".records .brain-slot")).not.toBeNull());
});

it("shows every line with its source, and acts on offers and conclusions", async () => {
  const text = q(".records").textContent!;
  for (const part of ["Acme", "We keep the old supplier", "Call with Acme", "I will send it", "The client is unhappy",
    "Conclusions you kept", "Concluded: They are worried",
    "Acme and Acme Ltd may be the same.", "No date is written down yet."]) expect(text).toContain(part);
  press("Keep: The client is unhappy");
  await waitFor(() => expect(last("records.review")).toEqual({ id: "c3", keep: true }));
  fireEvent.click([...document.querySelectorAll("button")].find((b) => b.textContent === "Join")!);
  await waitFor(() => expect(last("records.join")).toEqual({ from: "r2", to: "r3", same: true }));
});

it("opens a record with all that is known, and the note a line comes from", async () => {
  press("Company Acme");
  await waitFor(() => expect(q(".records h1")?.textContent).toBe("Acme"));
  expect(last("records.page")).toEqual({ id: "r1" });
  expect(q(".records").textContent).toContain("40 EUR");
  expect(q('.records [data-cmd="ready-open"]').dataset.key).toBe("r1");
  press("Take apart: acme sas");
  await waitFor(() => expect(last("records.unjoin")).toEqual({ key: "acme sas" }));
  await waitFor(() => expect(q('[aria-label="Open the source: Call with Acme"]')).not.toBeNull());
  press("Open the source: Call with Acme");
  await waitFor(() => expect(location.hash).toBe("#mind/notes/open:n1"));
});

it("reads the records again on every return, also when nothing in the workspace changed", async () => {
  const reads = () => sent.filter(([to]) => to === "w/studio/action/records.list").length;
  location.hash = "#brain/records";
  await waitFor(() => expect(q(".records .brain-slot")).not.toBeNull());
  location.hash = "#brain";
  await waitFor(() => expect(q(".records")).toBeNull());
  const before = reads();
  location.hash = "#brain/records";
  await waitFor(() => expect(reads()).toBeGreaterThan(before));
});
