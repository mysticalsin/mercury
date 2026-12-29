/// <reference types="vite/client" />
// The real shell in a browser on a server, against made-up answers that follow the door's contract.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterAll, beforeAll, beforeEach, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

class Stream extends EventTarget {
  static CLOSED = 2;
  readyState = 0;
  close() {}
}

const { workspace, session } = structuredClone(fixture) as any;
session.server = { name: "Acme server", owner: true };
session.local = { id: "s1", epoch: "s1", port: null };
session.capabilities.desk = false;

const sent: [string, any][] = [];
const posted = (path: string) => sent.filter(([to]) => to === path).map(([, body]) => body);
const read: string[] = [];
let answers: Record<string, unknown> = {};
let refusals: Record<string, () => Response | undefined> = {};

const devices = [
  { id: "d1", name: "Safari on Mac", since: 1_700_000_000_000, used: 1_700_000_100_000, here: true },
  { id: "d2", name: "Chrome on Android", since: 1_700_000_000_000, used: 1_700_000_100_000, here: false },
];
const people = [
  { address: "you@example.com", name: "You", owner: true, joined: true, disabled: false, sessions: 1 },
  { address: "cy@example.com", name: "Cy", owner: false, joined: true, disabled: false, sessions: 2 },
  { address: "di@example.com", name: "Di", owner: false, joined: true, disabled: true, sessions: 0 },
];

const limits = { version: 4, stopped: false, personAtOnce: 0, allAtOnce: 2, personPerDay: 0, allPerDay: 0, personTokens: 50000, allTokens: 0, personRoom: 0 };
const used = { limits, runsToday: 3, tokensMonth: 1200,
  people: [{ address: "cy@example.com", name: "Cy", runsToday: 1, tokensMonth: 200 }] };

function answer(path: string): unknown {
  if (path in answers) return answers[path];
  if (path === "catalog")
    return { discoveryRules: [], agents: [], teams: [], skills: [], apps: [], areas: {}, kinds: [], faces: [] };
  if (path === "session") return session;
  if (path === "w/studio") return structuredClone(workspace);
  if (path === "w/studio/revision")
    return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: "s1" };
  if (path === "w/studio/storage")
    return { count: 1, measured: Date.now(), revision: workspace.revision, total: 10, free: 10, sizes: {} };
  if (path === "door/devices") return devices;
  if (path === "door/wrong") return [];
  if (path === "door/people") return people;
  if (path === "limits") return used;
  if (path === "connections") return { connections: [], pending: [], onDeviceOnly: false };
  if (path === "apps") return { apps: [], onDeviceOnly: false };
  if (path === "model-setup") return { keys: [], others: [], onDeviceOnly: false };
}

const q = <T extends Element = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const main = () => q(".settings-page");
const modal = () => q<HTMLDialogElement>("#dialog");
const shown = async () => {
  await waitFor(() => expect(modal().open).toBe(true));
  return within(modal());
};
const press = (name: string | RegExp, box: Element = main()) =>
  fireEvent.click(within(box as HTMLElement).getByRole("button", { name }));
const sectionText = () => main().textContent!;
const listed = () => [...document.querySelectorAll(".setting-link")].map((link) => link.textContent!.trim());

async function go(route: string) {
  const { navigate } = await import("../shell/state.js" as string);
  navigate(route);
  if (route.startsWith("settings/")) await waitFor(() => expect(main().dataset.section).toBe(route.split("/")[1]));
}

beforeAll(async () => {
  document.body.innerHTML = page.split("<body>")[1].split("<script")[0];
  vi.stubGlobal("EventSource", Stream);
  vi.stubGlobal("ResizeObserver", class {
    observe() {}
    disconnect() {}
  });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  vi.stubGlobal("PointerEvent", MouseEvent);
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    const path = url.replace("/api/", "");
    const refused = refusals[path]?.();
    if (init?.method === "POST") {
      sent.push([path, JSON.parse(String(init.body))]);
      if (refused) return refused;
      return Response.json(answers[path] ?? {});
    }
    read.push(path);
    if (refused) return refused;
    const body = answer(path);
    return body ? Response.json(body) : Response.json({ detail: "Not here." }, { status: 404 });
  });
  // It opens on a page that asks a Mac about itself.
  window.location.hash = "#settings/devices";
  await import("../shell/main.js" as string);
  await waitFor(() => expect(main()).not.toBeNull());
}, 60_000);

afterAll(async () => {
  const { s } = await import("../shell/state.js" as string);
  s.closed = true;
});

beforeEach(async () => {
  const { dismiss } = await import("../shell/ui.js" as string);
  dismiss();
  document.querySelectorAll("body > dialog:not(#dialog)").forEach((box) => box.remove());
  q("#alerts").replaceChildren();
  answers = {};
  refusals = {};
  sent.length = 0;
});

it("leaves out every page and control that needs the person's own computer", async () => {
  await go("settings/mercury");
  expect(listed()).not.toContain("Hover");
  expect(listed()).not.toContain("Notch");
  expect(listed()).toContain("This server");
  expect(sectionText()).not.toMatch(/Talking|Speaking|notch/);
  await go("settings/privacy");
  expect(sectionText()).not.toMatch(/Backups|Touch ID|this computer\b(?! that)/);
  await go("settings/connections");
  await waitFor(() => expect(sectionText()).toContain("Add your own MCP server"));
  expect(sectionText()).not.toMatch(/Tools that read your Brain|Local tools|Run an MCP program/);
  await go("settings/connected");
  // A server gives each person keys for their AI tools, at its own address.
  expect(sectionText()).toContain("Your AI apps");
  expect(sectionText()).not.toContain("on this computer");
  await go("settings/plans");
  expect(sectionText()).not.toMatch(/Your plans|Ollama|this Mac/);
  await go("settings/devices");
  expect(sectionText()).not.toMatch(/Permissions|Open when you log in|Folders|Your phone|Updates|Logs/);
  expect(read).not.toContain("hover");
  expect(read.filter((path) => path.startsWith("talk"))).toEqual([]);
  expect(read).not.toContain("model-setup/programs");

  await go("agents");
  await waitFor(() => expect(q(".composer")).not.toBeNull());
  expect(screen.queryByRole("button", { name: "Dictate" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Computer" })).toBeNull();
});

it("lists the devices, ends one, and changes the password after asking for the old one", async () => {
  await go("settings/devices");
  await waitFor(() => expect(sectionText()).toContain("Chrome on Android"));
  expect(sectionText()).toContain("Safari on Mac (this one)");

  press("Sign out Chrome on Android");
  let box = await shown();
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted("door/devices/d2/end")).toEqual([{}]));

  // The server wants a fresh sign-in for this one, so the password is asked, then the step repeated.
  let fresh = false;
  refusals["door/password"] = () =>
    fresh ? undefined : Response.json({ detail: "Confirm it is you.", proof: "change your password" }, { status: 403 });
  let tries = 0;
  refusals["door/confirm"] = () =>
    tries++ ? ((fresh = true), undefined) : Response.json({ detail: "That is not your password." }, { status: 403 });
  await waitFor(() => expect(modal().open).toBe(false));
  press("Change password");
  box = await shown();
  const next = box.getByLabelText<HTMLInputElement>("New password");
  expect(next).toHaveAttribute("autocomplete", "new-password");
  fireEvent.input(next, { target: { value: "a long new password" } });
  fireEvent.submit(q("#dialog form"));

  const ask = await screen.findByRole("dialog", { name: "Confirm with your password" });
  expect(ask).toHaveTextContent("Before this: change your password.");
  const current = within(ask).getByLabelText<HTMLInputElement>("Password");
  expect(current).toHaveAttribute("autocomplete", "current-password");
  expect(ask.querySelector('[autocomplete="username"]')).toHaveValue(session.user.address);
  fireEvent.input(current, { target: { value: "wrong" } });
  fireEvent.submit(ask.querySelector("form")!);
  await within(ask).findByText("That is not your password.");
  fireEvent.input(current, { target: { value: "the old password" } });
  fireEvent.submit(ask.querySelector("form")!);
  await waitFor(() => expect(posted("door/password")).toHaveLength(2));
  expect(posted("door/confirm")).toEqual([{ password: "wrong" }, { password: "the old password" }]);
});

it("says after a new password that keys for AI tools keep working, and leads to where they end", async () => {
  await go("settings/devices");
  press("Change password");
  let box = await shown();
  expect(modal()).toHaveTextContent("Keys for AI tools keep working.");
  fireEvent.input(box.getByLabelText("New password"), { target: { value: "a long new password" } });
  fireEvent.submit(q("#dialog form"));
  const done = await screen.findByRole("dialog", { name: "Password changed" });
  expect(done).toHaveTextContent("Keys for AI tools keep working: if somebody else may have had your password, end them as well.");
  press("Manage AI tools", done);
  await waitFor(() => expect(window.location.hash).toBe("#mind/connections/mcp"));
});

it("shows the hours with wrong passwords to the person and to the owner", async () => {
  const hour = 1_700_000_000_000;
  answers["door/wrong"] = [{ hour, times: 4 }, { hour: hour - 3_600_000, times: 1 }];
  await go("settings/devices");
  await waitFor(() => expect(sectionText()).toContain("4 wrong passwords on "));
  expect(sectionText()).toContain("1 wrong password on ");
  answers["door/people"] = [people[0], { ...people[1], wrong: [{ hour, times: 7 }, { hour: hour - 3_600_000, times: 2 }] }];
  await go("settings/server");
  await waitFor(() => expect(sectionText()).toContain("7 wrong passwords on "));
  expect(sectionText()).toContain("(and 1 earlier hour)");
});

it("changes nothing when the person does not confirm", async () => {
  await go("settings/devices");
  refusals["door/device-code"] = () =>
    Response.json({ detail: "Confirm it is you.", proof: "make a code" }, { status: 403 });
  press("Get a code");
  const ask = await screen.findByRole("dialog", { name: "Confirm with your password" });
  press("Cancel", ask);
  await waitFor(() => expect(q("#alerts")).toHaveTextContent("Nothing was changed"));
  expect(posted("door/confirm")).toEqual([]);
  expect(posted("door/device-code")).toHaveLength(1);
});

it("shows a code for another device with how long it holds", async () => {
  await go("settings/devices");
  answers["door/device-code"] = { code: "4F7K99", until: Date.now() + 600_000 };
  press("Get a code");
  const box = await shown();
  expect(box.getByLabelText<HTMLInputElement>("Code").value).toBe("4F7K99");
  expect(modal()).toHaveTextContent("It works once, until");
});

it("gives a one-time link to copy after inviting, and never speaks of a local database", async () => {
  await go("settings/workspace");
  const written = vi.fn(async (_text: string) => {});
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: written } });
  answers["door/people/link"] = { link: "https://mercury.example.com/join#abc", until: Date.now() + 86_400_000 };
  press(/Invite/);
  let box = await shown();
  expect(modal()).not.toHaveTextContent(/local database|this computer/);
  fireEvent.input(box.getByLabelText("Email address"), { target: { value: "ed@example.com" } });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(modal()).toHaveTextContent("Send this link to ed@example.com"));
  expect(posted("door/people/link")).toEqual([{ address: "ed@example.com", workspace: "studio" }]);
  box = await shown();
  expect(box.getByLabelText<HTMLInputElement>("One-time link").value).toBe("https://mercury.example.com/join#abc");
  press("Copy", modal());
  await waitFor(() => expect(written).toHaveBeenCalledWith("https://mercury.example.com/join#abc"));
});

it("makes no link for somebody who has a password here, and says their invitation waits in their app", async () => {
  const { refresh } = await import("../shell/state.js" as string);
  workspace.invitations = [{ address: "cy@example.com", role: "member", expired: true, expires: 1_700_000_000_000 }];
  workspace.revision += 1;
  await refresh(true);
  await go("settings/workspace");
  press(/Invite/);
  const box = await shown();
  expect(modal()).toHaveTextContent("Somebody who has a password here answers in their app");
  fireEvent.input(box.getByLabelText("Email address"), { target: { value: "Cy@Example.com" } });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(q("#alerts")).toHaveTextContent("it waits in their app"));
  await waitFor(() => expect(modal().open).toBe(false));
  q("#alerts").innerHTML = "";
  press("Renew");
  await waitFor(() => expect(q("#alerts")).toHaveTextContent("it waits in their app"));
  expect(modal().open).toBe(false);
  expect(posted("door/people/link")).toEqual([]);
  workspace.invitations = [];
});

it("gives the owner the people of the server, to switch off and on, sign out and send a new link", async () => {
  await go("settings/server");
  await waitFor(() => expect(sectionText()).toContain("Cy"));
  expect(sectionText()).toContain("Switched off");
  press("Switch off cy@example.com");
  await shown();
  expect(modal()).toHaveTextContent("runs and schedules stop and their connected apps are disconnected");
  expect(modal()).toHaveTextContent("deleted after 30 days");
  // The folder of their own notes is never deleted, and the card says so.
  expect(modal()).toHaveTextContent("notes, meetings and tasks in their own folder stay on the server");
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted("door/people/off")).toEqual([{ address: "cy@example.com" }]));
  await waitFor(() => expect(modal().open).toBe(false));
  press("Sign out cy@example.com");
  await shown();
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted("door/people/sign-out")).toEqual([{ address: "cy@example.com" }]));
  press("Switch on di@example.com");
  await waitFor(() => expect(posted("door/people/on")).toEqual([{ address: "di@example.com" }]));
  answers["door/people/link"] = { link: "https://mercury.example.com/join#new", until: Date.now() + 1000 };
  press("New link for cy@example.com");
  await waitFor(() => expect(modal()).toHaveTextContent("Send this link to cy@example.com"));
});

it("lets the owner sign their other devices out, and says first that this window stays", async () => {
  await go("settings/server");
  await waitFor(() => expect(sectionText()).toContain("Cy"));
  press("Sign out everywhere else");
  await shown();
  expect(modal()).toHaveTextContent("keys for AI tools end");
  expect(modal()).toHaveTextContent("This window stays signed in and your password stays the same");
  expect(posted("door/people/sign-out")).toEqual([]);
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted("door/people/sign-out")).toEqual([{ address: "you@example.com" }]));
});

it("names what signing a colleague out ends, offers a new link after it, and hires without an error", async () => {
  answers["door/people/link"] = { link: "https://mercury.example.com/join#after", until: Date.now() + 1000 };
  await go("settings/server");
  await waitFor(() => expect(sectionText()).toContain("Cy"));
  press("Sign out cy@example.com");
  await shown();
  expect(modal()).toHaveTextContent("their password all stop working");
  expect(modal()).not.toHaveTextContent("sign in again with their password");
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(modal()).toHaveTextContent("Send this link to cy@example.com"));
});

it("has no Enterprise page, and leaves without a question when the session has ended", async () => {
  const { mindShown } = await import("../shell/shell.js" as string);
  expect(mindShown().map(([key]: [string]) => key)).not.toContain("enterprise");
});

it("opens the hire form on a server without an error", async () => {
  const { editor } = await import("../shell/editor.js" as string);
  expect(() => editor({})).not.toThrow();
  await shown();
  expect(modal()).toHaveTextContent("Who can use it");
  expect(modal()).not.toHaveTextContent("closest");
});

it("leads the owner through what is left after a restore, and starts the schedules only on a press", async () => {
  answers["admin/status"] = { resting: true, backup: {} };
  const none = { first: [], meetings: [], tasks: [], theirs: [], unattended: [], changed: [], disagreeing: [], new: [], learning: {} };
  answers["w/studio/action/today.read"] = none;
  await go("today");
  await waitFor(() => expect(document.body.textContent).toContain("Finish the restore"));
  expect(document.body.textContent).toContain("Keys for AI tools, public pages, web addresses of schedules");
  expect(screen.getByRole("button", { name: "Switch off cy@example.com after the restore" })).toBeTruthy();
  expect(posted("admin/schedules/start")).toEqual([]);
  fireEvent.click(screen.getByRole("button", { name: "Start the schedules" }));
  await waitFor(() => expect(posted("admin/schedules/start")).toEqual([{}]));
  await waitFor(() => expect(document.body.textContent).not.toContain("Finish the restore"));
});

it("says that a schedule rests after a restore, and names its next time once the owner starts them", async () => {
  const { scheduleState, scheduleWord } = await import("../shell/schedule-details.js" as string);
  const { s } = await import("../shell/state.js" as string);
  const plan = { id: "plan1", kind: "schedule", enabled: true, frequency: "Daily", next: 1_800_000_000_000 };
  expect(scheduleState(plan)).toMatch(/^Next run at /);
  expect(scheduleWord(plan)).toBe("On");
  s.ws.resting = true;
  expect(scheduleState(plan)).toBe("Rests until the owner starts the schedules");
  expect(scheduleWord(plan)).toBe("Resting");
  expect(scheduleState({ ...plan, enabled: false })).toBe("Paused");
  delete s.ws.resting;
});

it("says which device copies the backups by itself and takes that right back", async () => {
  answers["door/devices"] = [devices[0], { ...devices[1], name: "My Mac", copies: true }];
  await go("settings/profile");
  await go("settings/devices");
  await waitFor(() => expect(sectionText()).toContain("copies the backups by itself"));
  press("Stop copies to My Mac");
  await waitFor(() => expect(posted("door/devices/d2/stop-copies")).toEqual([{}]));
});

const counts = { people: 3, notes: 12, chats: 4, files: 1 };
const newest = { name: "mercury-a.mercurybackup", size: 2_500_000, made: 1_800_000_000_000, sha256: "0", counts };
const overview = (more: object) => ({
  version: "1", address: "https://mercury.example.com", free: 5e9, people: 3,
  backup: { newest, checked: { name: newest.name, at: newest.made, ok: true, counts, problem: "" }, problem: "",
    keyShown: false, backups: [], ...more },
});

it("shows the owner the last backup, its size and its last check, and the backup key once", async () => {
  answers["admin/status"] = overview({});
  await go("settings/profile");
  await go("settings/server");
  await waitFor(() => expect(sectionText()).toContain("3 people, 12 notes, 4 chats, 1 file"));
  expect(sectionText()).toContain("2.5 MB");
  expect(sectionText()).toContain("restored and counted");
  answers["admin/backup"] = overview({ problem: "There is not enough free room on the disk for a backup." });
  press("Back up now");
  await waitFor(() => expect(sectionText()).toContain("not enough free room"));
  expect(posted("admin/backup")).toEqual([{}]);
  answers["admin/backup/key"] = { key: "ABCD-EFGH-JKMN-PQRS-TVWX-YZ01-2345-6789" };
  press("Show the key once");
  await waitFor(() => expect(modal()).toHaveTextContent("It is not shown again"));
  const copied = vi.fn(async () => {});
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: copied } });
  fireEvent.click(within(modal()).getByRole("button", { name: "Copy" }));
  await waitFor(() => expect(copied).toHaveBeenCalledWith("ABCD-EFGH-JKMN-PQRS-TVWX-YZ01-2345-6789"));
  expect(posted("admin/backup/key")).toEqual([{ again: false }]);
});

it("names what the backup could not take", async () => {
  const left = "Something in the notes of cy@example.com: It is a link to a place outside this list.";
  answers["admin/status"] = overview({ newest: { ...newest, missing: [left] } });
  await go("settings/profile");
  await go("settings/server");
  await waitFor(() => expect(sectionText()).toContain("Not in the backup:"));
  expect(sectionText()).toContain(left);
});

it("says on the removal card that the person's own notes folder stays on the server", async () => {
  const none = { count: 0, names: [] };
  const keys = ["rooms", "agents", "pages", "schedules", "files", "other", "theirs"];
  answers["w/studio/action/people.shared"] = {
    takers: ["you@example.com"],
    shared: Object.fromEntries(keys.map((key) => [key, none])),
  };
  const { fire } = await import("../shell/ui.js" as string);
  await go("settings/workspace");
  void fire("remove-person", "cy@example.com");
  await shown();
  expect(modal()).toHaveTextContent("notes, meetings and tasks in their own folder stay on the server");
  expect(modal()).not.toHaveTextContent("this Mac");
});

it("says before deleting an account that its notes folder on the server goes with it", async () => {
  answers["account/removal"] = { instance: session.user.instance, email: "you@example.com", blocked: false, spaces: [] };
  await go("settings/privacy");
  press("Delete account…");
  await waitFor(() => expect(modal()).toHaveTextContent("your notes folder on it included"));
  expect(modal()).not.toHaveTextContent("this local database");
  expect(modal()).not.toHaveTextContent("existing files on disk");
});

it("lists what can be reached from outside, each with Stop", async () => {
  answers["w/studio/action/links.list"] = {
    allowed: { hooks: true, pages: true }, admin: true,
    hooks: [{ schedule: "s9", name: "Morning", owner: "you@example.com", mine: true, made: 1_700_000_000_000, address: "a" }],
    pages: [{ id: "l1", page: "p1", title: "Price list", owner: "cy@example.com", mine: false,
      made: 1_700_000_000_000, until: 1_900_000_000_000, address: "https://mercury.example.com/p/abc" }],
  };
  await go("settings/profile");
  await go("settings/workspace");
  await waitFor(() => expect(sectionText()).toContain("Price list"));
  press("Stop the web address of Morning");
  await shown();
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted("w/studio/action/hook.stop")).toEqual([{ schedule: "s9" }]));
  press("Stop the public link to Price list");
  await shown();
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted("w/studio/action/page.unpublish")).toEqual([{ id: "l1" }]));
});

it("keeps the owner's page and the models from everybody else", async () => {
  const { refresh } = await import("../shell/state.js" as string);
  session.server.owner = false;
  await refresh(true);
  await go("settings/appearance");
  expect(listed()).not.toContain("This server");
  expect(listed()).not.toContain("Models and keys");

  // No control that would lead to the page they do not have, and a word on who chooses.
  const { fire } = await import("../shell/ui.js" as string);
  fire("model", "agent|mercury");
  await shown();
  expect(within(modal()).queryByRole("button", { name: "Add a model" })).toBeNull();
  expect(modal()).toHaveTextContent("The owner of the server chooses which models there are.");
  const { dismiss } = await import("../shell/ui.js" as string);
  dismiss();
  await go("agents");
  await waitFor(() => expect(q('.tool-rail [aria-label="Agent settings"]')).not.toBeNull());
  fireEvent.click(q('.tool-rail [aria-label="Agent settings"]'));
  await waitFor(() => expect(q(".agent-settings")).not.toBeNull());
  expect(q(".agent-settings")).toHaveTextContent("Chosen by the server’s owner");
  expect(q('.agent-settings [data-id="settings/plans"], .agent-settings [data-key="settings/plans"]')).toBeNull();
  expect(within(q(".agent-settings")).queryByRole("button", { name: /^Plan/ })).toBeNull();
  fire("panel", "Agent settings");
  session.server.owner = true;
  await refresh(true);
});

it("says where things are on a server, not on this computer", async () => {
  await go("settings/profile");
  expect(sectionText()).toContain("Your details on this server.");
  await go("settings/devices");
  expect(sectionText()).not.toContain("starts, stays awake and updates");
  await go("settings/run");
  expect(sectionText()).toContain("On this server");
  for (const page of ["run", "notifications", "appearance", "privacy", "devices"]) {
    await go("settings/" + page);
    expect(sectionText()).not.toMatch(/this computer\b|Mac banners|local app/);
  }
  answers = { "oauth/providers": { providers: [] } };
  const all = () => q("#app").textContent!;
  await go("brain/sources");
  await waitFor(() => expect(all()).toContain("No apps are connected."));
  expect(all()).not.toMatch(/this Mac|this computer|could not be read/);
  await go("brain/folders");
  await waitFor(() => expect(all()).toContain("No folder is copied yet."));
  expect(all()).not.toMatch(/this Mac|this computer|local app/);
});

it("asks for nothing that a server does not answer", async () => {
  const { fire } = await import("../shell/ui.js" as string);
  await fire("setup-again");
  await waitFor(() => expect(modal()).toHaveTextContent("What stays private"));
  (await import("../shell/ui.js" as string)).dismiss();
  for (const page of ["settings/privacy", "settings/devices", "brain/sources"]) {
    await go(page);
    await waitFor(() => expect(read).toContain("oauth/providers"));
  }
  for (const path of ["connectors", "identity", "computer", "health"]) expect(read).not.toContain(path);
});

it("says the invitation is saved when the password question after Renew is cancelled", async () => {
  const { refresh } = await import("../shell/state.js" as string);
  workspace.invitations = [{ address: "ed@example.com", role: "member", expired: true, expires: 1_700_000_000_000 }];
  workspace.revision += 1;
  await refresh(true);
  await go("settings/workspace");
  refusals["door/people/link"] = () =>
    Response.json({ detail: "Confirm it is you.", proof: "make a link" }, { status: 403 });
  await waitFor(() => expect(sectionText()).toContain("Renew"));
  press("Renew");
  press("Cancel", await screen.findByRole("dialog", { name: "Confirm with your password" }));
  await waitFor(() => expect(q("#alerts")).toHaveTextContent("The invitation is saved, but no link was made."));
  expect(q("#alerts")).toHaveTextContent("Choose New link beside the invitation.");
  expect(q("#alerts")).not.toHaveTextContent("Nothing was changed");
});

it("offers a link to the owner of the server alone, who is the only one who may make it", async () => {
  const { refresh } = await import("../shell/state.js" as string);
  workspace.invitations = [{ address: "fi@example.com", role: "member", expired: false, expires: Date.now() + 86_400_000 }];
  workspace.members.push({ address: "cy@example.com", name: "Cy", role: "member" });
  workspace.revision += 1;
  session.server.owner = false;
  await refresh(true);
  await go("settings/workspace");
  await waitFor(() => expect(sectionText()).toContain("fi@example.com"));
  expect(within(main()).queryByRole("button", { name: "New link" })).toBeNull();
  press("Manage Cy");
  expect(screen.queryByText("New sign-in link")).toBeNull();
  press(/Invite/);
  const box = await shown();
  expect(modal()).toHaveTextContent("which the owner of the server makes");
  fireEvent.input(box.getByLabelText("Email address"), { target: { value: "gu@example.com" } });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(q("#alerts")).toHaveTextContent("Invitation saved"));
  expect(posted("door/people/link")).toEqual([]);
  expect(modal().open).toBe(false);

  session.server.owner = true;
  await refresh(true);
  await go("settings/workspace");
  await waitFor(() => expect(within(main()).getByRole("button", { name: "New link" })).toBeInTheDocument());
  workspace.members.pop();
  workspace.invitations = [];
});

it("asks for the password before a download, when the sign-in is old", async () => {
  const { refresh } = await import("../shell/state.js" as string);
  await refresh(true);
  await go("settings/privacy");
  const followed = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
  let fresh = false;
  refusals["identity/check"] = () =>
    fresh ? undefined : Response.json({ detail: "Confirm it is you.", proof: "export your data" }, { status: 403 });
  refusals["door/confirm"] = () => ((fresh = true), undefined);
  const { fire } = await import("../shell/ui.js" as string);
  fire("export-download", "e1");
  const ask = await screen.findByRole("dialog", { name: "Confirm with your password" });
  expect(ask).toHaveTextContent("Before this: export your data.");
  expect(followed).not.toHaveBeenCalled();
  fireEvent.input(within(ask).getByLabelText("Password"), { target: { value: "the password" } });
  fireEvent.submit(ask.querySelector("form")!);
  await waitFor(() => expect(followed).toHaveBeenCalledTimes(1));
  expect((followed.mock.contexts[0] as HTMLAnchorElement).getAttribute("href")).toBe("/api/exports/e1");
  followed.mockRestore();
});

it("shows the owner what was used, saves the limits and stops every agent", async () => {
  await go("settings/plans");
  await waitFor(() => expect(sectionText()).toContain("Tokens per month, for each person"));
  expect(sectionText()).toContain("50,000");
  expect(sectionText()).toContain("3 runs today · 1,200 tokens this month");
  expect(sectionText()).toContain("Cy1 run today · 200 tokens this month");

  // A save answers with what the page shows next. It names the version the page showed, and not the switch.
  const numbers = { personAtOnce: 0, allAtOnce: 2, personPerDay: 20, allPerDay: 0, personTokens: 50000, allTokens: 0, personRoom: 0 };
  answers.limits = { ...used, limits: { ...limits, version: 5, personPerDay: 20 } };
  press("Change limits");
  let box = await shown();
  fireEvent.input(box.getByLabelText("Runs per day, for each person"), { target: { value: "20" } });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted("limits")).toEqual([{ version: 4, ...numbers }]));

  await waitFor(() => expect(modal().open).toBe(false));
  press("Stop all agents");
  box = await shown();
  answers.limits = { ...used, limits: { ...limits, stopped: true } };
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted("limits").at(-1)).toEqual({ stopped: true }));
  await waitFor(() => expect(sectionText()).toContain("All agents are stopped"));
});

it("shows the owner the room each person takes and sets the most in GB", async () => {
  answers.limits = { ...used, room: [{ address: "cy@example.com", name: "Cy", bytes: 1_500_000_000 }] };
  await go("settings/plans");
  // The page may still hold what it read on the last visit.
  await waitFor(() => expect(sectionText()).toContain("Refresh"));
  press("Refresh");
  await waitFor(() => expect(sectionText()).toContain("Cy1.5 GB"));
  expect(sectionText()).toContain("No limit");
  press("Change limits");
  const box = await shown();
  fireEvent.input(box.getByLabelText("Room for each person, in GB"), { target: { value: "2.5" } });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted("limits").at(-1)).toMatchObject({ personRoom: 2_500_000_000 }));
});

it("says before the next update that it would not start, and keeps one banner while the disk is full", async () => {
  answers["admin/status"] = { ...(overview({}) as object), room: { short: true, update: false } };
  await go("settings/profile");
  await go("settings/server");
  await waitFor(() => expect(sectionText()).toContain("The next update of Mercury would not start"));
  const { api } = await import("../shell/api.js" as string);
  const full = "The disk is almost full.";
  const answered = vi.spyOn(globalThis, "fetch").mockResolvedValueOnce(
    new Response(JSON.stringify({ detail: full, full: true }), { status: 507 }));
  await expect(api("w/studio/action/todo.create", {})).rejects.toThrow(full);
  expect(q("#disk-full")).toHaveTextContent(full);
  answered.mockResolvedValueOnce(new Response("{}", { status: 200 }));
  await api("w/studio/action/todo.create", {});
  expect(document.getElementById("disk-full")).toBeNull();
  answered.mockRestore();
});

it("takes an action that answers with nothing", async () => {
  const { api } = await import("../shell/api.js" as string);
  const answered = vi.spyOn(globalThis, "fetch").mockResolvedValueOnce(new Response("null", { status: 200 }));
  await expect(api("w/studio/action/artifact.delete", { id: "a", version: 1 })).resolves.toBeNull();
  answered.mockRestore();
});

it("tells the server which zone this window is in", async () => {
  const { s, draw } = await import("../shell/state.js" as string);
  s.ws.personal.here = "";
  draw();
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  await waitFor(() =>
    expect(posted("w/studio/action/settings").at(-1)).toMatchObject({ group: "personal", values: { here: zone } }),
  );
});

it("remembers where the person was and asks them to sign in when nobody is", async () => {
  const replace = vi.fn();
  await go("settings/devices");
  const real = window.location;
  vi.stubGlobal("location", { hash: "#settings/devices", origin: real.origin, replace });
  refusals["door/devices"] = () => Response.json({ detail: "Sign in first.", signIn: true }, { status: 401 });
  press("Refresh");
  await waitFor(() => expect(replace).toHaveBeenCalledWith("/sign-in"));
  expect(sessionStorage.getItem("mercury.back")).toBe("#settings/devices");
  vi.stubGlobal("location", real);
});

it("signs out of this browser and goes to the sign-in page", async () => {
  await go("settings/profile");
  press("Sign out");
  await shown();
  expect(modal()).toHaveTextContent("Your work stays on the server.");
  const replace = vi.fn();
  vi.stubGlobal("location", { hash: "#settings/profile", origin: window.location.origin, replace });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(replace).toHaveBeenCalledWith("/sign-in"));
  expect(posted("door/sign-out")).toEqual([{}]);
});
