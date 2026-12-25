/// <reference types="vite/client" />
// The Settings pages in the real shell, against a small server that keeps what was saved.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterAll, beforeAll, beforeEach, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

class Stream extends EventTarget {
  static CLOSED = 2;
  readyState = 0;
  close() {}
}

const start = structuredClone(fixture);
const workspace = structuredClone(start.workspace) as any;
const session = structuredClone(start.session) as any;
const entries = () => workspace.entries as Record<string, any>[];
const sent: [string, any][] = [];
const posted = (path: string) => sent.filter(([to]) => to === path).map(([, body]) => body);
const saved = () => posted("w/studio/action/settings").map((body) => body.values);

const stored = () => ({
  count: 12, measured: Date.now(), revision: workspace.revision, total: 4096, free: 2_000_000_000,
  sizes: { uploads: 1000, library: 1000, chats: 1000, brain: 500, imports: 0, revisions: 500, other: 96 },
});
let peers = [{ id: 1, port: 47911, active: Date.now(), here: true }, { id: 2, port: 47912, active: Date.now(), here: false }];
let removal: any;
let found = ["Local tools"];
let locked = true;

const link = { id: "c1", name: "Ledger", kind: "server", status: "connected", where: "mcp.invalid", agents: 0, blocked: false };
let links: (typeof link)[] = [];
const tool = (name: string, risk: string) => ({ name: "ledger__" + name, tool: name, description: "", risk, on: true, pin: name });
const detail = { connection: link, agents: [], problem: null, tools: [tool("look", "read"), tool("add", "write")] };

function touch() {
  workspace.revision += 1;
}

function act(name: string, data: any) {
  if (name === "settings") {
    const target = workspace[data.group];
    const before = Object.fromEntries(Object.keys(data.values).map((key) => [key, target[key]]));
    if (data.previous && Object.entries(data.previous).some(([key, value]) => JSON.stringify(target[key]) !== JSON.stringify(value)))
      return new Response(JSON.stringify({ detail: "This changed in another window." }), { status: 409 });
    Object.assign(target, data.values);
    touch();
    return Response.json({ previous: before, saved: data.values });
  }
  if (name === "notch.remind") {
    workspace.notch = { ...workspace.notch, reminded: [...workspace.notch.reminded, data.id] };
    touch();
    return Response.json({ claimed: true });
  }
  if (name === "workspace.rename") {
    workspace.name = data.name;
    touch();
  }
  if (name === "people.shared") {
    const none = { count: 0, names: [] };
    const shared = { rooms: none, agents: none, pages: none, schedules: none, files: none, other: none, theirs: none };
    return Response.json({ address: data.address, takers: [workspace.actor], shared });
  }
  return Response.json({});
}

function answer(path: string): unknown {
  if (path === "catalog")
    return { discoveryRules: [], agents: [], teams: [], skills: [], apps: [], areas: {}, kinds: [], faces: [] };
  if (path === "session") return session;
  if (path === "w/studio") return structuredClone(workspace);
  if (path === "w/studio/revision")
    return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 };
  if (path === "w/studio/storage") return stored();
  if (path === "w/other") return { ...structuredClone(workspace), id: "other", name: "Harbor" };
  if (path === "w/other/revision")
    return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 };
  if (path === "computer") return { folders: {}, saveFolders: [], toolUrls: [], restartNeeded: false };
  if (path === "account/sessions") return peers;
  if (path === "account/removal") return removal;
  if (path === "invitations/third") return {};
  if (path === "account/sign-out") return { ended: 1 };
  if (path === "tidy") return { moves: [], skipped: [], canUndo: false };
  if (path === "connections") return { connections: links, pending: [], onDeviceOnly: false };
  if (path === "connections/c1" || path === "connections/c1/check") return detail;
  if (path === "connections/c1/tools") return detail;
  if (path === "connections/server") return { connection: links[0] };
  if (path === "apps") return { apps: [], onDeviceOnly: false };
  if (path === "exports") return { id: "x1", state: "queued" };
  if (path === "models") return { status: "none", available: [], missing: [], models: found };
  if (path === "model-setup") return { keys: [], others: [], onDeviceOnly: locked };
  if (path === "model-setup/programs") return { programs: [] };
  if (path === "privacy") return { modelMode: locked ? "on_device_only" : "cloud_enabled", managed: false };
}

const q = <T extends Element = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const all = <T extends Element = HTMLElement>(selector: string) => [...document.querySelectorAll<T>(selector)];
const main = () => q(".settings-page");
const modal = () => q<HTMLDialogElement>("#dialog");
const inDialog = () => within(modal());
const press = (name: string | RegExp, box: Element = main()) =>
  fireEvent.click(within(box as HTMLElement).getByRole("button", { name }));
const question = (id: string, wait: string, prompt: string) => ({
  kind: "job", id, thread: "main", agent: "mercury", lead: "mercury", agentName: "Mercury", owner: workspace.actor,
  workspace: "studio", version: 1, created: 1, updated: Date.now() - 180_000, prompt, status: "waiting", wait,
  question: prompt, result: "", steps: [], attachments: [], citations: [],
});

// Commands run a moment after the click, so menus and dialogs are waited for.
const shown = async () => {
  await waitFor(() => expect(modal().open).toBe(true));
  return inDialog();
};
const choose = async (name: string | RegExp) => {
  await waitFor(() => expect(document.querySelector("#popover")).not.toBeNull());
  fireEvent.click(within(q("#popover")).getByRole("menuitem", { name }));
};
const submit = async () => {
  await shown();
  fireEvent.submit(q("#dialog form"));
};
const key = (init: KeyboardEventInit, target: Element | Document = document.body) => fireEvent.keyDown(target, init);
const row = (title: string) => {
  const found = all(".settings-page .setting-row").find((el) => el.querySelector("h4")?.textContent === title);
  if (!found) throw new Error("No row " + title);
  return found;
};

async function go(route: string) {
  const { navigate } = await import("../shell/state.js" as string);
  navigate(route);
  await waitFor(() => expect(location.hash).toBe("#" + route));
  if (route.startsWith("settings/")) await waitFor(() => expect(main().dataset.section).toBe(route.split("/")[1]));
}

/** Something changed on the server. The window reads it at once. */
async function change(update: () => void) {
  update();
  touch();
  const { changed, s } = await import("../shell/state.js" as string);
  changed();
  await waitFor(() => expect(s.ws.revision).toBe(workspace.revision));
}

/** What a connected company will say: this Mercury runs on a server. */
async function onServer(yes: boolean) {
  session.server = yes ? { name: "Fern", owner: true } : null;
  const { refresh } = await import("../shell/state.js" as string);
  await refresh(true);
}

/** Waits until the switch or button shows the new value, so the next press cannot use a stale one. */
const pressed = (name: string, value = "true") =>
  waitFor(() => expect(within(main()).getByRole("button", { name })).toHaveAttribute("aria-pressed", value));
const switched = async (name: string, value: boolean) => {
  fireEvent.click(within(main()).getByRole("switch", { name }));
  await waitFor(() => expect(within(main()).getByRole("switch", { name })).toHaveAttribute("aria-checked", String(value)));
};

beforeAll(async () => {
  document.body.innerHTML = page.split("<body>")[1].split("<script")[0];
  vi.stubGlobal("EventSource", Stream);
  vi.stubGlobal("ResizeObserver", class {
    observe() {}
    disconnect() {}
  });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  vi.stubGlobal("PointerEvent", MouseEvent);
  document.body.setPointerCapture = () => {};
  document.body.hasPointerCapture = () => false;
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    const path = url.replace("/api/", "");
    if (init?.method === "POST") {
      const body = JSON.parse(String(init.body));
      sent.push([path, body]);
      if (path === "privacy") locked = body.modelMode === "on_device_only";
      if (path.startsWith("w/studio/action/")) return act(path.split("/").at(-1)!, body);
    }
    const body = answer(path);
    return body ? Response.json(body) : Response.json({ detail: "Not here." }, { status: 404 });
  });
  const lead = entries()[0];
  const thread = entries()[1];
  start.workspace.entries.push(
    { ...lead, id: "pilot", lead: false, name: "Pilot", version: 1 } as any,
    { ...thread, id: "thread-pilot", target: "pilot" } as any,
  );
  workspace.entries = structuredClone(start.workspace.entries);
  location.hash = "#settings/profile";
  await import("../shell/main.js" as string);
  await waitFor(() => expect(main()).not.toBeNull());
}, 60_000);

// The open window keeps asking for news. Stop it before the page goes.
afterAll(async () => {
  const { s } = await import("../shell/state.js" as string);
  s.closed = true;
});

beforeEach(async () => {
  const { dismiss } = await import("../shell/ui.js" as string);
  dismiss();
  await change(() => {
    Object.assign(workspace, structuredClone(start.workspace), { revision: workspace.revision });
  });
  q("#alerts").replaceChildren();
  sent.length = 0;
});

it("opens help, hiring, settings and agents from the keyboard, with Command or Control", async () => {
  await go("settings/appearance");
  key({ key: "/", metaKey: true });
  await waitFor(() => expect(modal()).toHaveTextContent("Keyboard shortcuts"));
  fireEvent.click(inDialog().getAllByRole("button", { name: "Close" }).at(-1)!);
  await waitFor(() => expect(modal().open).toBe(false));
  key({ key: "j", ctrlKey: true });
  await waitFor(() => expect(modal().open).toBe(true));
  await waitFor(() => expect(modal()).toHaveTextContent(/hire|New agent/i));
  press("Not now", modal());
  await waitFor(() => expect(modal().open).toBe(false));
  key({ key: ",", metaKey: true });
  await waitFor(() => expect(location.hash).toBe("#settings/profile"));
  key({ key: "2", metaKey: true });
  await waitFor(() => expect(location.hash).toBe("#agents/pilot"));
  key({ key: "1", ctrlKey: true });
  await waitFor(() => expect(location.hash).toBe("#agents/" + entries()[0].id));
});

it("saves the profile with its time zone, and asks before signing out", async () => {
  await go("settings/profile");
  press("Edit", row("Name"));
  await shown();
  fireEvent.input(inDialog().getByLabelText("Name"), { target: { value: "Test Pilot" } });
  fireEvent.input(inDialog().getByLabelText("What to call you"), { target: { value: "Sky" } });
  fireEvent.input(inDialog().getByLabelText("Role"), { target: { value: "Lead" } });
  fireEvent.change(inDialog().getByLabelText("Time zone"), { target: { value: "Asia/Tokyo" } });
  await submit();
  await waitFor(() => expect(row("Time zone")).toHaveTextContent("Asia/Tokyo"));
  expect(saved()).toEqual([{ name: "Test Pilot", nickname: "Sky", title: "Lead", zone: "Asia/Tokyo" }]);
  expect(row("Photo")).toHaveTextContent("Choose photo");
  expect(main()).toHaveTextContent("Activity in this workspace");
  for (const figure of ["Messages sent", "Active days", "Current streak", "Peak day", "Recorded tokens"])
    expect(main()).toHaveTextContent(figure);
  expect(main()).toHaveTextContent("Keyboard shortcuts");
  press("Sign out", row("Sign out"));
  await shown();
  expect(modal()).toHaveTextContent("Unsent chat drafts in those tabs will be cleared.");
  expect(posted("account/sign-out")).toEqual([]);
});

it("applies each Look, accent, app icon, agent colour and text size at once, and undoes the last", async () => {
  await go("settings/appearance");
  const html = document.documentElement;
  for (const look of ["Harbor", "Umber", "Dusk", "Light", "Graphite"]) {
    press(look);
    await pressed(look);
    expect(html.dataset.look).toBe(look);
  }
  press("Harbor");
  await pressed("Harbor");
  press("Undo", q("#saved-toast"));
  await pressed("Graphite");
  for (const accent of ["Iris", "Sky", "Lagoon", "Orchid", "Rose", "Steel", "Default"]) {
    press(accent + " accent");
    await pressed(accent + " accent");
  }
  press("Iris accent");
  await waitFor(() => expect(html.style.getPropertyValue("--accent")).toBe("#b4aaf9"));
  for (const icon of ["Paper", "Harbor", "Umber", "Dusk", "Sage", "Graphite"]) {
    press(icon + " app icon");
    await pressed(icon + " app icon");
  }
  press("Tinted");
  await waitFor(() => expect(html.dataset.tint).toBe("true"));
  press("Their own");
  await waitFor(() => expect(html.dataset.tint).toBe("false"));
  for (const [name, scale] of [["Smaller", "0.9"], ["Larger", "1.1"], ["Largest", "1.25"], ["Default", "1"]]) {
    press(name);
    await pressed(name);
    expect(html.style.getPropertyValue("--scale")).toBe(scale);
  }
  expect(main()).toHaveTextContent("This is how text looks at this size.");
});

it("searches settings by control name with slash and Enter, and lands on the control", async () => {
  await go("settings/profile");
  key({ key: "/" });
  const search = screen.getByRole("searchbox", { name: "Search settings" });
  expect(search).toHaveFocus();
  fireEvent.input(search, { target: { value: "noSuchSetting" } });
  expect(q(".setting-results")).toHaveTextContent("No matching settings.");
  key({ key: "Escape" }, search);
  expect(q(".setting-results").hidden).toBe(true);
  fireEvent.input(search, { target: { value: "Show steps" } });
  key({ key: "ArrowDown" }, search);
  expect(q(".setting-results button")).toHaveFocus();
  key({ key: "ArrowUp" }, document.activeElement!);
  expect(search).toHaveFocus();
  key({ key: "Enter" }, search);
  await waitFor(() => expect(location.hash).toMatch(/^#settings\/run\/\d+$/));
  await waitFor(() => expect(row("Show steps")).toHaveFocus());
  // Longer pages have section anchors, and scope is said beside the heading it applies to.
  expect(within(main()).getByRole("navigation", { name: "Sections" })).toHaveTextContent("In chats");
  expect(main()).toHaveTextContent("agents you have keep theirs");
  await switched("Show steps", true);
  press("Undo", q("#saved-toast"));
  await waitFor(() => expect(workspace.personal.steps).toBe(false));
});

it("does not undo over a newer change made elsewhere", async () => {
  await go("settings/appearance");
  press("Harbor");
  await pressed("Harbor");
  const undo = q("#saved-toast");
  expect(undo).toHaveTextContent("Look saved");
  await change(() => (workspace.personal.look = "Dusk"));
  press("Undo", undo);
  await waitFor(() => expect(q("#alerts")).toHaveTextContent("This changed in another window"));
  expect(workspace.personal.look).toBe("Dusk");
});

it("pauses notifications for an hour, until 9 tomorrow or until resumed, and keeps overnight quiet hours", async () => {
  await go("settings/notifications");
  const { tomorrowAtNine } = await import("../shell/time.js" as string);
  const { quietNow } = await import("../shell/notifications.js" as string);
  const pause = async (choice: string) => {
    press(/Not paused|Paused|Until /, row("Pause notifications"));
    await choose(choice);
    await waitFor(() => expect(posted("w/studio/action/settings").length).toBeGreaterThan(0));
  };
  const soon = Date.now() + 3_600_000;
  await pause("For an hour");
  await waitFor(() => expect(row("Pause notifications")).toHaveTextContent("Until "));
  expect(Math.abs(workspace.personal.pause - soon)).toBeLessThan(5000);
  sent.length = 0;
  await pause("Until tomorrow, 9 AM");
  await waitFor(() => expect(row("Pause notifications")).toHaveTextContent("Until tomorrow, 9:00 am"));
  expect(workspace.personal.pause).toBe(tomorrowAtNine());
  sent.length = 0;
  await pause("Until I turn them back on");
  await waitFor(() => expect(row("Pause notifications")).toHaveTextContent("Paused"));
  sent.length = 0;
  await pause("Resume");
  await waitFor(() => expect(row("Pause notifications")).toHaveTextContent("Not paused"));
  fireEvent.change(within(main()).getByLabelText("Quiet hours"), { target: { value: "Custom" } });
  await waitFor(() => expect(within(main()).getByLabelText("Start")).toBeInTheDocument());
  fireEvent.change(within(main()).getByLabelText("Start"), { target: { value: "23:00" } });
  await waitFor(() => expect(workspace.personal.quietStart).toBe("23:00"));
  fireEvent.change(within(main()).getByLabelText("End"), { target: { value: "06:30" } });
  await waitFor(() => expect(workspace.personal.quietEnd).toBe("06:30"));
  vi.useFakeTimers({ toFake: ["Date"] });
  const at = (hour: number, minute = 0) => {
    vi.setSystemTime(new Date(2026, 4, 5, hour, minute));
    return quietNow(workspace.personal);
  };
  expect([at(22, 59), at(23), at(2), at(6, 29), at(6, 30), at(12)]).toEqual([false, true, true, true, false, false]);
  vi.useRealTimers();
});

it("sets what every agent and one agent may interrupt for, with sound preview and count", async () => {
  await go("settings/notifications");
  const tones: number[] = [];
  vi.stubGlobal("AudioContext", class {
    state = "running";
    currentTime = 0;
    destination = {};
    createOscillator() {
      const wave = { frequency: { value: 0 }, connect: (next: any) => next, start: () => tones.push(wave.frequency.value), stop() {} };
      return wave;
    }
    createGain() {
      return { gain: { setValueAtTime() {}, exponentialRampToValueAtTime() {} }, connect: (next: any) => next };
    }
    close() {}
  });
  for (const level of ["Everything", "Nothing", "Needs you"]) {
    press(level);
    await pressed(level);
    expect(workspace.personal.notify).toBe(level);
  }
  press("Pick", row("Pick for another agent"));
  await choose("Pilot");
  const select = () => within(main()).getByLabelText("Notifications for Pilot") as HTMLSelectElement;
  await waitFor(() => expect(select()).toBeInTheDocument());
  fireEvent.change(select(), { target: { value: "Nothing" } });
  await waitFor(() => expect(workspace.member.notifyAgents).toEqual({ pilot: "Nothing" }));
  await waitFor(() => expect(select().disabled).toBe(false));
  press("Remove override");
  await waitFor(() => expect(within(main()).queryByLabelText("Notifications for Pilot")).toBeNull());
  fireEvent.change(within(main()).getByLabelText("Finish sound"), { target: { value: "Bright" } });
  await waitFor(() => expect(workspace.personal.finishSound).toBe("Bright"));
  press("Play");
  await waitFor(() => expect(tones).toEqual([880]));
  await switched("When you send or approve", true);
  await switched("Show count", false);
  await switched("Say what it’s about", true);
  press("Open", row("The notch"));
  await waitFor(() => expect(location.hash).toBe("#settings/notch"));
});

it("keeps the notch options off until the notch is shown, then sizes, tests and hides details", async () => {
  await go("settings/notch");
  const options = () => q<HTMLFieldSetElement>(".notch-adjust");
  expect(options().disabled).toBe(true);
  expect(all(".notch-previews .screen")).toHaveLength(2);
  await switched("Show the notch", true);
  expect(options().disabled).toBe(false);
  expect(q(".notch-trigger")).not.toBeNull();
  for (const [name, value] of [["Width", "130"], ["Height", "125"]]) {
    fireEvent.change(within(main()).getByRole("slider", { name }), { target: { value } });
    await waitFor(() => expect(q(".notch").getAttribute("style")).toContain(name === "Width" ? "369.2px" : "41.25px"));
  }
  press("Reset");
  await waitFor(() => expect([workspace.personal.notchWidth, workspace.personal.notchHeight]).toEqual([100, 100]));
  for (const name of ["Live in the notch", "Show answers as cards", "On displays without a notch", "Cards in the notch"])
    await switched(name, false);
  press("Send a test");
  await waitFor(() => expect(document.querySelector(".notch-content")).not.toBeNull());
  expect(q(".notch-content")).toHaveTextContent("Test notification");
  await switched("Hide details", true);
  await switched("On displays without a notch", true);
  fireEvent.click(q(".notch-trigger"));
  await waitFor(() => expect(document.querySelector(".notch-content")).toHaveTextContent("Details are hidden"));
  fireEvent.click(q(".notch-trigger"));
  await switched("Show the notch", false);
  expect(document.querySelector(".notch")).toBeNull();
});

it("chooses between the logo and Mercury's face for the notch at rest", async () => {
  await go("settings/notch");
  await change(() => Object.assign(workspace.personal, { notch: true }));
  const choices = within(within(main()).getByRole("group", { name: "At rest" })).getAllByRole("button");
  expect(choices.map((el) => el.textContent)).toEqual(["Logo", "Mercury"]);
  expect(choices[1]).toHaveAttribute("aria-pressed", "true");
  const face = q(".notch-trigger").innerHTML;
  fireEvent.click(choices[0]);
  await waitFor(() => expect(workspace.personal.rest).toBe("Logo"));
  await waitFor(() => expect(q(".notch-trigger").innerHTML).not.toBe(face));
});

it("changes, captures, switches off and restores the notch shortcut", async () => {
  await change(() => Object.assign(workspace.personal, { notch: true }));
  await go("settings/profile");
  press("Change");
  await shown();
  const form = () => q("#dialog form");
  const save = () => inDialog().getByRole("button", { name: "Save shortcut" }) as HTMLButtonElement;
  key({ key: "k", code: "KeyK", metaKey: true }, form());
  expect(form()).toHaveTextContent("This key already opens a workspace command.");
  expect(save().disabled).toBe(true);
  key({ key: "j", code: "KeyJ", ctrlKey: true, shiftKey: true }, form());
  expect(save().disabled).toBe(false);
  await submit();
  await waitFor(() => expect(workspace.personal.notchKey).toBe("Control+Shift+J"));
  await waitFor(() => expect(main()).toHaveTextContent("⌃ ⇧ J"));
  press("Use default");
  await waitFor(() => expect(workspace.personal.notchKey).toBe("Alt+Space"));
  await switched("Notch shortcut", false);
  await switched("Notch shortcut", true);
});

it("sets up the dock with Mercury first, pins in order, the edge, the size and the strip", async () => {
  await change(() => Object.assign(workspace.personal, { dock: true }));
  await go("settings/dock");
  const faces = () => all(".agent-dock .dock-face").map((el) => el.getAttribute("aria-label"));
  expect(faces()).toEqual(["Chat with Mercury"]);
  press("Add an agent to dock");
  await choose(/Pilot/);
  await waitFor(() => expect(faces()).toEqual(["Chat with Mercury", "Chat with Pilot"]));
  expect(q(".settings-page")).toHaveTextContent("Pilot");
  expect(within(main()).getByRole("button", { name: "Move up" })).toBeDisabled();
  press("Left");
  await waitFor(() => expect(q(".dock-assembly")).toHaveClass("left"));
  fireEvent.change(within(main()).getByLabelText("Dock size"), { target: { value: "125" } });
  await waitFor(() => expect(q(".dock-assembly").getAttribute("style")).toMatch(/--mag:\s*1\.25/));
  expect(all("[aria-label='Dock size'] option").map((el) => el.textContent)).toContain("160%");
  expect(row("Position")).toBeInTheDocument();
  expect(row("Display")).toBeInTheDocument();
  expect(row("Show a strip at the edge")).toHaveTextContent("Off");
  await switched("Hide when not in use", true);
  expect(q(".dock-assembly")).toHaveClass("auto-hide");
  await switched("Show a strip at the edge", false);
  expect(q(".dock-assembly")).not.toHaveClass("strip");
  await switched("Mark new replies", false);
  await switched("Show agents with new messages", false);
  press("Remove from dock");
  await waitFor(() => expect(faces()).toEqual(["Chat with Mercury"]));
  await switched("Show the agent dock", false);
  expect(document.querySelector(".agent-dock")).toBeNull();
});

it("moves through the dock by keyboard, reorders, moves it along the edge and by dragging", async () => {
  await change(() => {
    Object.assign(workspace.personal, { dock: true });
    workspace.member.pins = ["pilot", "scout"];
    const [lead, thread] = entries();
    entries().push({ ...lead, id: "scout", lead: false, name: "Scout" }, { ...thread, id: "thread-scout", target: "scout" });
  });
  await go("settings/dock");
  const dock = () => q(".agent-dock");
  const buttons = () => all<HTMLButtonElement>(".agent-dock button");
  buttons()[0].focus();
  key({ key: "ArrowDown" }, buttons()[0]);
  expect(buttons()[1]).toHaveFocus();
  key({ key: "End" }, buttons()[1]);
  expect(buttons().at(-1)).toHaveFocus();
  key({ key: "Home" }, document.activeElement!);
  expect(buttons()[0]).toHaveFocus();
  key({ key: "F10", shiftKey: true }, buttons()[1]);
  await waitFor(() => expect(q("#popover")).toHaveTextContent("Remove from dock"));
  key({ key: "Escape" }, q("#popover button"));
  expect(document.querySelector("#popover")).toBeNull();
  key({ key: "ArrowDown", altKey: true }, buttons()[1]);
  await waitFor(() => expect(workspace.member.pins).toEqual(["scout", "pilot"]));
  key({ key: "PageDown", altKey: true }, buttons()[0]);
  await waitFor(() => expect(workspace.personal.dockY).toBe(55));
  await waitFor(() => expect(dock()).toHaveAttribute("aria-busy", "false"));
  const pointer = (type: string, clientY: number) =>
    fireEvent(dock(), Object.assign(new MouseEvent(type, { bubbles: true, clientY }), { pointerId: 1, isPrimary: true }));
  pointer("pointerdown", 300);
  pointer("pointermove", 100);
  pointer("pointerup", innerHeight * 0.25);
  await waitFor(() => expect(workspace.personal.dockY).not.toBe(55));
});

it("marks a new reply on the dock and clears the dot for every window", async () => {
  await change(() => {
    Object.assign(workspace.personal, { dock: true });
    entries().push({
      kind: "job", id: "reply1", thread: "thread-pilot", agent: "pilot", agentName: "Pilot", owner: workspace.actor,
      workspace: "studio", version: 3, created: 1, updated: 50, ended: 50, prompt: "Hi", status: "completed",
      result: "Done", steps: [], attachments: [], citations: [],
    });
  });
  await go("settings/dock");
  // Not pinned, so it is there only while it has something new.
  const pilot = () => q(".agent-dock .dock-face[data-key=pilot]");
  expect(pilot()).toHaveClass("temporary");
  expect(pilot().querySelector(".new-dot")).not.toBeNull();
  fireEvent.contextMenu(pilot());
  await waitFor(() => expect(q("#popover")).toHaveTextContent("Keep on the dock"));
  fireEvent.click(within(q("#popover")).getByRole("menuitem", { name: /Mark as read/ }));
  await waitFor(() => expect(posted("w/studio/action/dock.read")).toEqual([{ replies: [{ id: "reply1", version: 3 }] }]));
  await change(() => (workspace.member.read = { "thread-pilot": 50 }));
  expect(document.querySelector(".dock-face[data-key=pilot]")).toBeNull();
});

it("sets the defaults for new agents and chats, and offers the calendar file", async () => {
  await go("settings/run");
  for (const effort of ["Low", "Medium", "High", "Auto"]) {
    press(effort);
    await pressed(effort);
  }
  expect(row("Thinks with")).toHaveTextContent("Local tools");
  expect(row("On this computer")).toHaveTextContent("3");
  press("⌘ Enter");
  await pressed("⌘ Enter");
  await switched("Show steps", true);
  press("Your browser");
  await pressed("Your browser");
  expect(within(row("In your calendar")).getByRole("link", { name: "Export .ics" }))
    .toHaveAttribute("href", "/api/w/studio/schedules.ics");
});

it("renames the workspace on blur with Undo, and lets only the owner delete it after typing its name", async () => {
  await go("settings/workspace");
  const name = () => within(main()).getByLabelText("Workspace name") as HTMLInputElement;
  fireEvent.change(name(), { target: { value: "North" } });
  await waitFor(() => expect(q("#alerts")).toHaveTextContent("Workspace renamed"));
  expect(workspace.name).toBe("North");
  press("Undo", q("#alerts"));
  await waitFor(() => expect(workspace.name).toBe("Studio"));
  press("Delete workspace…");
  await shown();
  const confirm = () => inDialog().getByRole("button", { name: "Delete workspace" }) as HTMLButtonElement;
  expect(confirm().disabled).toBe(true);
  fireEvent.input(inDialog().getByLabelText("Type Studio to confirm"), { target: { value: "Studio" } });
  expect(confirm().disabled).toBe(false);
  press("Cancel", modal());
  await change(() => Object.assign(workspace, { role: "admin" }));
  expect(row("Delete workspace")).toHaveTextContent("Owner only");
});

it("lists people and invitations, changes roles and removes, and lets an admin invite members only", async () => {
  await change(() => {
    workspace.members.push({ address: "ana@example.com", role: "member", name: "Ana", title: "", manager: null });
    workspace.invitations = [{ address: "bo@example.com", role: "member" }];
  });
  await go("settings/workspace");
  // Without a server nobody can be invited: one line says so, and an old invitation can only be cancelled.
  expect(row("Invite and join")).toHaveTextContent("For this Mercury has to run on a server.");
  expect(within(main()).queryByRole("button", { name: /Invite|Change/ })).toBeNull();
  press("How", row("Invite and join"));
  await waitFor(() => expect(modal()).toHaveTextContent("None of the hosts has been tried with Mercury yet."));
  fireEvent.click(inDialog().getAllByRole("button", { name: "Close" }).at(-1)!);
  await onServer(true);
  await go("settings/workspace");
  expect(row("bo@example.com")).toHaveTextContent("Invited · member");
  press("Invite", main());
  await shown();
  expect(all("#dialog select[name=role] option").map((el) => el.textContent)).toEqual(["Member", "Admin"]);
  fireEvent.input(inDialog().getByLabelText("Email address"), { target: { value: "cy@example.com" } });
  await submit();
  await waitFor(() => expect(posted("w/studio/action/people.invite")).toEqual([{ address: "cy@example.com", role: "member" }]));
  press("Cancel", row("bo@example.com"));
  await submit();
  await waitFor(() => expect(posted("w/studio/action/people.revoke")).toEqual([{ address: "bo@example.com" }]));
  for (const [item, path, body] of [
    ["Make admin", "people.role", { address: "ana@example.com", role: "admin" }],
    ["Make owner", "people.role", { address: "ana@example.com", role: "owner" }],
    ["Remove from workspace", "people.remove", { address: "ana@example.com", takeover: "you@example.com" }],
  ] as const) {
    sent.length = 0;
    press("Manage Ana");
    await choose(item);
    await submit();
    await waitFor(() => expect(posted("w/studio/action/" + path)).toEqual([body]));
    await waitFor(() => expect(modal().open).toBe(false));
  }
  await change(() => Object.assign(workspace, { role: "admin" }));
  press("Invite", main());
  await shown();
  expect(all("#dialog select[name=role] option").map((el) => el.textContent)).toEqual(["Member"]);
  fireEvent.click(inDialog().getAllByRole("button", { name: "Close" }).at(-1)!);
  await onServer(false);
});

it("creates, renames and removes teams, and follows the roster while the editor is open", async () => {
  await go("settings/workspace");
  press("New team");
  await shown();
  fireEvent.input(inDialog().getByLabelText("Name"), { target: { value: "Editors" } });
  fireEvent.click(inDialog().getByRole("checkbox"));
  await change(() =>
    workspace.members.push({ address: "ana@example.com", role: "member", name: "Ana", title: "", manager: null }),
  );
  await waitFor(() => expect(inDialog().getAllByRole("checkbox")).toHaveLength(2));
  expect(inDialog().getAllByRole("checkbox")[0]).toBeChecked();
  await submit();
  await waitFor(() =>
    expect(posted("w/studio/action/group.save")).toEqual([{ name: "Editors", people: ["you@example.com"] }]),
  );
  await change(() => entries().push({ kind: "group", id: "g1", version: 2, name: "Editors", people: [workspace.actor] }));
  press("Manage", row("Editors"));
  await shown();
  fireEvent.input(inDialog().getByLabelText("Name"), { target: { value: "Writers" } });
  sent.length = 0;
  await submit();
  await waitFor(() =>
    expect(posted("w/studio/action/group.save")).toEqual([
      { name: "Writers", people: ["you@example.com"], id: "g1", version: 2 },
    ]),
  );
  await waitFor(() => expect(modal().open).toBe(false));
  press("Manage", row("Editors"));
  await shown();
  press("Delete team", modal());
  await waitFor(() => expect(modal()).toHaveTextContent("Delete team?"));
  await submit();
  await waitFor(() => expect(posted("w/studio/action/group.delete")).toEqual([{ id: "g1", version: 2 }]));
});

it("switches workspaces from the upper left and accepts an invitation", async () => {
  await go("settings/profile");
  session.workspaces = [...start.session.workspaces, { id: "other", name: "Harbor", role: "member", revision: 1 }];
  session.invitations = [{ id: "third", name: "Field", inviter: "ana", role: "member" }];
  await onServer(true);
  fireEvent.click(q("[data-cmd=switcher]"));
  await waitFor(() => expect(q("#popover")).toHaveTextContent("Harbor"));
  const menu = within(q("#popover"));
  expect(menu.getByRole("menuitem", { name: /Studio/ }).querySelectorAll("svg")).toHaveLength(2);
  expect(menu.getByRole("menuitem", { name: "New workspace" })).toBeInTheDocument();
  fireEvent.click(menu.getByRole("menuitem", { name: /Harbor/ }));
  await waitFor(() => expect(q("[data-cmd=switcher]")).toHaveTextContent("Harbor"));
  fireEvent.click(q("[data-cmd=switcher]"));
  await choose(/Studio/);
  await waitFor(() => expect(q("[data-cmd=switcher]")).toHaveTextContent("Studio"));
  fireEvent.click(q("[data-cmd=switcher]"));
  await waitFor(() => expect(document.querySelector("#popover")).not.toBeNull());
  await choose(/Invitations/);
  await waitFor(() => expect(modal()).toHaveTextContent("Field"));
  expect(posted("invitations/third")).toEqual([]);
  press("Decline", modal());
  await waitFor(() => expect(posted("invitations/third")).toEqual([{ accept: false }]));
  await waitFor(() => expect(modal()).toHaveTextContent("Join workspace"));
  press("Join workspace", modal());
  await waitFor(() => expect(posted("invitations/third")).toEqual([{ accept: false }, { accept: true }]));
  session.workspaces = start.session.workspaces;
  session.invitations = [];
  await onServer(false);
});

it("measures storage again and says there is nothing to clear", async () => {
  await go("settings/devices");
  await waitFor(() => expect(main()).toHaveTextContent("Free on this device"));
  expect(main()).toHaveTextContent("2.00 GB");
  expect(main()).toHaveTextContent("Original uploads");
  expect(within(main()).queryByRole("button", { name: "Clear" })).toBeNull();
  expect(row("Logs and caches")).toHaveTextContent("Nothing to clear");
  await change(() => {});
  await go("settings/devices");
  press("Measure again");
  await waitFor(() => expect(main()).toHaveTextContent("12 owned records"));
  expect(main()).not.toHaveTextContent("Workspace changed");
  expect(row("Use files outside uploads")).toHaveTextContent("No folder access");
  press("Check again", row("Connection"));
  await waitFor(() => expect(q("#alerts")).toHaveTextContent("Mercury is reachable."));
});

it("lists signed-in copies and ends another only after the address is typed", async () => {
  await go("settings/devices");
  await waitFor(() => expect(main()).toHaveTextContent("port 47912"));
  expect(row("This computer")).toHaveTextContent("Last contact");
  press("Sign out", row("Mercury · port 47912"));
  await shown();
  const confirm = () => inDialog().getByRole("button", { name: "Sign out" }) as HTMLButtonElement;
  expect(confirm().disabled).toBe(true);
  fireEvent.input(inDialog().getByLabelText(/to confirm/), { target: { value: "you@example.com" } });
  await submit();
  await waitFor(() =>
    expect(posted("account/sign-out")).toEqual([{ current: 1, mode: "other", targets: [2], confirm: "you@example.com" }]),
  );
  await waitFor(() => expect(q("#alerts")).toHaveTextContent("Signed out one other session"));
});

it("shows what is always allowed, offers the export and says there are no analytics", async () => {
  await go("settings/privacy");
  expect(row("Nothing yet")).toHaveTextContent("No automatic local saves are enabled.");
  await change(() => Object.assign(entries()[2], { permission: "Just do it", owner: workspace.actor }));
  expect(within(row("Pilot")).getByRole("button", { name: "Ask me first" })).toBeInTheDocument();
  expect(main()).toHaveTextContent("Agent browsers");
  expect(main()).toHaveTextContent("No cookies kept");
  expect(row("Analytics cookies")).toHaveTextContent("None");
  expect(row("Usage analytics")).toHaveTextContent("Off");
  press("Request export");
  await shown();
  expect(modal()).toHaveTextContent("No email will be sent.");
  press("Request export", modal());
  await waitFor(() => expect(posted("exports")).toEqual([{ previous: "" }]));
  await waitFor(() => expect(modal()).toHaveTextContent("Queued"));
  press("Close", modal().querySelector("footer") as HTMLElement);
});

it("shows that the export began although Mercury looked for news meanwhile", async () => {
  await go("settings/privacy");
  const { s } = await import("../shell/state.js" as string);
  const answered = fetch;
  vi.stubGlobal("fetch", (input: RequestInfo | URL, init?: RequestInit) => {
    // What a new look at the session does: another object that says the same.
    if (String(input).endsWith("/exports")) s.archive = { ...s.archive };
    return answered(input, init);
  });
  press("Request export");
  await shown();
  press("Request export", modal());
  await waitFor(() => expect(modal()).toHaveTextContent("Queued"));
  vi.stubGlobal("fetch", answered);
  s.archive = { state: "none" };
});

it("reviews account removal, blocks it until ownership moves and asks for the exact address", async () => {
  await go("settings/privacy");
  removal = {
    instance: "instance", email: "you@example.com", blocked: true,
    spaces: [{ id: "studio", name: "Studio", action: "blocked" }],
  };
  press("Delete account…");
  await waitFor(() => expect(modal()).toHaveTextContent("Transfer ownership first"));
  press("Cancel", modal());
  removal = { ...removal, blocked: false, spaces: [{ id: "studio", name: "Studio", action: "delete" }] };
  press("Delete account…");
  await waitFor(() => expect(modal()).toHaveTextContent("This can’t be undone."));
  const confirm = () => inDialog().getByRole("button", { name: "Delete local account" }) as HTMLButtonElement;
  fireEvent.input(inDialog().getByLabelText(/to confirm/), { target: { value: "you@example.co" } });
  expect(confirm().disabled).toBe(true);
  fireEvent.input(inDialog().getByLabelText(/to confirm/), { target: { value: "you@example.com" } });
  expect(confirm().disabled).toBe(false);
  expect(posted("account/removal")).toEqual([]);
});

it("leads from Privacy to the on-device switch and to what AI tools can read", async () => {
  await go("settings/privacy");
  expect(row("On-device only")).toHaveTextContent("under Models and keys.");
  press("Open", row("On-device only"));
  await waitFor(() => expect(location.hash).toBe("#settings/plans"));
  await go("settings/privacy");
  press("Open", row("What your AI tools can read"));
  await waitFor(() => expect(location.hash).toBe("#mind/connections/mcp"));
});

it("does not say what a tool reads is only what is shared, and leads to the keys from both places", async () => {
  await go("settings/privacy");
  expect(row("What your AI tools can read")).toHaveTextContent("including your notes if you chose them");
  await go("settings/connected");
  expect(main()).not.toHaveTextContent("cannot be given access");
  press("Open", row("Manage AI tools"));
  await waitFor(() => expect(location.hash).toBe("#mind/connections/mcp"));
});

it("shows the chosen folders and local tool addresses, and saves new ones", async () => {
  await go("settings/devices");
  await waitFor(() => expect(row("Folders and local tools agents may use")).toHaveTextContent("None chosen."));
  expect(main()).toHaveTextContent("Point to elements in other apps.");
  press("Choose", row("Folders and local tools agents may use"));
  await shown();
  fireEvent.input(inDialog().getByLabelText("Folder path"), { target: { value: "/Users/me/Work" } });
  fireEvent.input(inDialog().getByLabelText("Local tool addresses, one per line"), {
    target: { value: "http://127.0.0.1:8765/mcp" },
  });
  await submit();
  await waitFor(() =>
    expect(posted("computer")).toEqual([
      { folders: { Work: "/Users/me/Work" }, saveFolders: [], toolUrls: ["http://127.0.0.1:8765/mcp"] },
    ]),
  );
});

it("hides what a waiting decision is about on the notch while sharing", async () => {
  await change(() => {
    Object.assign(workspace.personal, { notch: true });
    workspace.inbox = { ids: ["ask1"], version: 1, expires: 0, learned: false };
    entries().push(question("ask1", "approval", "Send the salary file"));
  });
  await go("settings/notch");
  fireEvent.click(q(".notch-trigger"));
  await waitFor(() => expect(q(".notch-content")).toHaveTextContent("Send the salary file"));
  fireEvent.click(q(".notch-trigger"));
  await switched("Hide details", true);
  fireEvent.click(q(".notch-trigger"));
  await waitFor(() => expect(q(".notch-content")).toHaveTextContent("Details are hidden"));
  expect(q(".notch")).not.toHaveTextContent("Send the salary file");
  expect(within(q(".notch-content")).queryByRole("button", { name: "Review" })).toBeNull();
});

it("shows one more banner for a question left unanswered for two minutes", async () => {
  const banners: string[] = [];
  vi.stubGlobal("Notification", class {
    static permission = "granted";
    constructor(_title: string, options: { body: string }) {
      banners.push(options.body);
    }
    close() {}
  });
  await change(() => {
    Object.assign(workspace.personal, { notch: true, banners: true });
    workspace.inbox = { ids: ["ask2"], version: 1, expires: 0, learned: false };
    entries().push(question("ask2", "question", "Which cabin?"));
  });
  await waitFor(() => expect(posted("w/studio/action/notch.remind")).toEqual([{ id: "ask2", version: 1 }]));
  await waitFor(() => expect(banners).toEqual(["A decision needs your attention"]));
  await change(() => {});
  expect(banners).toHaveLength(1);
  vi.stubGlobal("Notification", undefined);
});

it("reads the clock and the start of a new day in the chosen time zone", async () => {
  await go("settings/profile");
  const { clock, dayKey, useZone } = await import("../shell/time.js" as string);
  await change(() => (workspace.personal.zone = "Asia/Tokyo"));
  expect(row("Time zone")).toHaveTextContent("Asia/Tokyo");
  const before = Date.parse("2026-03-01T14:59Z");
  expect(clock(before)).toBe("11:59 pm");
  expect(dayKey(before + 60_000) - dayKey(before)).toBe(86_400_000);
  useZone("Automatic");
});

it("saves a new local tool address from the form after a question, and connects", async () => {
  await go("settings/connections");
  press("Connect", row("Connect a custom MCP"));
  await shown();
  fireEvent.input(inDialog().getByLabelText("Name"), { target: { value: "Books" } });
  fireEvent.input(inDialog().getByLabelText("Server URL"), { target: { value: "http://127.0.0.1:8765/mcp" } });
  await submit();
  await waitFor(() => expect(modal()).toHaveTextContent("Let your agents use this tool?"));
  expect(posted("computer")).toEqual([]);
  await submit();
  await waitFor(() => expect(posted("w/studio/local-tools")).toEqual([{ url: "http://127.0.0.1:8765/mcp", name: "Books" }]));
  expect(posted("computer")).toEqual([{ folders: {}, saveFolders: [], toolUrls: ["http://127.0.0.1:8765/mcp"] }]);
});

it("adds a server of the person's own by name and address, and lists a connection's tools", async () => {
  await go("settings/connections");
  expect(main()).toHaveTextContent("A tool running on this computer can read the arguments you approve");
  press("Connect", row("Connect a custom MCP"));
  await shown();
  expect(inDialog().getByLabelText("Name")).toBeInTheDocument();
  expect(inDialog().getByLabelText("Server URL")).toBeInTheDocument();
  expect(modal()).toHaveTextContent("Mercury asks before it lets your agents use a new address.");
  press("Cancel", modal());
  await waitFor(() => expect(modal().open).toBe(false));
  await waitFor(() => expect(row("Add your own MCP server")).toBeInTheDocument());
  links = [link];
  press("Add server");
  await shown();
  fireEvent.input(inDialog().getByLabelText("Name"), { target: { value: "Ledger" } });
  fireEvent.input(inDialog().getByLabelText("Server address"), { target: { value: "https://mcp.invalid/mcp" } });
  await submit();
  await waitFor(() =>
    expect(posted("connections/server")).toEqual([{ name: "Ledger", url: "https://mcp.invalid/mcp", token: "" }]),
  );
  await waitFor(() => expect(modal()).toHaveTextContent("Runs without asking"));
  expect(modal()).toHaveTextContent("Asks first, unless the agent is set to Just do it");
  fireEvent.click(inDialog().getByRole("switch", { name: "look" }));
  await waitFor(() => expect(posted("connections/c1/tools")).toEqual([{ name: "ledger__look", on: false }]));
  await waitFor(() => expect(inDialog().getByRole("button", { name: "Check" })).toBeEnabled());
  press("Check", modal());
  await waitFor(() => expect(posted("connections/c1/check")).toEqual([{}]));
});

it("chooses and removes a profile photo and a workspace logo", async () => {
  const picture = "data:image/png;base64,eA==";
  vi.stubGlobal("Image", class {
    src = "";
    decode = async () => {};
  });
  const pick = vi.spyOn(HTMLInputElement.prototype, "click").mockImplementation(function (this: HTMLInputElement) {
    if (this.type !== "file") return;
    Object.defineProperty(this, "files", { value: [new File(["x"], "a.png", { type: "image/png" })] });
    this.onchange!(new Event("change"));
  });
  await go("settings/profile");
  press("Choose photo");
  await waitFor(() => expect(workspace.personal.photo).toBe(picture));
  await waitFor(() => expect(q(".nav-rail img")).toHaveAttribute("src", picture));
  press("Remove photo");
  await waitFor(() => expect(workspace.personal.photo).toBe(""));
  await go("settings/workspace");
  press("Choose logo");
  await waitFor(() => expect(workspace.workspace.logo).toBe(picture));
  await waitFor(() => expect(q("[data-cmd=switcher] img")).toHaveAttribute("src", picture));
  press("Remove logo");
  await waitFor(() => expect(workspace.workspace.logo).toBe(""));
  pick.mockRestore();
  vi.stubGlobal("Image", window.HTMLImageElement);
});

it("sends with the chosen keys, opens steps by default and asks before leaving for a link", async () => {
  await change(() => {
    Object.assign(workspace.personal, { send: "Mod+Enter", steps: true, links: "Your browser" });
    entries().push({
      ...question("done1", "", "Look it up"), status: "completed", ended: 2, result: "See https://example.com/page",
      steps: [{ at: 1, text: "Read the request" }, { at: 2, text: "Answer received" }],
    });
  });
  await go("agents");
  const composer = await waitFor(() => q<HTMLTextAreaElement>(".composer textarea")!);
  await waitFor(() => expect(q(".steps ol")).toHaveTextContent("Read the request"));
  fireEvent.input(composer, { target: { value: "Hello" } });
  key({ key: "Enter" }, composer);
  await new Promise((done) => setTimeout(done, 50));
  expect(posted("w/studio/action/job.send")).toEqual([]);
  key({ key: "Enter", metaKey: true }, composer);
  await waitFor(() => expect(posted("w/studio/action/job.send")).toHaveLength(1));
  fireEvent.click(q("[data-cmd=open-web]"));
  await waitFor(() => expect(modal()).toHaveTextContent("Open in your browser?"));
});

it("counts waiting work on the notch, dismisses a decision and keeps a failure longer than a success", async () => {
  const ended = (id: string, status: string, result: string) => ({
    ...question(id, "", id), status, result, ended: Date.now() - 5000, agentName: status === "failed" ? "Failing" : "Fine",
  });
  await change(() => {
    Object.assign(workspace.personal, { notch: true });
    workspace.inbox = { ids: ["ask3"], version: 1, expires: 0, learned: false };
    entries().push(question("ask3", "approval", "Send the report"), ended("good", "completed", "All good"));
  });
  await go("settings/notch");
  expect(q(".notch-trigger")).toHaveTextContent("1");
  fireEvent.click(q(".notch-trigger"));
  await waitFor(() => expect(document.querySelector(".notch-content")).toHaveTextContent("Send the report"));
  press("Dismiss", q(".notch-content"));
  await waitFor(() => expect(posted("w/studio/action/notch.dismiss")).toEqual([{ id: "ask3", version: 1 }]));
  await change(() => {
    workspace.notch = { dismissed: ["ask3"], reminded: [] };
    entries().push(ended("bad", "failed", "Model is not running"));
  });
  // Five seconds on, a success has left the closed notch and a failure has not.
  fireEvent.click(q(".notch-trigger"));
  await waitFor(() => expect(q(".notch-line")).toHaveTextContent("Failing · Model is not running"));
  expect(q(".notch-trigger")).not.toHaveTextContent("Fine");
});

it("says on the notch that work waits for this Mac, not the stored status", async () => {
  await change(() => {
    Object.assign(workspace.personal, { notch: true, live: true });
    workspace.inbox = { ids: [], version: 1, expires: 0, learned: false };
    entries().push({ ...question("held", "", "held"), status: "queued", steps: [], ended: 0 });
  });
  await waitFor(() => expect(q(".notch-line")).toHaveTextContent("Waiting for this Mac"));
});

it("opens a chat from the dock and returns the focus to its face when it closes", async () => {
  await change(() => Object.assign(workspace.personal, { dock: true }));
  await go("settings/dock");
  const face = () => q<HTMLButtonElement>(".agent-dock .dock-face");
  face().focus();
  fireEvent.click(face());
  await waitFor(() => expect(document.querySelector(".float-chat")).not.toBeNull());
  key({ key: "Escape" });
  await waitFor(() => expect(document.querySelector(".float-chat")).toBeNull());
  expect(face()).toHaveFocus();
});

it("saves a secret without ever showing its value again, and offers no access code", async () => {
  await go("settings/connected");
  expect(main()).not.toHaveTextContent("Access code");
  await go("settings/secrets");
  expect(main()).toHaveTextContent("No secrets yet");
  press("Add a secret");
  await shown();
  fireEvent.input(inDialog().getByLabelText("Name"), { target: { value: "Desk key" } });
  fireEvent.input(inDialog().getByLabelText("Value"), { target: { value: "k3y-9QzVd!x7" } });
  fireEvent.input(inDialog().getByLabelText("Address it belongs to"), { target: { value: "https://api.example.com" } });
  expect(inDialog().getByLabelText("Value")).toHaveAttribute("type", "password");
  sent.length = 0;
  await submit();
  await waitFor(() =>
    expect(posted("w/studio/action/secret.add")).toEqual([
      { name: "Desk key", value: "k3y-9QzVd!x7", address: "https://api.example.com", agents: [], apps: [] },
    ]),
  );
  await change(() => {
    entries().push({ kind: "secret", id: "s1", version: 1, owner: workspace.actor, name: "Desk key",
      address: "https://api.example.com", agents: [], apps: [], here: true });
  });
  await waitFor(() => expect(row("Desk key")).toHaveTextContent("Only for https://api.example.com. No agent may use it."));
  press("Edit", row("Desk key"));
  await shown();
  expect(inDialog().getByLabelText("New value")).toHaveValue("");
});

it("says when no app may use a secret, and keeps its apps when they cannot be read", async () => {
  links = [link];
  entries().push({ kind: "secret", id: "s2", version: 1, owner: workspace.actor, name: "Ledger key",
    address: "https://api.example.com", agents: ["mercury"], apps: [], here: true });
  entries().push({ kind: "secret", id: "s3", version: 1, owner: workspace.actor, name: "Other key",
    address: "https://api.example.com", agents: ["mercury"], apps: ["c1"], here: true });
  touch();
  await go("settings/secrets");
  await waitFor(() => expect(row("Ledger key")).toHaveTextContent("No app may use it, so it cannot be used."));
  expect(row("Ledger key")).not.toHaveTextContent("Used by");
  expect(row("Other key")).toHaveTextContent("Used by Mercury.");

  const fetched = globalThis.fetch;
  vi.stubGlobal("fetch", (input: RequestInfo | URL, init?: RequestInit) =>
    String(input).endsWith("/connections")
      ? Promise.resolve(Response.json({ detail: "The list could not be read." }, { status: 500 }))
      : fetched(input, init));
  press("Edit", row("Other key"));
  await waitFor(() => expect(document.body).toHaveTextContent("The list could not be read."));
  expect(modal().open).toBe(false);
});

it("says that an automation's timing is not carried over, and tells whether the schedule is on", async () => {
  await go("settings/secrets");
  const { scheduleEditor } = await import("../shell/schedules.js" as string);
  const finish = vi.fn();
  scheduleEditor({ name: "Graph Weaver", prompt: "Look for links.", timing: "schedule */30 * * * *", finish });
  await shown();
  expect(modal()).toHaveTextContent("The automation ran on “schedule */30 * * * *”. That timing is not carried over.");
  fireEvent.click(inDialog().getByLabelText("Enabled"));
  await submit();
  await waitFor(() => expect(finish).toHaveBeenCalledWith(false));
});

it("finds Look by a plain word, as the command palette does", async () => {
  await go("settings/profile");
  const search = screen.getByRole("searchbox", { name: "Search settings" });
  fireEvent.input(search, { target: { value: "dark" } });
  expect(within(q(".setting-results")).getByRole("button", { name: /Look/ })).toBeInTheDocument();
  fireEvent.input(search, { target: { value: "" } });
});

it("names a saved setting as its row does, and gives the focus back after a menu", async () => {
  await go("settings/dock");
  press("Undo", (await (async () => {
    fireEvent.click(within(main()).getByRole("switch", { name: /Mark new replies/ }));
    await waitFor(() => expect(q("#saved-toast")).not.toBeNull());
    expect(q("#saved-toast")).toHaveTextContent("Mark new replies saved");
    return q("#saved-toast");
  })()));
  await go("settings/notifications");
  press(/Not paused|Paused|Until /, row("Pause notifications"));
  await choose("For an hour");
  await waitFor(() => expect(row("Pause notifications")).toHaveTextContent("Until "));
  await waitFor(() => expect(within(row("Pause notifications")).getByRole("button")).toHaveFocus());
});

it("moves the on-device switch on Models and keys, and shows the version and build", async () => {
  await go("settings/plans");
  await switched("On-device only", false);
  expect(posted("privacy")).toEqual([{ modelMode: "cloud_enabled" }]);
  await go("settings/about");
  expect(row("Version")).toHaveTextContent(/\d+\.\d+\.\d+/);
});

it("asks again which models answer when the page that lists them opens", async () => {
  const { s } = await import("../shell/state.js" as string);
  s.session.capabilities.models = ["Local tools"];
  found = ["Local tools", "LM Studio · small"];
  window.dispatchEvent(new Event("workspace-changing"));
  await go("settings/plans");
  await waitFor(() => expect(row("Ready to choose")).toHaveTextContent("LM Studio · small"));
});
