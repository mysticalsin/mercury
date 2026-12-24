// The React section on a server, and on a Mac, which says nothing about a desk.
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { ConnectionsView } from "../mercury/views/ConnectionsView";
import { OutsideTools } from "../mercury/views/OutsideTools";
import { ModelsView } from "../mercury/views/ModelsView";
import { VaultView } from "../mercury/views/VaultView";
import { learn, offered } from "../place";

const asked: string[] = [];
beforeEach(() => {
  asked.length = 0;
  vi.stubGlobal("fetch", async (path: string) => {
    asked.push(path);
    return Response.json({ detail: "Not here." }, { status: 404 });
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  learn({});
});

const overview = { workspace_path: "/data/people/x/notes", notes: [], meetings: [], tasks: [] } as never;
const privacy = { modelMode: "cloud_enabled", managed: false } as never;
const server = { server: { name: "Acme", owner: false }, capabilities: { desk: false } };

it("treats a session that says nothing about a desk as the Mac it is", () => {
  learn({ capabilities: {} });
  expect(offered("folders")).toBe(true);
  render(<VaultView overview={overview} onRefresh={vi.fn()} say={vi.fn()} />);
  expect(screen.getByRole("button", { name: "Use this folder" })).toBeInTheDocument();
});

it("offers no folder and no apps of a computer on a server, and keys for AI apps", () => {
  learn(server);
  render(<VaultView overview={overview} onRefresh={vi.fn()} say={vi.fn()} />);
  expect(screen.queryByRole("button", { name: "Use this folder" })).toBeNull();
  expect(screen.getByTestId("lb-vault-view")).toHaveTextContent("kept on Acme");
  cleanup();
  render(<ConnectionsView initialSection="mac" onRefresh={vi.fn()} onOpenSettings={vi.fn()} say={vi.fn()} />);
  expect(screen.queryByRole("tab", { name: /On this Mac/ })).toBeNull();
  expect(screen.getByRole("tab", { name: "AI apps" })).toBeInTheDocument();
  expect(screen.getByRole("tab", { name: /Online accounts/ })).toHaveAttribute("aria-selected", "true");
  expect(screen.queryByRole("button", { name: "Sign-in setup" })).toBeNull();
  expect(asked.filter((path) => /connectors$|connect\/status/.test(path))).toEqual([]);
});

it("shows the owner of a server the model chosen there, without asking about this computer", async () => {
  learn({ server: { name: "Acme", owner: true }, capabilities: { desk: false } });
  render(<ModelsView privacy={privacy} onToggleLock={vi.fn()} say={vi.fn()} />);
  await vi.waitFor(() => expect(asked).toContain("/api/connect/llm"));
  expect(asked).not.toContain("/api/connect/status");
});

it("leaves the models to the owner of the server", () => {
  learn(server);
  render(<ModelsView privacy={privacy} onToggleLock={vi.fn()} say={vi.fn()} />);
  expect(screen.queryByRole("switch")).toBeNull();
  expect(screen.getByTestId("lb-models-view")).toHaveTextContent("The owner of the server chooses");
});

it("lets each person of a server say whether their tools may change what exists", async () => {
  learn(server);
  let addingOnly = true;
  const sent: unknown[] = [];
  vi.stubGlobal("fetch", async (path: string, init?: RequestInit) => {
    if (path === "/api/connect/clients")
      return Response.json({ clients: [], workspaces: [], rooms: [], url: "https://acme.example/mcp", max: 10, addingOnly });
    if (path !== "/api/connect/adding-only") return Response.json({ detail: "Not here." }, { status: 404 });
    sent.push(JSON.parse(String(init?.body)));
    addingOnly = false;
    return Response.json({ addingOnly });
  });
  render(<OutsideTools say={vi.fn()} appendOnly reloadWhen={null} />);
  const box = screen.getByRole("checkbox", { name: /cannot change existing ones/ });
  await vi.waitFor(() => expect(box).toBeEnabled());
  expect(box).toBeChecked();
  fireEvent.click(box);
  await vi.waitFor(() => expect(box).not.toBeChecked());
  expect(sent).toEqual([{ on: false }]);
});
