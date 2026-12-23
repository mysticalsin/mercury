/// <reference types="vite/client" />
// What a person sees about models: the menu, the keys and plans page, and a stopped run.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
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

const soon = Math.floor(Date.now() / 1000) + 7200;
const offer = (provider: string, payer: string, more = {}) =>
  ({ provider, payer, onDevice: payer === "mac", effort: payer !== "mac", images: false, windows: [], ...more });
const offers: Record<string, object> = {
  "Ollama · qwen": offer("Ollama", "mac"),
  "Ollama · big:cloud": offer("Ollama", "server"),
  "Anthropic · opus": offer("Anthropic", "key"),
  "Claude Code · sonnet": offer("Claude Code", "plan", { windows: [{ name: "seven_day", used: 0.6, resets_at: soon, out: false }] }),
  "Codex · gpt": offer("Codex", "plan", { windows: [{ name: "five_hour", used: null, resets_at: soon, out: true }] }),
};
const models = ["Local tools", ...Object.keys(offers)];

const workspace = structuredClone(fixture.workspace) as any;
const me = workspace.actor;
const run = (id: string, more: object) => ({
  kind: "job", id, workspace: "studio", owner: me, scope: "private", version: 1, created: Date.now() - 1000,
  updated: Date.now() - 1000, thread: "main", agent: "mercury", agentName: "Mercury", status: "failed", prompt: id,
  steps: [], attachments: [], citations: [], wait: "", model: "Codex · gpt", location: "Local",
  permission: "Ask me first", started: 1, ended: Date.now(), ...more,
});
workspace.entries.push(
  run("limited", { result: "Codex has reached a limit of your plan.", blocked: { why: "limit", provider: "Codex", window: "five_hour", resetsAt: soon * 1000 } }),
  run("planned", { model: "Codex · gpt", schedule: "nightly", result: "Codex has reached a limit of your plan.", blocked: { why: "busy", provider: "Codex" } }),
  { ...run("nightly", {}), kind: "schedule", name: "Nightly", prompt: "Hello", agent: "mercury", model: "Codex · gpt", room: "",
    status: undefined, frequency: "Daily", at: "09:00", days: [], enabled: true, away: "Wait", zone: "UTC", next: Date.now() + 100000 },
  run("locked-out", { result: "Claude Code is not signed in.", blocked: { why: "signedOut", provider: "Claude Code", command: "claude auth login" } }),
);

const sent: [string, any][] = [];
const saved = (more: object) => ({ id: "anthropic", tail: "9f3c", refused: false, windows: [], ...more });
// Set when the key is refused after it was saved.
let refused = false;
let locked = false;
let others: object[] = [];
const row = (kind: string, name: string, key: object | null = null) => ({ kind, name, address: "https://" + kind + ".invalid", saved: key });
const program = (kind: string, name: string, state: string, more = {}) =>
  ({ kind, name, added: null, path: "/usr/local/bin/" + kind, version: "2.1.0", state, detail: "", signIn: kind + " login", ...more });

function answer(path: string): unknown {
  if (path === "session") return { ...fixture.session, capabilities: { ...fixture.session.capabilities, models, offers } };
  if (path === "models") return { status: "ready", available: models.slice(1), missing: [], models, offers };
  if (path === "model-setup") {
    return { keys: [row("anthropic", "Anthropic", saved({ refused })), row("openai", "OpenAI")], others, onDeviceOnly: locked };
  }
  if (path === "model-setup/programs") {
    return { programs: [
      program("claude-code", "Claude Code", "signed_out"),
      program("codex", "Codex", "ready"),
      program("gemini-cli", "Gemini CLI", "ready", { added: "gemini-cli" }),
      program("opencode", "OpenCode", "not_installed", { path: null, version: null }),
    ] };
  }
  if (path.startsWith("model-setup/")) return path.endsWith("key") ? { saved: true, id: "openai", checked: true } : {};
  if (path === "w/studio") return workspace;
  if (path === "w/studio/revision") {
    return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 };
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
  HTMLDialogElement.prototype.showModal = function () { this.open = true; };
  HTMLDialogElement.prototype.close = function () { this.open = false; };
  location.hash = "#agents";
  await import("../shell/main.js" as string);
  await waitFor(() => expect($(".model-chip")).not.toBeNull());
});

// The open window keeps asking for news. Stop it before the page goes.
afterAll(async () => {
  const { s } = await import("../shell/state.js" as string);
  s.closed = true;
});

it("the menu groups models by where they run and who pays, and greys a used-up plan", async () => {
  fireEvent.click($(".model-chip"));
  await waitFor(() => expect(dialog()).not.toBeNull());
  const headings = within(dialog()).getAllByRole("heading", { level: 3 }).map((el) => el.textContent);
  expect(headings).toEqual(["On this Mac", "Your key", "Your plan", "Another computer"]);
  const model = (name: string) => dialog().querySelector<HTMLButtonElement>(`[data-model="${name}"]`)!;
  expect(model("Ollama · big:cloud").title).toContain("on another computer");
  expect(model("Claude Code · sonnet").title).toContain("Weekly limit: 40% left");
  expect(model("Codex · gpt")).toBeDisabled();
  expect(model("Codex · gpt")).toHaveTextContent("Returns");
  within(dialog()).getByRole("button", { name: "Models and keys" });
  // The thinking depth of this chat sits under the chosen model, when the model has it.
  expect(within(dialog()).queryByRole("group", { name: "Thinking depth for this chat" })).toBeNull();
  fireEvent.click(model("Anthropic · opus"));
  press("High", within(dialog()).getByRole("group", { name: "Thinking depth for this chat" }));
  press("Save", dialog());
  await waitFor(() => expect(sent.find(([path]) => path.endsWith("thread.change"))?.[1]).toMatchObject(
    { changes: { model: "Anthropic · opus", effort: "High" } }));
});

it("a stopped run says why, when it returns and what can be done", async () => {
  const limit = screen.getByRole("group", { name: "Plan limit reached" });
  expect(limit).toHaveTextContent("It returns ");
  expect(limit).toHaveTextContent("5-hour limit");
  within(limit).getByRole("button", { name: "Try again" });
  within(limit).getByRole("button", { name: "Choose another model" });
  const out = screen.getByRole("group", { name: "Signed out" });
  expect(out).toHaveTextContent("claude auth login");
  within(out).getByRole("button", { name: "Copy" });
});

it("a schedule on its own model is changed where that model is set", async () => {
  const card = screen.getByRole("group", { name: "Too many requests" });
  press("Choose another model", card);
  await waitFor(() => expect(dialog()).not.toBeNull());
  expect(dialog().querySelector<HTMLSelectElement>("select[name=model]")!.value).toBe("Codex · gpt");
  press(/cancel/i, dialog());
});

it("a chat on a used-up plan says so before anything is written", async () => {
  const { s } = await import("../shell/state.js" as string);
  const { draw } = await import("../shell/state.js" as string);
  s.ws.entries.find((entry: any) => entry.id === "main").model = "Codex · gpt";
  draw();
  await waitFor(() => expect(screen.getByText(/Codex · gpt is used up until/)).toBeInTheDocument());
});

it("plans show their real state and keys show their last characters", async () => {
  await go("#settings/plans");
  const claude = await screen.findByRole("region", { name: "Claude Code" });
  expect(claude).toHaveTextContent("Signed out");
  expect(claude).toHaveTextContent("claude-code login");
  expect(claude).toHaveTextContent("Mercury never sees");
  expect(within(claude).queryByRole("button", { name: "Use in Mercury" })).toBeNull();
  expect(screen.getByRole("region", { name: "OpenCode" })).toHaveTextContent("Not installed");
  press("Stop using", screen.getByRole("region", { name: "Gemini CLI" }));
  await waitFor(() => expect(sent).toContainEqual(["model-setup/remove", { id: "gemini-cli" }]));
  press("Use in Mercury", await screen.findByRole("region", { name: "Codex" }));
  await waitFor(() => expect(sent).toContainEqual(["model-setup/program", { kind: "codex" }]));

  const anthropic = screen.getByRole("region", { name: "Anthropic" });
  expect(anthropic).toHaveTextContent("Saved · ends in 9f3c");
  for (const name of ["Test", "Replace", "Remove"]) within(anthropic).getByRole("button", { name });
  press("Add key", screen.getByRole("region", { name: "OpenAI" }));
  await waitFor(() => expect(dialog()).not.toBeNull());
  fireEvent.change(dialog().querySelector("input[name=key]")!, { target: { value: "sk-proj-abc" } });
  press("Save", dialog());
  await waitFor(() => expect(sent).toContainEqual(["model-setup/key", { kind: "openai", id: "", unchecked: false, key: "sk-proj-abc" }]));
});

it("a key refused since the page was last open is marked on its row", async () => {
  const anthropic = () => screen.getByRole("region", { name: "Anthropic" });
  await go("#agents");
  refused = true;
  await go("#settings/plans");
  await waitFor(() => expect(anthropic()).toHaveTextContent("Key not accepted"));
  expect(anthropic()).not.toHaveTextContent("Working");
});

it("asks before a stored key is removed, and says what stops working", async () => {
  const removed = () => sent.filter(([path, body]) => path === "model-setup/remove" && body.id === "anthropic");
  press("Remove", screen.getByRole("region", { name: "Anthropic" }));
  await waitFor(() => expect(dialog()).not.toBeNull());
  expect(dialog()).toHaveTextContent("Remove the Anthropic key?");
  expect(dialog()).toHaveTextContent("Chats and agents set to Anthropic models stop working until you add a key again.");
  press("Cancel", dialog());
  expect(removed()).toHaveLength(0);
  press("Remove", screen.getByRole("region", { name: "Anthropic" }));
  press("Remove", dialog());
  await waitFor(() => expect(removed()).toHaveLength(1));
});

it("on-device only says what is not used, and a blank key keeps the saved one for its address", async () => {
  locked = true;
  others = [{ id: "custom", kind: "custom", name: "My box", endpoint: "http://127.0.0.1:9/v1", hasKey: true, tail: "1234",
    refused: false, windows: [] }];
  await go("#agents");
  await go("#settings/plans");
  await screen.findByRole("region", { name: "My box" });
  await new Promise((done) => setTimeout(done, 50));
  const box = screen.getByRole("region", { name: "My box" });
  expect(document.body).toHaveTextContent("Programs and keys that send to another computer are not used while it is.");
  press("Replace", box);
  await waitFor(() => expect(dialog()).not.toBeNull());
  const key = () => dialog().querySelector<HTMLInputElement>("input[name=key]")!;
  const address = () => dialog().querySelector<HTMLInputElement>("input[name=address]")!;
  expect(key().placeholder).toBe("Leave blank to keep the saved key");
  fireEvent.input(address(), { target: { value: "http://127.0.0.1:10/v1" } });
  expect(key().placeholder).toBe("");
  fireEvent.input(address(), { target: { value: "http://127.0.0.1:9/v1/" } });
  expect(key().placeholder).toBe("Leave blank to keep the saved key");
  press(/cancel/i, dialog());
  locked = false;
  others = [];
});

it("a plan limit with no return time is not shown for long", async () => {
  const { limitLines } = await import("../shell/model-card.js" as string);
  const { s } = await import("../shell/state.js" as string);
  const seen = (ago: number) => ({ name: "five_hour", used: null, resets_at: null, out: true, seen: Math.floor(Date.now() / 1000) - ago });
  s.session.capabilities.offers = { "Codex · gpt": { windows: [seen(7200)] } };
  expect(limitLines("Codex · gpt")).toEqual([]);
  s.session.capabilities.offers = { "Codex · gpt": { windows: [seen(60)] } };
  expect(limitLines("Codex · gpt")).toEqual(["5-hour limit: used up"]);
});
