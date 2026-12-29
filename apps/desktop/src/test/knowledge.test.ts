// What the company knows, as a person sees it: drawn by the real shell.
import { fireEvent, render, waitFor, within } from "@testing-library/react";
import { createElement } from "react";
import { SourceChip } from "../mercury/components/SourceChip";
import { afterAll, beforeAll, beforeEach, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

const me = fixture.workspace.actor;
const posted: [string, any][] = [];
let data: any;
let extra: Record<string, unknown> = {};
let capabilities: object = {};
let refresh: (session?: boolean) => Promise<void>;

const record = (kind: string, id: string, more: object = {}) => ({
  kind, id, workspace: "studio", owner: me, scope: "private", version: 1, created: 1, updated: 1, ...more,
});
const source = (id: string, more: object = {}) =>
  record("source", id, { title: id + " source", type: "Memory", enabled: true, original: "o", ...more });
const knowledge = (id: string, area: string, more: object = {}) =>
  record("knowledge", id, { title: id, text: id + " text", description: "", area, slot: "", state: "approved",
    source: "src", ...more });

function answer(path: string, body?: any): unknown {
  if (body !== undefined && !(path in extra)) posted.push([path.replace("w/studio/", ""), body]);
  if (path in extra) return extra[path];
  if (path === "catalog") return { agents: [], teams: [], skills: {}, apps: [], discoveryRules: {},
    areas: ["Business", "People"], kinds: ["Documents"], faces: ["orbit"] };
  if (path === "models") return { status: "ready", enabled: true, available: [], missing: [], models: ["Local tools"] };
  if (path === "session") return { ...fixture.session, capabilities: { ...(fixture.session as any).capabilities, ...capabilities } };
  if (path === "w/studio") return data;
  if (path === "w/studio/revision") return { workspace: data.revision, user: data.userRevision, listener: 1 };
  if (path.endsWith("/reconnect")) return { connection: { id: "c1", name: "Slack", status: "connected" }, tools: [], agents: [] };
  if (body !== undefined) return { id: "made", state: "approved" };
}

const q = <T extends HTMLElement = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const app = () => within(q("#app"));
const dialog = () => within(q("#dialog"));
const click = (el: Element) => new Promise((resolve) => { fireEvent.click(el); setTimeout(resolve, 0); });
const sent = (path: string) => posted.filter(([to]) => to === path).map(([, body]) => body);

async function go(route: string, records: object[] = []) {
  data.revision += 1;
  data.entries = [...structuredClone(fixture.workspace.entries), ...records];
  if (location.hash !== "#" + route) {
    const moved = new Promise((resolve) => window.addEventListener("hashchange", resolve, { once: true }));
    location.hash = "#" + route;
    await moved;
  }
  await refresh(true);
}

beforeAll(async () => {
  data = structuredClone(fixture.workspace);
  document.body.innerHTML = page.split("<body>")[1].split("<script")[0];
  vi.stubGlobal("EventSource", class extends EventTarget { close() {} });
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    const sentBody = typeof init?.body === "string" ? JSON.parse(init.body) : init?.body ? {} : undefined;
    const body = answer(url.replace("/api/", "").split("?")[0], sentBody);
    return body ? Response.json(body) : Response.json({ detail: "Not here." }, { status: 404 });
  });
  const every = globalThis.setInterval;
  vi.stubGlobal("setInterval", (run: () => void, ms: number) => (ms === 380 ? 0 : every(run, ms)));
  location.hash = "#canvas";
  await import("../shell/main.js");
  refresh = (await import("../shell/state.js")).refresh as never;
  await waitFor(() => expect(q("nav")).toBeTruthy());
}, 60_000);

beforeEach(() => {
  posted.length = 0;
  extra = {};
  capabilities = {};
  const box = q<HTMLDialogElement>("#dialog");
  box.open = false;
  box.replaceChildren();
  data = { ...structuredClone(fixture.workspace), revision: data.revision };
});
afterAll(() => vi.unstubAllGlobals());

it("lists connected apps as read live or copied and asks what becomes of the copies, keeping first", async () => {
  extra = {
    "oauth/providers": { providers: [{ id: "google_gmail", name: "Gmail", connected: true, syncedCount: 3,
      lastError: "Please sign in again.", lastSyncAt: null, paused: false }] },
    connectors: { connectors: [] },
    connections: { connections: [{ id: "c1", name: "Slack", status: "connected", blocked: false }] },
    "oauth/google_gmail/disconnect": { providers: [], removedCopies: 0 },
  };
  await go("brain/sources", [source("src")]);
  await waitFor(() => expect(app().getByText("Gmail")).toBeInTheDocument());
  const rows = [...document.querySelectorAll(".connected-source")].map((row) => row.textContent!.replace(/\s+/g, " "));
  expect(rows[0]).toMatch(/Gmail.*3 copies.*Copied.*Sign-in ran out.*Reconnect.*Disconnect/);
  expect(rows[1]).toMatch(/Slack.*Read live.*Connected/);
  await click(app().getByRole("button", { name: "Disconnect" }));
  expect(q("#dialog")).toHaveTextContent("There are 3 copies of its content on this Mac.");
  expect(dialog().getByRole("radio", { name: "Keep the 3 copies" })).toBeChecked();
});

it("offers the sign-in page of a copied account where no browser could be opened", async () => {
  const gmail = { id: "google", name: "Drive", connected: true, syncedCount: 3, lastError: "Please sign in again." };
  extra = {
    "oauth/providers": { providers: [gmail] }, connectors: { connectors: [] }, connections: { connections: [] },
    "oauth/google/start": { authorizeUrl: "https://accounts.example.com/sign-in", launchedBrowser: false },
  };
  const now = vi.spyOn(Date, "now").mockReturnValue(Date.now() + 60_000);
  await go("brain/sources");
  await waitFor(() => expect(app().getByText("Drive")).toBeInTheDocument());
  await click(app().getByRole("button", { name: "Reconnect" }));
  await waitFor(() => expect(dialog().getByRole("link", { name: "Open sign-in page" })).toHaveAttribute("href", "https://accounts.example.com/sign-in"));
  now.mockRestore();
});

it("signs a live app in again from Sources", async () => {
  const slack = { id: "c1", name: "Slack", status: "needs_sign_in", blocked: false, fields: [] };
  extra = {
    "oauth/providers": { providers: [] }, connectors: { connectors: [] }, connections: { connections: [slack] },
    "connections/c1": { connection: slack, tools: [], agents: [] },
  };
  // The list read by the test before is good for 15 seconds, so this one moves the clock on.
  const now = vi.spyOn(Date, "now").mockReturnValue(Date.now() + 120_000);
  await go("brain/sources");
  await waitFor(() => expect(app().getByText("Slack")).toBeInTheDocument());
  await click(app().getByRole("button", { name: "Reconnect" }));
  await waitFor(() => expect(sent("connections/c1/reconnect")).toEqual([{ values: {} }]));
  now.mockRestore();
});

it("says when saved knowledge is searched by words only, and offers to let a cloud model see pictures", async () => {
  capabilities = { meaningSearch: false, pictureModels: { local: null, cloud: "Cloud · eyes" } };
  await go("brain/sources");
  expect(q("#app")).toHaveTextContent("by words only, because the on-device search model is not installed");
  expect(q("#app")).toHaveTextContent("A yes covers only pictures you add by hand afterwards.");
  await click(app().getByRole("button", { name: "Allow it to describe my pictures" }));
  await waitFor(() => expect(sent("action/brain.pictures")).toEqual([{ cloud: true }]));
});

it("adds each file on its own and names the ones it refused and why", async () => {
  extra = { "w/studio/upload": { id: "a1" } };
  await go("brain");
  await click(q('[data-cmd="source-picker"]'));
  await click(dialog().getByRole("button", { name: /Files and notes/ }));
  await click(dialog().getByRole("button", { name: "Document" }));
  const zone = q("#dialog fieldset:not([disabled]) .add-drop");
  fireEvent.drop(zone, { dataTransfer: { files: [new File(["x"], "old.doc"), new File(["x"], "new.txt")], getData: () => "" } });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(q("#dialog .refused-files")).toHaveTextContent("1 added. 1 refused:"));
  expect(q("#dialog .refused-files")).toHaveTextContent("old.doc: Old Word files are not read. Save it as a .docx file.");
});

it("says in the window that a document was kept without its words, and why", async () => {
  extra = { "w/studio/upload": { id: "a1", unread: "This file is protected by a password." } };
  await go("brain");
  await click(q('[data-cmd="source-picker"]'));
  await click(dialog().getByRole("button", { name: /Files and notes/ }));
  await click(dialog().getByRole("button", { name: "Document" }));
  const zone = q("#dialog fieldset:not([disabled]) .add-drop");
  fireEvent.drop(zone, { dataTransfer: { files: [new File(["x"], "offer.pdf")], getData: () => "" } });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(q("#dialog .refused-files")).toHaveTextContent("1 added. 1 kept without their words:"));
  expect(q("#dialog .refused-files")).toHaveTextContent("offer.pdf: This file is protected by a password.");
});

it("says when a document is already in the Brain", async () => {
  extra = { "w/studio/upload": { id: "a1", knowledge: "k1", existing: true } };
  await go("brain");
  await click(q('[data-cmd="source-picker"]'));
  await click(dialog().getByRole("button", { name: /Files and notes/ }));
  await click(dialog().getByRole("button", { name: "Document" }));
  fireEvent.drop(q("#dialog fieldset:not([disabled]) .add-drop"), { dataTransfer: { files: [new File(["x"], "call.txt")], getData: () => "" } });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(q("#dialog .refused-files")).toHaveTextContent("call.txt is already in the Brain."));
});

it("restores deleted knowledge and names the agent that handles a contact", async () => {
  await go("brain/review", [record("deletedKnowledge", "gone", { title: "Opening", area: "Business", until: 1 })]);
  await click(app().getByRole("button", { name: "Restore" }));
  await waitFor(() => expect(sent("action/brain.restore")).toEqual([{ id: "gone" }]));
  await go("brain/people", [source("src"), record("agent", "scout", { name: "Scout", title: "", tools: [] }),
    knowledge("Ada", "People", { slot: "Team" })]);
  await click(app().getByRole("button", { name: /Ada/ }));
  fireEvent.change(dialog().getByLabelText("Agent that handles contact"), { target: { value: "scout" } });
  await waitFor(() => expect(sent("action/brain.handler")).toEqual([{ id: "Ada", version: 1, agent: "scout" }]));
});

it("offers a line from a document for an empty part of the brief and saves it only on a yes", async () => {
  extra = { "w/studio/action/brain.lines": { lines: [{ id: "doc", version: 4, line: "We deliver in one day.", title: "Handbook" }] } };
  await go("brain/business", [source("src")]);
  await waitFor(() => expect(app().getAllByText("We deliver in one day.").length).toBeGreaterThan(0));
  expect(q(".brief-line")).toHaveTextContent("From Handbook");
  expect(sent("action/brain.brief")).toEqual([]);
  await click(app().getAllByRole("button", { name: "Use this line" })[0]);
  await waitFor(() => expect(sent("action/brain.brief")).toEqual([
    { id: "doc", version: 4, line: "We deliver in one day.", area: "Business", slot: "What we sell" }]));
});

it("lets the person choose how many pages of a site to read, and lists the ones that could not be read", async () => {
  await go("brain/website/w1", [record("website", "w1", { title: "Acme", url: "https://acme.example/", status: "partial",
    addresses: ["https://acme.example/", "https://acme.example/a"], todo: [], excluded: [], limit: 50, capped: true,
    cadence: "By hand", due: 0, checked: 0, error: "", passId: "p", room: "", agent: "",
    report: [{ url: "https://acme.example/a", outcome: "Failed", detail: "The page did not answer.", checked: 1 }] })]);
  expect(q("#app")).toHaveTextContent("Could not be read · 1");
  expect(q("#app")).toHaveTextContent("The page did not answer.");
  expect(q("#app")).toHaveTextContent("limit of 50 pages");
  await go("brain/sources");
  await click(q('[data-cmd="source-picker"]'));
  await click(dialog().getByRole("button", { name: /Website/ }));
  await click(dialog().getByRole("button", { name: "The whole site" }));
  fireEvent.change(dialog().getByLabelText("Read up to"), { target: { value: "200" } });
  fireEvent.input(dialog().getByLabelText("Website URL"), { target: { value: "https://acme.example" } });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(sent("action/website.add")[0]?.pages).toBe(200));
  // The form moves on to the new website, which closes what is open.
  await waitFor(() => expect(location.hash).toBe("#brain/website/made"));
  await new Promise((resolve) => setTimeout(resolve, 20));
});

it("shows the room left in the folder picker and names the subfolders it does not take", async () => {
  capabilities = { folders: ["Board"] };
  extra = { "w/studio/folder-files": { binding: "1:2", directories: ["Old/"], files: [{ path: "a.txt", size: 10 }],
    skipped: {}, omitted: 0, room: { used: 2_000_000, left: 5_000_000_000 } } };
  await go("brain/folders");
  await click(app().getByRole("button", { name: /Connect folder/ }));
  await waitFor(() => expect(q('#dialog [data-cmd="folder-preview"]')).toBeTruthy());
  await click(q('#dialog [data-cmd="folder-preview"]'));
  await waitFor(() => expect(q("#dialog .folder-room")).toHaveTextContent("2.0 MB"));
  expect(q("#dialog .folder-room")).toHaveTextContent("5.0 GB is left");
  await click(dialog().getByRole("checkbox", { name: /Old\// }));
  expect(q("#dialog .folder-left-out")).toHaveTextContent("Subfolders not taken: Old/");
});

it("draws a large folder a screenful at a time and reaches the rest by searching", async () => {
  capabilities = { folders: ["Board"] };
  const files = Array.from({ length: 1500 }, (_, n) => ({ path: `f${String(n).padStart(4, "0")}.txt`, size: 10 }));
  extra = { "w/studio/folder-files": { binding: "1:2", directories: [], files, skipped: {}, omitted: 0 } };
  await go("brain/folders");
  await click(app().getByRole("button", { name: /Connect folder/ }));
  await click(q('#dialog [data-cmd="folder-preview"]'));
  await waitFor(() => expect(q("#dialog .folder-total")).toHaveTextContent("1500 of 1500 files"));
  expect(document.querySelectorAll("#dialog .folder-choice").length).toBe(500);
  expect(q("#dialog .folder-more")).toHaveTextContent("1001 more not shown");
  fireEvent.input(q('#dialog input[type="search"]'), { target: { value: "f1499" } });
  expect(dialog().getByRole("checkbox", { name: /f1499/ })).toBeChecked();
});

it("lists a file an agent wrote when asked among those saved from chat", async () => {
  capabilities = { folders: ["Board"] };
  await go("brain/folder/f1", [record("folder", "f1", { name: "Board", status: "Sync complete", manifest: {}, checked: 1,
    changes: 0, skipped: {}, omitted: 0, issue: "", saved: [{ job: "j1", path: "note.md", at: 1 }] }),
  record("job", "j1", { agentName: "Mercury", status: "completed", prompt: "p" })]);
  expect(q("#app")).toHaveTextContent("Saved from chat");
  expect(q("#app")).toHaveTextContent("note.md");
});

it("lists what an agent saved in its own folder beside its other files", async () => {
  extra = { "w/studio/action/agent.folder": { files: [{ name: "report.md", path: "/tmp/x/report.md", size: 3, updated: 1 }], more: false } };
  await go("agents/mercury", []);
  const { s, draw } = await import("../shell/state.js");
  s.rail = "Files";
  draw();
  await waitFor(() => expect(q("#app")).toHaveTextContent("report.md"));
  expect(q("#app")).toHaveTextContent("In its own folder");
});


it("marks the passage of a Brain record that a citation in Ask opens", async () => {
  await go("brain", [source("src"), knowledge("Refunds", "Business", { text: "Ask first.\nRefunds take 30 days.\nKeep the receipt." })]);
  const { markNext } = await import("../mark");
  const chip = render(createElement(SourceChip, { kind: "knowledge", id: "Refunds", title: "Refunds", go: () => {},
    opening: () => markNext("Refunds", "Refunds take 30 days."), children: "Refunds source" }));
  await click(chip.getByRole("button", { name: "Refunds source" }));
  await waitFor(() => expect(q("#dialog mark").textContent).toBe("Refunds take 30 days."));
  chip.unmount();
});
