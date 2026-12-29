/// <reference types="vite/client" />
// The Today page: what it shows, and that each button does what it says.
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
let refused = "";
const line = (more: object) => ({ key: "note:n1:0", text: "Paint the hull", store: "note", source: "n1", sourceTitle: "Yard", date: "2026-01-09", ...more });
const day = {
  date: "2026-01-10",
  first: [line({ step: "finish" }), line({ key: "claim:n2:send", text: "Send the offer", source: "n2", step: "ask", draft: "Hello Claire,\n\nWhere does it stand?" })],
  meetings: [],
  tasks: [{ key: "note:n1:0", from: "note", title: "Paint the hull", done: false, due: "", store: "note", source: "n1", sourceTitle: "Yard", version: "v1" }],
  moreTasks: 0,
  theirs: [line({ key: "claim:n2:send", text: "Send the offer", source: "n2", askOn: "2026-01-12", draft: "Hello" })],
  unattended: [line({ key: "date:n3:2026-01-16", text: "Renewal on Friday", source: "n3", date: "2026-01-16" })],
  changed: [],
  learning: { on: true, remembered: 2 },
};
const week = { from: "2026-01-04", to: "2026-01-10", decided: [line({ text: "We keep the supplier" })], byYou: [], toYou: [], late: [], new: [],
  disagreeing: [[line({ text: "The hull costs 40 euros", source: "n4", sourceTitle: "Offer" }), line({ text: "The hull costs 55 euros", source: "n5", sourceTitle: "Invoice" })]] };

function answer(path: string): unknown {
  if (path === "session") return fixture.session;
  if (path === "w/studio") return workspace;
  if (path === "w/studio/revision") {
    return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 };
  }
  if (path === "w/studio/action/today.read") return day;
  if (path === "w/studio/action/today.week") return week;
  if (path === "tasks") return { ok: true, task: { version: "a2" } };
  if (path === "w/studio/action/tasks.list") return { tasks: day.tasks };
  if (path === "w/studio/action/records.list") {
    return { records: [], offers: [], waiting: [], concluded: [], decisions: [], promises: [], dates: [], disagreements: [], twice: [], replaced: [] };
  }
  return {};
}

const q = (selector: string) => document.querySelector<HTMLElement>(selector)!;
const press = (label: string) => fireEvent.click(q(`[aria-label="${label}"]`));
const button = (text: string) => [...document.querySelectorAll("button")].find((b) => b.textContent === text)!;
const last = (path: string) => sent.filter(([to]) => to === path).at(-1)?.[1];
const act = (op: string) => last("w/studio/action/" + op);

beforeAll(async () => {
  document.body.innerHTML = new DOMParser().parseFromString(page, "text/html").body.innerHTML;
  vi.stubGlobal("EventSource", Stream);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.stubGlobal("fetch", vi.fn(async (input: string, init?: RequestInit) => {
    const path = input.replace("/api/", "");
    if (init?.method === "POST") sent.push([path, typeof init.body === "string" ? JSON.parse(init.body) : init.body]);
    if (refused && path === "tasks") return new Response(JSON.stringify({ detail: refused }), { status: 409 });
    return new Response(JSON.stringify(answer(path)), { headers: { "Content-Type": "application/json" } });
  }));
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  location.hash = "#today";
  await import("../shell/main.js" as string);
  await waitFor(() => expect(q(".today-page .brain-slot")).not.toBeNull());
});

it("shows the first things with one step each, and ticks a task where it is", async () => {
  const text = q(".today-page").textContent!;
  for (const part of ["Paint the hull", "Send the offer", "Write to them", "Renewal on Friday", "Nothing changed in the last day.",
    "No meeting is written down for today.", "stay on this computer"]) expect(text).toContain(part);
  press("Mark done: Paint the hull");
  await waitFor(() => expect(act("tasks.set")).toMatchObject({ key: "note:n1:0", version: "v1", status: "done" }));
  fireEvent.change(q('[aria-label="Due day: Paint the hull"]'), { target: { value: "2026-02-01" } });
  await waitFor(() => expect(act("tasks.set")).toMatchObject({ key: "note:n1:0", due: "2026-02-01" }));
  fireEvent.change(q('[aria-label="Ask again: Send the offer"]'), { target: { value: "2026-01-20" } });
  await waitFor(() => expect(act("today.ask")).toEqual({ key: "claim:n2:send", day: "2026-01-20" }));
  press("Received: Send the offer");
  await waitFor(() => expect(act("today.received")).toEqual({ key: "claim:n2:send", received: true }));
});

it("never sends a draft, takes a line off, adds a task for a date, and stops and clears learning", async () => {
  await waitFor(() => expect(q('[aria-label="Write to them: Send the offer"]')).not.toBeNull());
  press("Write to them: Send the offer");
  await waitFor(() => expect(q("#dialog textarea")).not.toBeNull());
  expect(q("#dialog").textContent).toContain("Nothing is sent from here.");
  fireEvent.click(button("Close"));
  press("Not today: Paint the hull");
  await waitFor(() => expect(act("today.aside")).toMatchObject({ key: "note:n1:0", about: "note:n1" }));
  await waitFor(() => expect(q('[aria-label="Add a task: Renewal on Friday"]')).not.toBeNull());
  press("Add a task: Renewal on Friday");
  await waitFor(() => expect(last("tasks")).toEqual({ title: "Renewal on Friday", due: "2026-01-16" }));
  await waitFor(() => expect(button("Stop learning")).toBeDefined());
  fireEvent.click(button("Stop learning"));
  await waitFor(() => expect(act("today.learning")).toEqual({ on: false }));
  await waitFor(() => expect(button("Clear history")).toBeDefined());
  fireEvent.click(button("Clear history"));
  await waitFor(() => expect(act("today.clear")).toEqual({}));
});

it("has a page for the week, each line with its source", async () => {
  location.hash = "#today/week";
  await waitFor(() => expect(q(".today-page").textContent).toContain("We keep the supplier"));
  expect(q('[aria-label="Open the source: We keep the supplier"]')).not.toBeNull();
});

it("shows in the week what disagrees, both lines with their source, and leads to the choice", async () => {
  location.hash = "#today/week";
  await waitFor(() => expect(q(".today-page").textContent).toContain("Disagreeing"));
  expect(q('[aria-label="Open the source: The hull costs 40 euros"]').textContent).toBe("Offer");
  expect(q('[aria-label="Open the source: The hull costs 55 euros"]').textContent).toBe("Invoice");
  press("Choose: The hull costs 40 euros");
  await waitFor(() => expect(location.hash).toBe("#brain/records"));
});

it("waits for a whole year, and says what is still kept once learning is off", async () => {
  day.learning.on = false;
  workspace.revision += 1;
  location.hash = "#today";
  window.dispatchEvent(new HashChangeEvent("hashchange"));
  await waitFor(() => expect(q(".today-page").textContent).toContain("Start learning"));
  const text = q(".today-page").textContent!;
  expect(text).not.toContain("notes nothing");
  expect(text).toContain("still kept until Clear history");
  const before = sent.length;
  for (const field of ["Due day: Paint the hull", "Ask again: Send the offer"]) {
    fireEvent.change(q(`[aria-label="${field}"]`), { target: { value: "0202-02-01" } });
  }
  await new Promise((done) => setTimeout(done, 20));
  expect(sent.slice(before).filter(([to]) => /tasks\.set|today\.ask/.test(to))).toEqual([]);
});

it("saves a typed day once, when the field is left, and not after its first digit", async () => {
  location.hash = "#today";
  await waitFor(() => expect(q('[aria-label="Due day: Paint the hull"]')).not.toBeNull());
  await new Promise((done) => setTimeout(done, 20));
  const field = q('[aria-label="Due day: Paint the hull"]') as HTMLInputElement;
  const before = sent.length;
  const saves = () => sent.slice(before).filter(([to]) => to.endsWith("tasks.set"));
  fireEvent.keyDown(field, { key: "2" });
  fireEvent.change(field, { target: { value: "2026-02-02" } });
  // Something else changing meanwhile does not paint over the half typed day.
  field.focus();
  const { draw } = await import("../shell/state.js" as string);
  draw();
  expect(field.isConnected).toBe(true);
  fireEvent.keyDown(field, { key: "8" });
  fireEvent.change(field, { target: { value: "2026-02-28" } });
  expect(saves()).toEqual([]);
  fireEvent.focusOut(field);
  await waitFor(() => expect(saves()).toHaveLength(1));
  expect(saves()[0][1]).toMatchObject({ due: "2026-02-28" });
});

it("shows what waits once, and opens a task in one small form that saves what is left", async () => {
  const given = { key: "task:t9", from: "task", title: "Collect references", done: false, due: "2026-01-08", owner: "Priya",
    priority: "medium", store: "task", source: "t9", sourceTitle: "Tasks", version: "a1" };
  const asked = { id: "j1", kind: "job", status: "waiting", wait: "approval", owner: workspace.actor, agentName: "Mercury",
    prompt: "Send the figures", updated: 1 };
  workspace.entries.push(asked);
  workspace.inbox.ids = ["j1"];
  Object.assign(day, { given: [given], byYou: [] });
  day.first = [line({ key: "needs:j1", source: "j1", store: "needs", step: "decide", text: "Approval · Mercury" })] as never;
  workspace.revision += 1;
  location.hash = "#today";
  await waitFor(() => expect(button("Clear history")).toBeDefined());
  // Any change reads the workspace and the day again.
  fireEvent.click(button("Clear history"));
  await waitFor(() => expect(q(".today-page").textContent).toContain("Given to others"));
  const page = q(".today-page");
  expect(page.textContent).toContain("Most pressing");
  expect(page.textContent).not.toContain("Needs you");
  expect(page.querySelectorAll(".ticket")).toHaveLength(1);
  expect(page.textContent).toContain("Priya");

  press("Edit: Collect references");
  await waitFor(() => expect(q('#dialog [name="title"]')).not.toBeNull());
  const title = q('#dialog [name="title"]') as HTMLInputElement;
  fireEvent.input(title, { target: { value: "Collect two references" } });
  expect(sent.filter(([to]) => to === "tasks")).toHaveLength(1);
  fireEvent.focusOut(title);
  await waitFor(() => expect(last("tasks")).toEqual({ id: "t9", version: "a1", title: "Collect two references" }));
  fireEvent.click(button("Done"));
  await waitFor(() => expect(q("#dialog").children).toHaveLength(0));
});

it("keeps the typed words on screen when a task's save is refused", async () => {
  press("Edit: Collect references");
  await waitFor(() => expect(q('#dialog [name="title"]')).not.toBeNull());
  const title = q('#dialog [name="title"]') as HTMLInputElement;
  refused = "This task changed elsewhere.";
  const before = sent.filter(([to]) => to === "tasks").length;
  fireEvent.input(title, { target: { value: "Ask both referees by phone" } });
  fireEvent.focusOut(title);
  fireEvent.click(button("Done"));
  await waitFor(() => expect(sent.filter(([to]) => to === "tasks").length).toBeGreaterThan(before));
  await new Promise((done) => setTimeout(done, 100));
  expect((q('#dialog [name="title"]') as HTMLInputElement | null)?.value).toBe("Ask both referees by phone");
});
