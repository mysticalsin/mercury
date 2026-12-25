/// <reference types="vite/client" />
// The pages of a server in the browser of a phone: each thing a person does there, by touch, in a dark and a light look.
import { fireEvent, waitFor, within } from "@testing-library/react";
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

class Stream extends EventTarget {
  static CLOSED = 2;
  readyState = 0;
  close() {}
}

const data = structuredClone(fixture.workspace) as any;
const session = structuredClone(fixture.session) as any;
session.server = { name: "Acme server", owner: false };
session.local = { id: "s1", epoch: "s1", port: null };
session.capabilities.desk = false;

const main = data.entries.find((e: any) => e.kind === "thread" && e.type === "main");
const asks = {
  kind: "job", id: "refund", workspace: "studio", owner: data.actor, scope: "private", version: 1, created: 1, updated: 1,
  thread: main.id, room: "", agent: main.target, agentName: "Mercury", status: "waiting", wait: "approval", prompt: "Refund the order",
  question: "Refund in Shop?", result: "", steps: [], attachments: [], citations: [], model: "Ollama", location: "Server",
  permission: "Ask me first", decision: "", modelCall: { name: "shop__refund", to: "Shop" },
  proposal: { tool: "shop__refund", name: "Shop · refund", text: "amount: 40", verb: "Refund 40" },
};
const task = { key: "note:n1:0", from: "note", title: "Paint the hull", done: false, status: "todo", due: "", owner: "", source: "n1", sourceTitle: "Yard", version: "v1" };
const today = {
  date: "2026-01-10", first: [], tasks: [], moreTasks: 0, theirs: [], unattended: [], changed: [], learning: { on: false, remembered: 0 },
  meetings: [{ key: "meeting:m1", text: "Review with the yard at 10:00", store: "meeting", source: "m1", sourceTitle: "Yard", date: "2026-01-10" }],
};

const sent: [string, any][] = [];
const posted = (path: string) => sent.filter(([to]) => to === path).map(([, body]) => body);
const act = (op: string) => posted("w/studio/action/" + op);

function answer(path: string): unknown {
  if (path === "session") return session;
  if (path === "w/studio") return structuredClone(data);
  if (path === "w/studio/revision") return { workspace: data.revision, user: data.userRevision, archive: { state: "none" }, listener: "s1" };
  if (path === "catalog") return { discoveryRules: [], agents: [], teams: [], skills: [], apps: [], areas: {}, kinds: [], faces: [] };
  if (path === "overview") return { workspace_path: "/srv/notes", device_name: "Server", manifest: {}, notes: [], tasks: [], meetings: [], orbs: [], folders: [], smart_folders: [], trash: [], views: [], insights: { insights: [] } };
  if (path === "privacy") return { modelMode: "cloud_enabled" };
  if (path === "changes") return { revision: 1 };
  if (path.startsWith("search?")) return { results: [{ kind: "note", id: "n7", title: "Tide table", passage: "" }] };
}

// What the browser of a phone says about itself.
let height = 700;
// How long the server takes to read the page of a link.
let reading: Promise<void> | undefined;
const sight = Object.defineProperty(Object.assign(new EventTarget(), { scale: 1 }), "height", { get: () => height });

const q = <T extends Element = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const tap = (element: Element) => fireEvent.click(element);
const named = (name: string | RegExp, box: Element = document.body) => within(box as HTMLElement).getByRole("button", { name });
const modal = () => q<HTMLDialogElement>("#dialog");
/** A press is answered a moment later, so what it opens is waited for. */
const there = <T extends Element = HTMLElement>(selector: string) => waitFor(() => q<T>(selector) ?? expect.fail(selector));
const open = () => q("#app").classList.contains("show-list");
let refresh: () => Promise<void>;

async function go(hash: string) {
  const { navigate } = await import("../shell/state.js" as string);
  // A new address is heard a moment later, and closes what was open then.
  const moved = location.hash === "#" + hash ? null : new Promise((done) => window.addEventListener("hashchange", done, { once: true }));
  navigate(hash);
  await moved;
}
/** The rail lies behind the button of the header, and a tap in it closes it again. */
async function rail(name: string) {
  tap(named(/^Show the (list|menu)$/));
  await waitFor(() => expect(open()).toBe(true));
  tap(named(name, q(".nav-rail")));
  await waitFor(() => expect(open()).toBe(false));
}
async function show(records: object[], needs: string[] = []) {
  data.revision += 1;
  data.entries = [...structuredClone(fixture.workspace.entries), ...structuredClone(records)];
  data.inbox = { ...data.inbox, ids: needs };
  await refresh();
}

beforeAll(async () => {
  document.body.innerHTML = page.split("<body>")[1].split("<script")[0];
  vi.stubGlobal("EventSource", Stream);
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  vi.stubGlobal("matchMedia", (query: string) => ({ matches: query.includes("max-width:760px"), addEventListener() {} }));
  vi.stubGlobal("visualViewport", sight);
  vi.stubGlobal("scrollTo", () => {});
  vi.stubGlobal("PointerEvent", MouseEvent);
  // jsdom has no layout, and an answer is only offered once all of the request is in sight.
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 100 });
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    const path = url.replace("/api/", "");
    if (init?.method === "POST") {
      sent.push([path, JSON.parse(String(init.body))]);
      if (path === "w/studio/action/today.read") return Response.json(today);
      if (path === "w/studio/action/tasks.list") return Response.json({ tasks: [task] });
      if (path === "capture") {
        const big = "big.jpg is larger than 10 MB, which is the most a note can hold.";
        if (JSON.parse(String(init.body)).name === "big.jpg") return Response.json({ message: "Nothing was saved. " + big, notes: [], already: 0, refused: [big] });
        return Response.json({ message: "Kept in Inbox.", notes: [{ id: "n9", title: "Kept" }], already: 0, refused: [] });
      }
      if (path === "capture/link") {
        await reading;
        return Response.json({ message: "Link kept.", page: { read: true }, note: { id: "n9" } });
      }
      return Response.json({ previous: {}, saved: {} });
    }
    const body = answer(path);
    return body ? Response.json(body) : Response.json({ detail: "Not here." }, { status: 404 });
  });
  location.hash = "#canvas";
  await import("../shell/main.js" as string);
  refresh = (await import("../shell/state.js" as string)).refresh;
  await waitFor(() => expect(q(".nav-rail")).not.toBeNull());
}, 60_000);

afterAll(async () => {
  const { s } = await import("../shell/state.js" as string);
  s.closed = true;
  delete (HTMLElement.prototype as any).clientHeight;
});

beforeEach(async () => {
  const { dismiss } = await import("../shell/ui.js" as string);
  dismiss();
  sent.length = 0;
});

describe.each(["Graphite", "Light"])("on a phone in the %s look", (look) => {
  beforeAll(async () => {
    data.personal.look = look;
    await show([]);
    expect(document.documentElement.dataset.look).toBe(look);
  });

  it("opens the list and the rail over the page and closes them by a tap beside them", async () => {
    await go("agents");
    tap(named("Show the list"));
    await waitFor(() => expect(open()).toBe(true));
    expect(q(".side-list .roster")).not.toBeNull();
    tap(q(".work-area"));
    await waitFor(() => expect(open()).toBe(false));
  });

  it("writes in a chat", async () => {
    await go("agents");
    await waitFor(() => expect(q(".composer textarea")).not.toBeNull());
    fireEvent.input(q(".composer textarea"), { target: { value: "Where is the offer?" } });
    tap(named("Send", q(".composer")));
    await waitFor(() => expect(act("job.send")[0]).toMatchObject({ thread: main.id, prompt: "Where is the offer?" }));
  });

  it("finds what waits from the header and says yes and no to it", async () => {
    for (const [answerWith, choice] of [["Refund 40", "approve"], ["No", "deny"]]) {
      sent.length = 0;
      await go("today");
      await show([asks], ["refund"]);
      tap(named("1 needs you", q(".top")));
      await waitFor(() => expect(modal().open).toBe(true));
      tap(await waitFor(() => q('#dialog [data-cmd="job"]') ?? expect.fail(modal().textContent!.slice(0, 300) + location.hash)));
      const card = await waitFor(() => q('.transcript [data-decision="refund|1"]') ?? expect.fail("no card"));
      expect(card.textContent).toContain("amount: 40");
      tap(named(answerWith, card));
      await waitFor(() => expect(act("job.respond")[0]).toMatchObject({ id: "refund", version: 1, choice }));
    }
    await show([]);
  });

  it("searches from the header and opens what was found", async () => {
    await go("today");
    tap(named(/Search or ask/, q(".top")));
    fireEvent.input(await there("#dialog input[name=term]"), { target: { value: "tide" } });
    const found = await waitFor(() => named(/Tide table/, modal()));
    tap(found);
    await waitFor(() => expect(location.hash).toBe("#mind/notes/open:n7"));
  });

  it("asks Mercury from the search field", async () => {
    await go("today");
    tap(named(/Search or ask/, q(".top")));
    fireEvent.input(await there("#dialog input[name=term]"), { target: { value: "What is due?" } });
    tap(await waitFor(() => named(/Ask Mercury about/, modal())));
    await waitFor(() => expect(act("job.send")[0]).toMatchObject({ prompt: "What is due?" }));
  });

  it("keeps words and a photo from the camera", async () => {
    tap(named("Quick capture", q(".top")));
    const photo = await there<HTMLInputElement>("#dialog input[name=photo]");
    expect(photo.getAttribute("capture")).toBe("environment");
    expect(photo.accept).toBe("image/*");
    fireEvent.input(q("#dialog textarea"), { target: { value: "Order sailcloth" } });
    Object.defineProperty(photo, "files", { configurable: true, value: [new File(["sail"], "sail.jpg", { type: "image/jpeg" })] });
    tap(named("Save", modal()));
    await waitFor(() => expect(modal().open).toBe(false));
    expect(posted("capture")).toEqual([
      { text: "Order sailcloth", folder: "" },
      { name: "sail.jpg", contentBase64: btoa("sail"), folder: "" },
    ]);
    expect(q("#alerts").textContent).toContain("Kept in Inbox.");
  });

  it("stays open with a file that was not kept, and says why", async () => {
    tap(named("Quick capture", q(".top")));
    const photo = await there<HTMLInputElement>("#dialog input[name=photo]");
    fireEvent.input(q("#dialog textarea"), { target: { value: "Order sailcloth" } });
    Object.defineProperty(photo, "files", { configurable: true, value: [new File(["sail"], "big.jpg", { type: "image/jpeg" })] });
    tap(named("Save", modal()));
    await waitFor(() => expect(q("#dialog .form-error").textContent).toContain("big.jpg is larger than 10 MB"));
    // The words were kept, so it is not said that nothing was.
    expect(q("#dialog .form-error").textContent).not.toContain("Nothing was saved");
    expect(modal().open).toBe(true);
    expect(q<HTMLInputElement>("#dialog input[name=photo]").files).toHaveLength(1);
    expect(q<HTMLTextAreaElement>("#dialog textarea").value).toBe("");
  });

  it("takes no words while a link is being saved, as they would be lost", async () => {
    let read = () => {};
    reading = new Promise((done) => (read = done));
    tap(named("Quick capture", q(".top")));
    const words = await there<HTMLTextAreaElement>("#dialog textarea");
    fireEvent.input(words, { target: { value: "https://example.com/tide" } });
    tap(named("Save", modal()));
    await waitFor(() => expect(posted("capture/link")).toHaveLength(1));
    expect(words.readOnly).toBe(true);
    read();
    await waitFor(() => expect(modal().open).toBe(false));
  });

  it("says that there is nothing to keep", async () => {
    tap(named("Quick capture", q(".top")));
    await there("#dialog textarea");
    tap(named("Save", modal()));
    await waitFor(() => expect(modal().textContent).toContain("There is nothing to save yet."));
    expect(posted("capture")).toEqual([]);
  });

  it("shows today's meetings, reached through the rail", async () => {
    await go("canvas");
    await rail("Today");
    await waitFor(() => expect(q(".today-page").textContent).toContain("Review with the yard at 10:00"));
  });

  it("ticks a task, reached through the rail", async () => {
    await go("canvas");
    await rail("Mercury mind");
    tap(named("Show the list"));
    await waitFor(() => expect(open()).toBe(true));
    tap(named("Tasks", q(".side-list")));
    await waitFor(() => expect(open()).toBe(false));
    const box = await waitFor(() => q<HTMLInputElement>('.mind input[type="checkbox"]') ?? expect.fail("no task"), { timeout: 20_000 });
    tap(box);
    await waitFor(() => expect(act("tasks.set")[0]).toMatchObject({ key: "note:n1:0", version: "v1", status: "done" }));
  });
});

it("gives the page only the height that the keyboard leaves", async () => {
  height = 380;
  sight.dispatchEvent(new Event("resize"));
  expect(document.documentElement.style.getPropertyValue("--visible-height")).toBe("380px");
  // Enlarged by two fingers, the page stays as it was.
  Object.assign(sight, { scale: 2 });
  height = 100;
  sight.dispatchEvent(new Event("resize"));
  expect(document.documentElement.style.getPropertyValue("--visible-height")).toBe("380px");
});
