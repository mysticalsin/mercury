/// <reference types="vite/client" />
// The Brain as files: the switch and its plain words, and in To review the files that are gone and
// the words that differ. Drawn by the real shell, and not at all on a server.
import { fireEvent, waitFor, within } from "@testing-library/react";
import { afterAll, beforeAll, beforeEach, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

const me = fixture.workspace.actor;
const posted: [string, any][] = [];
let data: any;
let server: object | null = null;
let refresh: (session?: boolean) => Promise<void>;

const record = (kind: string, id: string, more: object = {}) => ({
  kind, id, workspace: "studio", owner: me, scope: "private", version: 1, created: 1, updated: 1, ...more,
});
const knowledge = (id: string, more: object = {}) =>
  record("knowledge", id, { title: id, text: id + " text", description: "", area: "Business", slot: "",
    state: "approved", source: "src", ...more });
const files = (more: object = {}) =>
  record("brainFiles", "brainFiles", { on: false, folder: "", sources: "", gone: [], unmatched: [], unread: [], problem: "",
    rebuilt: 0, ...more });
const on = (more: object = {}) => files({ on: true, folder: "Brain", sources: "Sources", ...more });

function answer(path: string, body?: any): unknown {
  if (body !== undefined) posted.push([path.replace("w/studio/", ""), body]);
  if (path === "session") {
    return { ...fixture.session, server, capabilities: { ...(fixture.session as any).capabilities, desk: !server } };
  }
  if (path === "w/studio") return data;
  if (path === "catalog") return { agents: [], teams: [], skills: {}, apps: [], discoveryRules: {},
    areas: ["Business"], kinds: ["Documents"], faces: ["orbit"] };
  if (path === "models") return { status: "ready", enabled: true, available: [], missing: [], models: ["Local tools"] };
  if (path === "w/studio/revision") return { workspace: data.revision, user: data.userRevision, listener: 1 };
  if (body !== undefined) return {};
}

const q = <T extends HTMLElement = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const app = () => within(q("#app"));
const dialog = () => within(q("#dialog"));
const click = (el: Element) => new Promise((resolve) => { fireEvent.click(el); setTimeout(resolve, 0); });
const sent = (path: string) => posted.filter(([to]) => to === path).map(([, body]) => body);
const toggle = () => app().queryByRole("switch", { name: "Also keep the Brain as files in your folder" });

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
  server = null;
  const box = q<HTMLDialogElement>("#dialog");
  box.open = false;
  box.replaceChildren();
  data = { ...structuredClone(fixture.workspace), revision: data.revision };
});
afterAll(() => vi.unstubAllGlobals());

it("says what would be written and writes nothing before a yes", async () => {
  await go("brain", [files()]);
  expect(toggle()).toHaveAttribute("aria-checked", "false");
  expect(q("#app")).toHaveTextContent("A folder kept by iCloud, OneDrive or Dropbox is copied by that service.");
  expect(q("#app")).toHaveTextContent("nothing from a locked note");
  await click(toggle()!);
  expect(sent("action/brainfiles.switch")).toEqual([]);
  await click(dialog().getByRole("button", { name: "Write the files" }));
  await waitFor(() => expect(sent("action/brainfiles.switch")).toEqual([{ on: true }]));
});

it("asks what becomes of the files when switched off, keeping first", async () => {
  await go("brain", [on()]);
  expect(q("#app")).toHaveTextContent("Written to Brain and Sources, in your notes folder.");
  await click(toggle()!);
  expect(dialog().getByRole("radio", { name: /Keep them as they are/ })).toBeChecked();
  await click(dialog().getByRole("radio", { name: /trash/ }));
  await click(dialog().getByRole("button", { name: "Switch off" }));
  await waitFor(() => expect(sent("action/brainfiles.switch")).toEqual([{ on: false, trash: true }]));
});

it("is beside the folders in Settings, and says what did not come back and what is not written", async () => {
  await go("settings/devices", [on({ rebuilt: 3, problem: "The disk is full." })]);
  expect(toggle()).toHaveAttribute("aria-checked", "true");
  expect(q("#app")).toHaveTextContent("3 things were filled in from these files. Chats, reviews and who read what");
  expect(q("#app")).toHaveTextContent("Not everything is written: The disk is full. Mercury tries again.");
});

it("offers in To review to write a file that is gone again, or to remove the item", async () => {
  const gone = [{ id: "price", version: 1, title: "price", path: "Brain/Studio/Business/price.md" }];
  await go("brain/review", [knowledge("price"), on({ gone })]);
  expect(q("#app")).toHaveTextContent("The file Brain/Studio/Business/price.md is gone. Nothing was removed from the Brain.");
  expect(q("#app")).not.toHaveTextContent("All caught up");
  await click(app().getByRole("button", { name: "Write it again: price" }));
  await waitFor(() => expect(sent("action/brainfiles.write")).toEqual([{ id: "price" }]));
  await click(app().getByRole("button", { name: "Remove from the Brain: price" }));
  await click(dialog().getByRole("button", { name: "Remove" }));
  await waitFor(() => expect(sent("action/brain.delete")).toEqual([{ id: "price", version: 1 }]));
});

it("shows both when the words differ and lets the person choose", async () => {
  const rival = knowledge("other", { title: "price", text: "45 euros", state: "pending", rivalOf: "price" });
  await go("brain/review", [knowledge("price", { text: "50 euros" }), rival, on()]);
  expect(q(".review-card")).toHaveTextContent(/In the Brain now.*50 euros.*In the file.*45 euros/s);
  await click(app().getByRole("button", { name: "Keep the file’s words" }));
  await waitFor(() => expect(sent("action/brainfiles.choose")).toEqual([{ id: "other", keep: "file" }]));
});

it("offers none of it on a server", async () => {
  server = { name: "Studio server", owner: true };
  await go("brain", [files()]);
  expect(toggle()).toBeNull();
  await go("settings/devices", [files()]);
  expect(toggle()).toBeNull();
});
