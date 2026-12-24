/// <reference types="vite/client" />
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import page from "../../index.html?raw";

const server = vi.hoisted(() => ({
  api: vi.fn(),
  render: () => {},
}));
vi.mock("../shell/api.js", () => ({ api: server.api, ApiError: class extends Error {} }));
vi.mock("../shell/state.js", () => ({
  s: { ws: { id: "studio" } },
  all: () => [{ id: "a1", name: "Mercury", face: "orbit" }],
  mine: () => true,
  draw: () => server.render(),
  preference: vi.fn(),
  action: vi.fn(),
}));

const method = (over: object) => ({
  id: "key", label: "API key", signIn: "key", needs: "You need a key or token that you create in Ledger.", redirect: null,
  fields: [{ id: "token", label: "Key", kind: "secret", optional: false }], get: "https://ledger.example/keys",
  docs: "https://ledger.example/docs", note: null, ...over,
});
const directory = {
  onDeviceOnly: false,
  apps: [
    { name: "Ledger", category: "Finance", methods: [method({})] },
    {
      name: "Tracker",
      category: "Projects",
      methods: [method({
        id: "own", signIn: "own_client", redirect: "http://127.0.0.1:47219/callback",
        needs: "Tracker needs an app or client that you register there yourself. Mercury cannot do that for you.",
        fields: [{ id: "client_id", label: "Client ID", kind: "text", optional: false }],
      })],
    },
    {
      name: "Zeta Mail",
      category: "Email",
      methods: [method({
        id: "desk", signIn: "mac_only", redirect: null, get: null,
        needs: "On a Mac only: Zeta Mail sends the sign-in back to an address on your own computer.",
        fields: [{ id: "client_id", label: "Client ID", kind: "text", optional: false }],
      })],
    },
  ],
};
const connection = {
  id: "c1", name: "Ledger", kind: "app", app: "Ledger", where: "", account: "Ada", status: "connected", error: null as string | null,
  blocked: false, agents: 0, fields: method({}).fields,
};
const detail = () => ({
  connection, agents: [] as string[], problem: null,
  tools: [
    { name: "ledger__look", tool: "look", description: "<img src=x onerror=alert(1)>", risk: "read", on: true, state: null },
    { name: "ledger__pay", tool: "pay", description: "Pays", risk: "high", on: true, state: "changed", pin: "p2" },
  ],
});

let connections: (typeof connection)[];
let pending: object[];
const posted = () => server.api.mock.calls.filter(([, body]) => body !== undefined);

function answer(path: string, body?: unknown) {
  if (path === "apps") return directory;
  if (path === "connections" && body === undefined)
    return { connections, pending, onDeviceOnly: directory.onDeviceOnly, redirect: "http://127.0.0.1:47219/callback" };
  if (path === "connections") {
    connections = [connection];
    return { connection };
  }
  if (path.endsWith("/disconnect")) {
    connections = [];
    return { revoked: true, manage: null };
  }
  return detail();
}

let appDirectory: () => string;
const paint = () => {
  document.querySelector("#app")!.innerHTML = appDirectory();
};

beforeAll(async () => {
  document.body.innerHTML = page.split("<body>")[1].split("<script")[0];
  ({ appDirectory } = await import("../shell/directory.js"));
  server.render = paint;
});

beforeEach(() => {
  connections = [];
  pending = [];
  directory.onDeviceOnly = false;
  server.api.mockReset();
  server.api.mockImplementation(async (path: string, body?: unknown) => structuredClone(answer(path, body)));
  window.dispatchEvent(new Event("hashchange"));
  const box = document.querySelector<HTMLDialogElement>("#dialog")!;
  box.open = false;
  box.replaceChildren();
  document.querySelector("#app")!.innerHTML = "";
});

async function opened() {
  paint();
  await screen.findByText("App directory");
}
const dialog = () => within(document.querySelector<HTMLElement>("#dialog")!);

it("lists the directory, searches it and says when nothing outside may be contacted", async () => {
  directory.onDeviceOnly = true;
  await opened();
  expect(screen.getByText(/On-device only is on/)).toBeInTheDocument();
  expect(screen.getByText("No app yet")).toBeInTheDocument();
  const search = screen.getByRole("searchbox", { name: "Search apps" });
  fireEvent.input(search, { target: { value: "finan" } });
  expect(screen.getByText("Ledger")).toBeInTheDocument();
  expect(screen.queryByText("Tracker")).toBeNull();
  fireEvent.input(screen.getByRole("searchbox", { name: "Search apps" }), { target: { value: "zzz" } });
  expect(screen.getByText("No app matches")).toBeInTheDocument();
  fireEvent.input(screen.getByRole("searchbox", { name: "Search apps" }), { target: { value: "" } });
});

it("says honestly that some vendors need a client the owner registers", async () => {
  await opened();
  fireEvent.click(screen.getAllByRole("button", { name: "Connect" })[1]);
  await waitFor(() => expect(dialog().getByText(/register there yourself/)).toBeInTheDocument());
  expect(dialog().getByText("http://127.0.0.1:47219/callback")).toBeInTheDocument();
});

it("connects with a key, then shows the tools and which agents may use them", async () => {
  await opened();
  fireEvent.click(screen.getAllByRole("button", { name: "Connect" })[0]);
  const key = await waitFor(() => dialog().getByLabelText("Key"));
  expect(key).toHaveAttribute("type", "password");
  fireEvent.change(key, { target: { value: "secret-key" } });
  fireEvent.submit(key.closest("form")!);
  await waitFor(() => expect(dialog().getByText("How far each agent may go")).toBeInTheDocument());
  expect(posted()[0]).toEqual(["connections", { app: "Ledger", method: "key", values: { token: "secret-key" } }]);

  // A server's text is shown as text.
  expect(dialog().getByText("<img src=x onerror=alert(1)>")).toBeInTheDocument();
  expect(document.querySelector("#dialog img")).toBeNull();
  expect(dialog().getByText(/Always asks first · Changed since you looked/)).toBeInTheDocument();

  const level = dialog().getByRole("combobox", { name: "Mercury" });
  expect(level).toHaveValue("");
  fireEvent.change(level, { target: { value: "read" } });
  await waitFor(() => expect(posted().at(-1)).toEqual(
    ["connections/c1/agents", { workspace: "studio", agent: "a1", level: "read" }]));
  await waitFor(() => expect(dialog().getByRole("switch", { name: "look" })).toBeEnabled());
  fireEvent.click(dialog().getByRole("switch", { name: "look" }));
  await waitFor(() => expect(posted().at(-1)).toEqual(["connections/c1/tools", { name: "ledger__look", on: false }]));
  await waitFor(() => expect(dialog().getByRole("button", { name: "Accept pay" })).toBeEnabled());
  fireEvent.click(dialog().getByRole("button", { name: "Accept pay" }));
  await waitFor(() => expect(posted().at(-1)).toEqual(["connections/c1/tools", { name: "ledger__pay", on: true, pin: "p2" }]));
});

it("disconnects only after a yes", async () => {
  connections = [connection];
  await opened();
  fireEvent.click(screen.getByRole("button", { name: "Ledger: Connected" }));
  await waitFor(() => expect(dialog().getByRole("button", { name: "Disconnect" })).toBeInTheDocument());
  fireEvent.click(dialog().getByRole("button", { name: "Disconnect" }));
  await waitFor(() => expect(dialog().getByText(/running calls stop/)).toBeInTheDocument());
  expect(posted()).toEqual([]);
  fireEvent.submit(dialog().getByRole("button", { name: "Disconnect" }).closest("form")!);
  await waitFor(() => expect(posted()).toEqual([["connections/c1/disconnect", {}]]));
  await waitFor(() => expect(screen.getByText("No app yet")).toBeInTheDocument());
});

it("shows a broken connection with its error and a retry", async () => {
  connections = [{ ...connection, status: "unreachable", error: "Ledger took too long to answer." }];
  await opened();
  expect(screen.getByText("Ledger took too long to answer.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Retry Ledger" }));
  await waitFor(() => expect(posted()).toContainEqual(["connections/c1/check", {}]));
});

it("waits for a sign-in that is open in the browser, and can cancel it", async () => {
  pending = [{ id: "s1", name: "Ledger", url: "https://ledger.example/authorize" }];
  server.api.mockImplementation(async (path: string, body?: unknown) => {
    if (path === "sign-ins/s1/finish") return new Promise(() => {});
    if (path === "sign-ins/s1/cancel") {
      pending = [];
      return {};
    }
    return structuredClone(answer(path, body));
  });
  const visit = vi.spyOn(window, "open").mockReturnValue(null);
  await opened();
  expect(screen.getByText(/Waiting for sign-in/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Open sign-in page" }));
  await waitFor(() => expect(visit).toHaveBeenCalledWith(
    "https://ledger.example/authorize", "_blank", "noopener,noreferrer"));
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(screen.queryByText(/Waiting for sign-in/)).toBeNull());
});

it("offers a retry when the connections cannot be read", async () => {
  server.api.mockRejectedValue(new Error("Offline. Check the local server and try again."));
  paint();
  await screen.findByText("Connections could not be read");
  expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
});

it("shows the tool again when it changed before it was accepted", async () => {
  connections = [connection];
  let reads = 0;
  server.api.mockImplementation(async (path: string, body?: unknown) => {
    if (path === "connections/c1/tools") throw Object.assign(new Error("This tool changed since it was shown. Look at it again."), { status: 409 });
    if (path === "connections/c1") reads += 1;
    return structuredClone(answer(path, body));
  });
  await opened();
  fireEvent.click(screen.getByRole("button", { name: "Ledger: Connected" }));
  await waitFor(() => expect(dialog().getByRole("button", { name: "Accept pay" })).toBeEnabled());
  fireEvent.click(dialog().getByRole("button", { name: "Accept pay" }));
  await screen.findByText("This tool changed since it was shown. Look at it again.");
  expect(reads).toBe(2);
});

it("removes a damaged connection after a yes", async () => {
  let damaged = ["x1"];
  server.api.mockImplementation(async (path: string, body?: unknown) => {
    if (path === "connections/x1/disconnect") {
      damaged = [];
      return { revoked: false, manage: null };
    }
    if (path === "connections") return { connections, pending, damaged, onDeviceOnly: false };
    return structuredClone(answer(path, body));
  });
  await opened();
  fireEvent.click(screen.getByRole("button", { name: "Remove" }));
  await waitFor(() => expect(dialog().getByText(/Remove the access at the vendor too/)).toBeInTheDocument());
  fireEvent.submit(dialog().getByRole("button", { name: "Remove" }).closest("form")!);
  await waitFor(() => expect(screen.queryByText("Damaged connection")).toBeNull());
});

it("names the page that holds the On-device only switch, and forgets unsaved notes on sign-out", async () => {
  directory.onDeviceOnly = true;
  const { s } = (await import("../shell/state.js")) as unknown as { s: { closed?: boolean } };
  localStorage.setItem("mercury.noteDraft/x", "{}");
  window.dispatchEvent(new Event("workspace-changing"));
  expect(localStorage.getItem("mercury.noteDraft/x")).toBe("{}");
  s.closed = true;
  window.dispatchEvent(new Event("workspace-changing"));
  s.closed = false;
  expect(localStorage.getItem("mercury.noteDraft/x")).toBeNull();
});

it("shows the level of each agent and takes it away with Not allowed", async () => {
  connections = [connection];
  server.api.mockImplementation(async (path: string, body?: unknown) =>
    path === "connections/c1" ? { ...detail(), agents: ["a1"], levels: { a1: "send" } } : structuredClone(answer(path, body)));
  await opened();
  fireEvent.click(screen.getByRole("button", { name: "Ledger: Connected" }));
  const level = await waitFor(() => dialog().getByRole("combobox", { name: "Mercury" }));
  expect(level).toHaveValue("send");
  expect(within(level).getAllByRole("option").map((o) => o.textContent)).toEqual(
    ["Not allowed", "Read", "Create and change", "Send", "Everything, asking before each change", "Everything"]);
  fireEvent.change(level, { target: { value: "" } });
  await waitFor(() => expect(posted().at(-1)).toEqual(
    ["connections/c1/agents", { workspace: "studio", agent: "a1", allowed: false }]));
});

it("puts broken connections first with Reconnect, and offers reading to a send-only one", async () => {
  const fine = { ...connection, id: "c2", name: "Mailer", app: "Mailer", sendOnly: true, fields: [] };
  const broken = { ...connection, status: "needs_sign_in", error: "Sign in again.", fields: [] };
  connections = [fine, broken] as (typeof connection)[];
  await opened();
  const names = screen.getAllByRole("button", { name: /^(Mailer|Ledger):/ }).map((b) => b.getAttribute("aria-label"));
  expect(names[0]).toMatch(/^Ledger:/);
  expect(screen.getByText(/Can only send/)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Add reading to Mailer" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Reconnect Mailer" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Reconnect Ledger" }));
  await waitFor(() => expect(posted()).toContainEqual(["connections/c1/reconnect", { values: {} }]));
});

it("says which account is the default and lets another one take over", async () => {
  connections = [{ ...connection, accounts: 2, isDefault: false } as typeof connection];
  server.api.mockImplementation(async (path: string, body?: unknown) =>
    path.startsWith("connections/c1") ? { ...detail(), connection: connections[0] } : structuredClone(answer(path, body)));
  await opened();
  fireEvent.click(screen.getByRole("button", { name: "Ledger: Connected" }));
  fireEvent.click(await waitFor(() => dialog().getByRole("button", { name: "Use this one by default" })));
  await waitFor(() => expect(posted()).toContainEqual(["connections/c1/default", {}]));
});

it("takes a header name and a client ID for an own server", async () => {
  await opened();
  fireEvent.click(screen.getByRole("button", { name: "Add server" }));
  await waitFor(() => dialog().getByLabelText("Header for the token (optional)"));
  // What the server's team has to register, before anyone signs in with their client ID.
  expect(dialog().getByText("http://127.0.0.1:47219/callback")).toBeTruthy();
  const fill = (label: string, value: string) => fireEvent.change(dialog().getByLabelText(label), { target: { value } });
  fill("Name", "Mine");
  fill("Server address", "https://mine.example/mcp");
  fill("Token (optional)", "k");
  fill("Header for the token (optional)", "X-API-Key");
  fill("OAuth client ID (optional)", "abc");
  fireEvent.submit(dialog().getByLabelText("Name").closest("form")!);
  await waitFor(() => expect(posted()).toContainEqual(
    ["connections/server", { name: "Mine", url: "https://mine.example/mcp", token: "k", header: "X-API-Key", clientId: "abc" }]));
});

it("shows a way that only a Mac can use as that, with nothing to press", async () => {
  await opened();
  fireEvent.click(screen.getAllByRole("button", { name: "Connect" })[2]);
  await waitFor(() => expect(dialog().getByText(/On a Mac only/)).toBeInTheDocument());
  expect(dialog().queryByRole("button", { name: "Connect" })).toBeNull();
  expect(dialog().queryByLabelText("Client ID")).toBeNull();
});
