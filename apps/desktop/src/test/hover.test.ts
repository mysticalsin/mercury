/// <reference types="vite/client" />
import { fireEvent, screen, waitFor } from "@testing-library/react";
import { afterAll, beforeAll, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

class Stream extends EventTarget {
  static CLOSED = 2;
  static all: Stream[] = [];
  readyState = 1;
  onopen = () => {};
  onerror = () => {};
  constructor() {
    super();
    Stream.all.push(this);
  }
  close() {}
}

const off = {
  enabled: false,
  available: true,
  supported: true,
  permissions: null as null | Record<string, boolean>,
  model: "",
  models: ["Ollama · llama"],
  onDeviceOnly: true,
  state: "idle",
  running: false,
  pending: null as null | Record<string, unknown>,
  steps: [] as { message: string; reason: string }[],
  answer: "",
  error: "",
};
let hover = structuredClone(off);
const sent: [string, unknown][] = [];

function reply(path: string, body: unknown): unknown {
  if (path === "catalog") return { discoveryRules: [], agents: [], teams: [], skills: [], apps: [], areas: {}, kinds: [], faces: [] };
  if (path === "session") return fixture.session;
  if (path === "w/studio") return fixture.workspace;
  if (path === "w/studio/revision") {
    const { revision, userRevision } = fixture.workspace;
    return { workspace: revision, user: userRevision, archive: { state: "none" }, listener: 1 };
  }
  if (path === "hover") return hover;
  if (!path.startsWith("hover/")) return undefined;
  sent.push([path, body]);
  if (path === "hover/start") {
    hover = { ...hover, enabled: true, permissions: { accessibility: false, capture: true, monitor: true } };
  }
  if (path === "hover/ask") {
    const card = { nonce: "n1", label: "Mac setting: volume down", details: "Change a setting of this Mac: <b>volume down</b>", reason: "Mercury asks before anything changes", expires: 0 };
    hover = { ...hover, running: true, state: "review", pending: card };
    return { id: "1" };
  }
  if (path === "hover/approve") hover = { ...hover, running: false, state: "idle", pending: null, answer: "Volume turned down" };
  if (path === "hover/off") hover = structuredClone(off);
  return hover;
}

// The open window keeps asking for news. Stop it before the page goes.
afterAll(async () => {
  const { s } = await import("../shell/state.js" as string);
  s.closed = true;
});

beforeAll(async () => {
  document.body.innerHTML = page.split("<body>")[1].split("<script")[0];
  vi.stubGlobal("EventSource", Stream);
  vi.stubGlobal("ResizeObserver", class {
    observe() {}
    disconnect() {}
  });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  vi.stubGlobal("fetch", async (url: string, options?: { body?: string }) => {
    const body = reply(url.replace("/api/", ""), options?.body ? JSON.parse(options.body) : undefined);
    return body ? Response.json(body) : Response.json({ detail: "Not here." }, { status: 404 });
  });
  location.hash = "#settings/hover";
  await import("../shell/main.js");
  await screen.findByRole("heading", { level: 1, name: "Hover" });
}, 60_000);

it("starts off, says what Hover can see and do, and asks macOS for nothing", async () => {
  expect(await screen.findByText("Hover is off")).toBeInTheDocument();
  expect(screen.getByText(/^Password managers and web vaults/)).toHaveTextContent(/vault you host yourself cannot be recognized/);
  expect(screen.queryByRole("textbox", { name: "What Hover should do" })).toBeNull();
  expect(screen.getByText(/phone companion/)).toBeInTheDocument();
  expect(sent).toEqual([]);
});

it("shows the exact action before anything happens, then the result", async () => {
  fireEvent.click(await screen.findByRole("button", { name: "Turn on Hover" }));
  // The page is drawn again after each answer, so wait until it has settled.
  await waitFor(() => expect(screen.getByRole("button", { name: "Allow…" })).toBeInTheDocument());
  await new Promise((resolve) => setTimeout(resolve, 100));
  const box = screen.getByRole("textbox", { name: "What Hover should do" });
  fireEvent.input(box, { target: { value: "volume down" } });
  fireEvent.submit(box.closest("form") as HTMLFormElement);
  const card = await screen.findByRole("alertdialog", { name: "Hover asks first" });
  // What the server says is shown as text, never as markup.
  expect(card.textContent).toContain("Change a setting of this Mac: <b>volume down</b>");
  expect(screen.getByRole("button", { name: "Stop" })).toBeInTheDocument();
  expect(sent).toContainEqual(["hover/ask", { text: "volume down" }]);
  expect(sent.some(([path]) => path === "hover/approve")).toBe(false);
  // The second half of a double click must not answer a card that just appeared.
  fireEvent.click(screen.getByRole("button", { name: "Do it once" }));
  await new Promise((resolve) => setTimeout(resolve, 100));
  expect(sent.some(([path]) => path === "hover/approve")).toBe(false);
  await waitFor(() => expect(screen.getByRole("button", { name: "Do it once" })).toBeEnabled(), { timeout: 3000 });
  fireEvent.click(screen.getByRole("button", { name: "Do it once" }));
  await waitFor(() => expect(screen.getByText("Volume turned down")).toBeInTheDocument());
  expect(sent).toContainEqual(["hover/approve", { nonce: "n1" }]);
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

it("says why it is paused and can carry on", async () => {
  hover = { ...hover, running: true, state: "paused" };
  Stream.all.at(-1)?.dispatchEvent(new MessageEvent("hover", { data: "{}" }));
  fireEvent.click(await screen.findByRole("button", { name: "Resume" }));
  await waitFor(() => expect(sent).toContainEqual(["hover/resume", {}]));
  hover = { ...hover, running: false, state: "idle" };
  // Ends the polling, so no timer outlives the page.
  Stream.all.at(-1)?.dispatchEvent(new MessageEvent("hover", { data: "{}" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Stop" })).toBeNull());
});

it("says that a picture of the window is read and never kept or sent", async () => {
  expect(screen.getByText(/takes a picture of the window in memory/)).toHaveTextContent(/never keeps or sends it/);
});

it("redraws when the server says Hover has something new, and turns off", async () => {
  hover = { ...hover, error: "Choose a model for Hover in Settings, then ask again." };
  Stream.all.at(-1)?.dispatchEvent(new MessageEvent("hover", { data: "{}" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Choose a model");
  fireEvent.click(screen.getByRole("button", { name: "Turn off" }));
  await waitFor(() => expect(screen.getByText("Hover is off")).toBeInTheDocument());
});

it("does not say Mercury has no voice, only that Hover takes no spoken requests", async () => {
  location.hash = "#settings/hover";
  await waitFor(() => expect(document.querySelector("#app")).toHaveTextContent("Hover takes typed requests only"));
  expect(document.querySelector("#app")).toHaveTextContent("To talk with Mercury by voice, open Settings, Mercury.");
  expect(document.querySelector("#app")).not.toHaveTextContent("Not in Mercury yet");
  expect(document.querySelector("#app")).not.toHaveTextContent("Voice, phone and more");
});

it("does not claim that an agent can change the Mac's settings", async () => {
  const about = await screen.findByText(/private agent you tick/);
  expect(about.textContent?.split("private agent you tick")[1]).toMatch(/press, type, choose, use menus, scroll and open apps/);
  expect(about).not.toHaveTextContent("settings");
});
