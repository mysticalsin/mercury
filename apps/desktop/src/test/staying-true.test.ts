/// <reference types="vite/client" />
// Staying true and "Forget about ...": the choices are the person's, and only what is ticked goes.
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
const card = {
  id: "s1", kind: "stillTrue", owner: workspace.actor, version: 1, about: "disagree", title: "Falcon costs 40 euros",
  store: "note", source: "n1", from: "First", said: 1,
  other: { title: "Falcon costs 55 euros", store: "knowledge", source: "k1", from: "Second", said: 2 },
};
workspace.entries.push(card);
workspace.inbox.ids.push("s1");
const sent: [string, any][] = [];
const line = (more: object) => ({
  id: "c1", type: "amount", text: "Falcon costs 40 euros", value: "40 EUR", date: "", speaker: "", says: "",
  store: "note", source: "n1", title: "First", start: 0, end: 21, statedOn: 1, confirmedOn: 1, by: "rules", record: null,
  old: false, replacedBy: null, also: [], ...more,
});
const list = {
  records: [], decisions: [], promises: [], dates: [], waiting: [], concluded: [], offers: [],
  disagreements: [{ a: line({}), b: line({ id: "c2", text: "Falcon costs 55 euros", title: "Second", source: "n2" }) }],
  twice: [{ a: line({ id: "c3" }), b: line({ id: "c4", title: "Third", source: "n3" }) }],
  replaced: [line({ id: "c5", text: "The rent costs 9 euros" })],
};
const found = {
  about: "Claire",
  places: [
    { key: "vault:note:n1", kind: "note", title: "Team", detail: "One line is taken out." },
    { key: "entry:k1", kind: "brain", title: "Weekly", detail: "The lines that name it are taken out." },
  ],
  cannot: ["Backups made before today still hold it."],
};

function answer(path: string): unknown {
  if (path === "session") return fixture.session;
  if (path === "w/studio") return workspace;
  if (path === "w/studio/revision") {
    return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 };
  }
  if (path === "w/studio/action/records.list") return list;
  if (path === "w/studio/action/forget.find") return found;
  if (path === "w/studio/action/forget.remove") return { done: 1, failed: [], cannot: found.cannot };
  return {};
}

const q = (selector: string) => document.querySelector<HTMLElement>(selector)!;
const press = (label: string, at = "body") =>
  fireEvent.click([...q(at).querySelectorAll("button")].find((b) => b.textContent!.trim() === label)!);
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

it("shows two values with their sources and leaves the choice to the person", async () => {
  const text = q(".records").textContent!;
  for (const part of ["These two disagree", "Falcon costs 40 euros", "Falcon costs 55 euros", "First", "Second", "Said twice"]) {
    expect(text).toContain(part);
  }
  expect(last("claims.choose")).toBeUndefined();
  press("The second is right", ".records");
  await waitFor(() => expect(last("claims.choose")).toEqual({ a: "c1", b: "c2", choice: "b" }));
  press("Join", ".records");
  await waitFor(() => expect(last("claims.join")).toEqual({ a: "c3", b: "c4", same: true }));
});

it("asks about two values from what needs the person", async () => {
  const { fire } = await import("../shell/ui.js" as string);
  await fire("still-true", "s1");
  expect(q("#dialog").textContent).toContain("Falcon costs 55 euros");
  press("The first is right", "#dialog");
  await waitFor(() => expect(last("still.answer")).toEqual({ id: "s1", choice: "a" }));
});

it("lists every place first and removes only what is ticked, after a second yes", async () => {
  const { fire } = await import("../shell/ui.js" as string);
  await fire("forget-about", "Claire");
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(q("#dialog").textContent).toContain("What Mercury cannot reach"));
  expect(q("#dialog").textContent).toContain("Backups made before today still hold it.");
  expect([...q("#dialog").querySelectorAll<HTMLInputElement>("input[name=place]")].map((i) => i.checked)).toEqual([false, false]);
  fireEvent.click(q('input[value="entry:k1"]'));
  press("Delete what is ticked", "#dialog");
  await waitFor(() => expect(q("#dialog").textContent).toContain("cannot be undone"));
  expect(last("forget.remove")).toBeUndefined();
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(last("forget.remove")).toEqual({ about: "Claire", keys: ["entry:k1"] }));
});

it("shows what was replaced on the overview and takes the choice back", async () => {
  expect(q(".records").textContent).toContain("The rent costs 9 euros");
  press("Put it back", ".records");
  await waitFor(() => expect(last("claims.restore")).toEqual({ id: "c5" }));
});
