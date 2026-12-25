/// <reference types="vite/client" />
// Loads the interface as one window of the Mac app, with a recorded native side and a small server.
import { afterAll, expect, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

export interface Signal {
  type: string;
  [key: string]: unknown;
}
interface Call {
  command: string;
  args: Record<string, unknown>;
}

const everything = ["dock", "notch", "ask", "menuBar", "shortcuts", "notifications", "permissions", "openAtLogin", "keepAwake",
  "links", "reveal", "pickFolder", "browser", "confirm", "frontApp", "displays", "computerSound", "quit"];

export const { workspace, session } = structuredClone(fixture);
export const entries = workspace.entries as Record<string, unknown>[];
export const calls: Call[] = [];
export const answers: Record<string, unknown> = { sync: [], permission: "granted", displays: [] };
export const actions: { path: string; body: Record<string, unknown> }[] = [];

let hear: (event: { payload: Signal }) => void = () => {};
/** A message from the app to this window. */
export const signal = (payload: Signal) => hear({ payload });
export const called = (command: string) => calls.filter((call) => call.command === command).map((call) => call.args);

export const job = (more: object) => ({
  kind: "job",
  id: "a".repeat(32),
  thread: "main",
  agent: "mercury",
  agentName: "Mercury",
  owner: workspace.actor,
  workspace: "studio",
  version: 1,
  created: Date.now(),
  updated: Date.now(),
  prompt: "Say hello",
  status: "running",
  result: "",
  steps: [],
  attachments: [],
  citations: [],
  ...more,
});

function answer(path: string): unknown {
  if (path === "catalog")
    return { discoveryRules: [], agents: [], teams: [], skills: [], apps: [], areas: {}, kinds: [], faces: [] };
  if (path === "session") return session;
  if (path === "w/studio") return structuredClone(workspace);
  if (path === "w/studio/revision")
    return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 };
}

// An open window keeps asking the server for news. The page is gone after the last test, so close it first.
const waiting: ReturnType<typeof setTimeout>[] = [];

afterAll(async () => {
  const { s } = await import("../shell/state.js");
  Object.assign(s, { closed: true });
  waiting.forEach(clearTimeout);
  // What watches the page hears of its end while there still is a document.
  document.body.replaceChildren();
  await Promise.resolve();
});

/** Something changed on the server. The window reads it at once. */
export async function change(update: () => void) {
  update();
  workspace.revision += 1;
  const { changed, s } = await import("../shell/state.js");
  changed();
  await vi.waitFor(() => expect(s).toMatchObject({ ws: { revision: workspace.revision } }));
}

export async function open(view: "main" | "dock" | "notch" | "ask") {
  Object.defineProperty(window, "__MERCURY__", {
    value: { view, platform: "macos", version: "0.1.0", inset: 78, abilities: view === "main" ? everything : ["links", "reveal", "displays"] },
  });
  Object.defineProperty(window, "__TAURI_INTERNALS__", {
    value: {
      transformCallback(handler: typeof hear) {
        hear = handler;
        return 1;
      },
      unregisterCallback() {},
      async invoke(command: string, args: Record<string, unknown>) {
        calls.push({ command, args });
        return answers[command] ?? null;
      },
    },
  });
  document.body.innerHTML = page.split("<body>")[1].split("<script")[0];
  vi.stubGlobal("EventSource", undefined);
  // The page is gone after the last test, so nothing it still waits for may run.
  const wait = setTimeout;
  vi.stubGlobal("setTimeout", (...rest: Parameters<typeof setTimeout>) => {
    const timer = wait(...rest);
    waiting.push(timer);
    return timer;
  });
  vi.stubGlobal("ResizeObserver", class {
    observe() {}
    disconnect() {}
  });
  // Missing from jsdom.
  vi.stubGlobal("PointerEvent", MouseEvent);
  document.elementFromPoint ??= () => null;
  Element.prototype.scrollIntoView ??= () => {};
  vi.stubGlobal("focus", () => {});
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  const configuredFolders: { label: string; path: string; allowSave: boolean; exists: boolean; fromCli: boolean }[] = [];
  const caps = session.capabilities as { folders: string[]; saveFolders: string[] };
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    const path = url.replace("/api/", "");
    if (path === "folders/configured" && (!init?.method || init.method === "GET")) {
      return Response.json({ folders: configuredFolders });
    }
    if (path === "folders/configured" && init?.method === "POST") {
      const body = JSON.parse(String(init.body));
      actions.push({ path, body });
      const folder = { label: body.label, path: body.path, allowSave: !!body.allowSave, exists: true, fromCli: false };
      configuredFolders.push(folder);
      caps.folders = configuredFolders.map((f) => f.label);
      caps.saveFolders = configuredFolders.filter((f) => f.allowSave).map((f) => f.label);
      return Response.json({ folder, folders: configuredFolders });
    }
    if (path.startsWith("folders/configured/") && init?.method === "PATCH") {
      const label = decodeURIComponent(path.slice("folders/configured/".length));
      const body = JSON.parse(String(init.body));
      actions.push({ path, body });
      const found = configuredFolders.find((f) => f.label === label);
      if (!found) return Response.json({ detail: "Not found" }, { status: 404 });
      found.allowSave = !!body.allowSave;
      caps.saveFolders = configuredFolders.filter((f) => f.allowSave).map((f) => f.label);
      return Response.json({ folder: found, folders: configuredFolders });
    }
    if (path.startsWith("folders/configured/") && init?.method === "DELETE") {
      const label = decodeURIComponent(path.slice("folders/configured/".length));
      actions.push({ path, body: {} });
      const idx = configuredFolders.findIndex((f) => f.label === label);
      if (idx === -1) return Response.json({ detail: "Not found" }, { status: 404 });
      configuredFolders.splice(idx, 1);
      caps.folders = configuredFolders.map((f) => f.label);
      caps.saveFolders = configuredFolders.filter((f) => f.allowSave).map((f) => f.label);
      return Response.json({ removed: true, folders: configuredFolders });
    }
    if (init?.method === "POST") {
      actions.push({ path, body: JSON.parse(String(init.body)) });
      return Response.json({ previous: {}, saved: {} });
    }
    const body = answer(path);
    return body ? Response.json(body) : Response.json({ detail: "Not here." }, { status: 404 });
  });
  Object.assign(workspace.personal, { dock: true, notch: true });
  await import("../shell/main.js");
}
