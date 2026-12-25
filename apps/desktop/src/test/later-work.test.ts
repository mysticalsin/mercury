/// <reference types="vite/client" />
// What a person sees of work that repeats and waits: Needs you, a sleeping run, a schedule proposed
// from one sentence, the calendar address and the question field on the Canvas.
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
const me = workspace.actor;
const entry = (kind: string, id: string, more: object) => ({
  kind, id, workspace: "studio", owner: me, scope: "private", version: 1,
  created: Date.now() - 1000, updated: Date.now() - 1000, ...more,
});
const run = (id: string, more: object) => entry("job", id, {
  thread: "main", agent: "mercury", agentName: "Mercury", status: "completed", prompt: id, result: "", steps: [],
  attachments: [], citations: [], wait: "", model: "Local tools", location: "Local", permission: "Ask me first",
  started: 1, ended: Date.now() - 100_000, ...more,
});
const plan = (id: string, name: string, more: object) => entry("schedule", id, {
  name, prompt: "/today", agent: "mercury", room: "", thread: "main", model: "", frequency: "Daily", at: "09:00",
  days: [], interval: 1, endHour: 20, monthDay: 1, onDate: "", enabled: true, away: "Wait", zone: "UTC",
  next: Date.now() + 100_000, last: "", reason: "", gaps: [], ...more,
});
workspace.entries.push(
  entry("notice", "failed:r1", { about: "failed", job: "r1", schedule: "broken", agent: "mercury",
    title: "Rounds failed", detail: "/today" }),
  entry("todo", "call", { title: "Call the bank", type: "todo", state: "open", available: true, agent: "mercury",
    thread: "main", text: "", note: "", work: "", due: "" }),
  entry("todo", "owed", { title: "Send the offer", type: "mine", state: "open", available: true, agent: "mercury",
    thread: "main", text: "", note: "", work: "", due: "2026-01-01" }),
  run("napping", { status: "waiting", wait: "sleep", question: "Sleeps until you write in this chat",
    sleep: { on: "reply", until: Date.now() + 86_400_000 } }),
  run("r1", { status: "failed", schedule: "broken" }),
  run("asking", { status: "waiting", wait: "question", question: "Which list?" }),
  plan("broken", "Rounds", { last: "r1" }),
  plan("gone", "Digest", { reason: "Mercury was closed." }),
  plan("off", "Weekly", { enabled: false }),
);
workspace.inbox = { ids: ["failed:r1", "asking", "owed", "call"], version: 0, expires: 0, learned: false, marks: { hidden: [], pinned: [] } };
workspace.member.layout = [{ name: "Needs you", width: 6, height: 2 }, { name: "Ask", width: 6, height: 2 }];

const sent: [string, any][] = [];
function answer(path: string): unknown {
  if (path === "session") return fixture.session;
  if (path === "w/studio") return workspace;
  if (path === "w/studio/org") return { past: [] };
  if (path === "w/studio/revision") {
    return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 };
  }
  if (path === "w/studio/action/calendar.link") return { path: "/calendar/abc123.ics" };
  if (path === "w/studio/action/job.send") {
    const asked = run("asked", { prompt: "What is due?", result: "Two things." });
    workspace.entries.push(asked);
    workspace.revision += 1;
    return asked;
  }
  return {};
}

const $ = (selector: string) => document.querySelector<HTMLElement>(selector)!;
const dialog = () => $("#dialog[open]");
const press = (name: string | RegExp, scope: HTMLElement = document.body) =>
  fireEvent.click(within(scope).getByRole("button", { name }));
const go = async (hash: string) => {
  location.hash = hash;
  window.dispatchEvent(new HashChangeEvent("hashchange"));
};
const action = (name: string) => sent.filter(([path]) => path === "w/studio/action/" + name).map(([, body]) => body);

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
  location.hash = "#canvas";
  await import("../shell/main.js" as string);
  await waitFor(() => expect($(".needs-first")).not.toBeNull());
}, 60_000);

afterAll(async () => {
  const { s } = await import("../shell/state.js" as string);
  s.closed = true;
});

it("the first entry says what to do, and what can wait is folded under Later", () => {
  expect($(".needs-first")).toHaveTextContent("First: Retry the run, or open it to see what failed.");
  expect($(".needs-first")).toHaveTextContent("Rounds failed");
  expect($(".needs-later summary")).toHaveTextContent("Later · 1");
  expect($(".needs-later")).toHaveTextContent("Call the bank");
  expect($(".attention-tickets")).not.toHaveTextContent("Sleeps until");
});

it("an entry is put off from its menu and can be taken back", async () => {
  press("Options for this entry", $(".needs-first"));
  const menu = await waitFor(() => {
    expect($("#popover")).not.toBeNull();
    return $("#popover");
  });
  for (const name of [/Retry the run/, /Done/, /Dismiss/, /Hand to an agent/, /Next week/, /Pin to the top/, /Open where it came from/]) {
    within(menu).getByRole("menuitem", { name });
  }
  fireEvent.click(within(menu).getByRole("menuitem", { name: /Tomorrow/ }));
  await waitFor(() => expect(action("attention.set")[0]).toMatchObject({ id: "failed:r1", choice: "tomorrow" }));
  fireEvent.click(await within($("#alerts")).findByRole("button", { name: "Undo" }));
  await waitFor(() => expect(action("attention.set")[1]).toMatchObject({ id: "failed:r1", choice: "restore" }));
});

it("an overdue promise can be put off, dismissed, pinned and opened from its menu", async () => {
  const button = () => $('.attention-tickets [data-cmd="task-options"][data-key^="owed|"]');
  await waitFor(() => expect(button()).not.toBeNull());
  fireEvent.click(button());
  await waitFor(() => expect($("#popover")).not.toBeNull());
  for (const name of [/Mark done/, /Next week/, /Dismiss/, /Pin to the top/, /Open in chat/]) {
    within($("#popover")).getByRole("menuitem", { name });
  }
  expect($("#popover")).not.toHaveTextContent("Delegate");
  fireEvent.click(within($("#popover")).getByRole("menuitem", { name: /Remind me tomorrow/ }));
  await waitFor(() => expect(action("todo.decide")[0]).toMatchObject({ id: "owed", choice: "tomorrow" }));
});

it("a request can be refused from its menu, after a yes", async () => {
  fireEvent.click($('[data-cmd="needs-menu"][data-key="asking"]'));
  await waitFor(() => expect($("#popover")).not.toBeNull());
  fireEvent.click(within($("#popover")).getByRole("menuitem", { name: /Say no/ }));
  await waitFor(() => expect(dialog()).toHaveTextContent("Which list?"));
  expect(action("job.respond")).toEqual([]);
  press("Say no", dialog());
  await waitFor(() => expect(action("job.respond")[0]).toEqual({ id: "asking", version: 1, choice: "deny" }));
});

it("a question on the Canvas goes through the chat and is answered in place", async () => {
  const widget = () => $('[data-widget="Ask"]');
  fireEvent.input(within(widget()).getByRole("textbox", { name: "Ask Mercury" }), { target: { value: "What is due?" } });
  press("Ask", widget());
  await waitFor(() => expect(widget()).toHaveTextContent("Two things."));
  expect(action("job.send")[0]).toEqual({ thread: "main", prompt: "What is due?" });
  within(widget()).getByRole("button", { name: "Open chat" });
});

it("a sleeping run says until when and can be woken or stopped", async () => {
  await go("#agents/mercury/main");
  const card = await waitFor(() => {
    expect($("[data-sleep]")).not.toBeNull();
    return $("[data-sleep]");
  });
  expect(card).toHaveTextContent("Sleeps until you write in this chat. At the latest until ");
  within(card).getByRole("button", { name: "Stop" });
  // Opening the chat draws it again, so the button is taken from the page as it is now.
  press("Wake now", $("[data-sleep]"));
  await waitFor(() => expect(action("job.wake")[0]).toEqual({ id: "napping", version: 1 }));
});

it("a sleeping run is not counted as waiting for its person", async () => {
  await go("#brain/org");
  await waitFor(() => expect($(".org-card .pill")).toHaveTextContent("1 waiting"));
});

it("a schedule's state reads the same in every place", async () => {
  const { scheduleState } = await import("../shell/schedule-details.js" as string);
  const { s } = await import("../shell/state.js" as string);
  expect(scheduleState(s.objects.get("broken"))).toBe("Stuck");
  expect(scheduleState(s.objects.get("gone"))).toBe("Missed while the Mac was off");
  expect(scheduleState(s.objects.get("off"))).toBe("Paused");
});

it("one sentence proposes a schedule with a reason for each part, and all of it can be changed", async () => {
  const { fire } = await import("../shell/ui.js" as string);
  await fire("schedule-new", "");
  fireEvent.input(within(dialog()).getByRole("textbox", { name: "Describe it in one sentence" }), {
    target: { value: "Every weekday at 8 check https://site.invalid/news for new prices and ask me first" },
  });
  press("Fill in", dialog());
  const why = await waitFor(() => {
    expect($(".schedule-why")).not.toBeNull();
    return $(".schedule-why");
  });
  expect(why).toHaveTextContent("The time you wrote, in your time zone.");
  expect(why).toHaveTextContent("The agent’s own, as you named no other.");
  expect(why).toHaveTextContent("Cost · No model charge");
  expect(why).toHaveTextContent("You asked to be asked.");
  const field = (name: string) => dialog().querySelector<HTMLInputElement>(`[name="${name}"]`)!;
  expect(field("at").value).toBe("08:00");
  expect(field("lookPage").value).toBe("https://site.invalid/news");
  fireEvent.input(field("at"), { target: { value: "09:30" } });
  press("Create schedule", dialog());
  await waitFor(() => expect(action("schedule.save")[0]).toMatchObject({
    at: "09:30", frequency: "Weekdays", ask: true, look: true, fullDaily: false, perDay: 0, model: "",
    sources: [{ kind: "page", address: "https://site.invalid/news" }],
  }));
  for (const key of ["describe", "lookPage", "lookKnowledge"]) expect(action("schedule.save")[0]).not.toHaveProperty(key);
});

it("a one-time schedule runs late rather than never, unless the person says otherwise", async () => {
  const { fire } = await import("../shell/ui.js" as string);
  await fire("schedule-new", "");
  const field = (name: string) => dialog().querySelector<HTMLInputElement>(`[name="${name}"]`)!;
  fireEvent.change(field("frequency"), { target: { value: "Once" } });
  expect(field("away").value).toBe("Wait");
  fireEvent.change(field("frequency"), { target: { value: "Daily" } });
  expect(field("away").value).toBe("Skip");
  fireEvent.input(field("describe"), { target: { value: "Once on 2030-01-05 at 9 remind me to call" } });
  press("Fill in", dialog());
  await waitFor(() => expect(field("frequency").value).toBe("Once"));
  expect(field("away").value).toBe("Wait");
});

it("the calendar address is shown once, with who can read it", async () => {
  await go("#settings/general");
  const { fire } = await import("../shell/ui.js" as string);
  await fire("calendar-new", "");
  expect(dialog()).toHaveTextContent("Only calendar apps on this Mac can read it");
  expect(within(dialog()).getByRole("textbox", { name: "Address" })).toHaveValue(location.origin + "/calendar/abc123.ics");
});
