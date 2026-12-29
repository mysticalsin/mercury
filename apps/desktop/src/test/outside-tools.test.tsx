import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { OutsideTools, SUMMARY_REQUEST } from "../mercury/views/OutsideTools";

const workspace = "a".repeat(32);
const today = new Date().toISOString().slice(0, 10);
let keys: Record<string, unknown>[];
let sent: { method: string; path: string; body: unknown }[];
const copied = vi.fn(async () => {});
const say = vi.fn();

const answer = (body: unknown, status = 200) =>
  Promise.resolve(new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } }));

beforeEach(() => {
  keys = [];
  sent = [];
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: copied } });
  vi.stubGlobal("fetch", (input: RequestInfo | URL, init?: RequestInit) => {
    const path = new URL(String(input), "http://127.0.0.1").pathname;
    const method = init?.method ?? "GET";
    if (method !== "GET") sent.push({ method, path, body: init?.body ? JSON.parse(String(init.body)) : null });
    if (method === "GET") return answer({ clients: keys, workspaces: [{ id: workspace, name: "Studio", role: "owner" }], url: "http://127.0.0.1:47200/mcp", max: 10 });
    if (method === "POST") {
      keys = [{ id: "k1", name: "Claude Code", access: "read", notes: true, brain: { workspace } }];
      return answer({ client: keys[0], token: "mrc_secret", http: "", stdio: "{}" }, 201);
    }
    keys = [];
    return answer({ ok: true });
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

const show = (appendOnly = true) => render(<OutsideTools say={say} appendOnly={appendOnly} />);

describe("AI tools with a key", () => {
  it("makes a read only key by default, shows it once with the steps and never again", async () => {
    show();
    await waitFor(() => expect((screen.getByRole("button", { name: /Add a tool/ }) as HTMLButtonElement).disabled).toBe(false));
    fireEvent.click(screen.getByRole("button", { name: /Add a tool/ }));
    const dialog = screen.getByRole("dialog", { name: "Add a tool" });
    fireEvent.change(within(dialog).getByLabelText("Company Brain"), { target: { value: workspace } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Make the key" }));

    const connect = await screen.findByRole("dialog", { name: "Connect Claude Code" });
    expect(sent[0]).toEqual({ method: "POST", path: "/api/connect/clients", body: { name: "Claude Code", program: "claude-code", access: "read", notes: true, brain: workspace, rooms: [] } });
    expect(within(connect).getByLabelText("Steps").textContent).toBe(
      'claude mcp add --scope user --transport http mercury http://127.0.0.1:47200/mcp --header "Authorization: Bearer mrc_secret"',
    );
    expect(connect.textContent).toContain("claude mcp remove --scope user mercury");
    fireEvent.click(within(connect).getByRole("button", { name: /Copy the key/ }));
    expect(copied).toHaveBeenCalledWith("mrc_secret");
    fireEvent.click(within(connect).getByRole("button", { name: "Done" }));
    expect(document.body.textContent).not.toContain("mrc_secret");
  });

  it("shows what each key covers and read lately, and removes it", async () => {
    keys = [
      { id: "k1", name: "Cursor", access: "full", notes: true, brain: { workspace }, lastUsed: new Date().toISOString(), reads: { [today]: { searches: 2, notes: 1 }, "2020-01-01": { notes: 9 } } },
    ];
    show();
    const list = await screen.findByRole("list");
    expect(list.textContent).toContain("Can add (changes are switched off above)");
    expect(list.textContent).toContain("My notes and Company Brain (Studio)");
    expect(list.textContent).toContain("Read in the last 7 days: 2 searches, 1 note");
    fireEvent.click(screen.getByRole("button", { name: "Change Cursor" }));
    expect(screen.getByRole("dialog").textContent).toContain("allows adding only");
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Cancel" }));
    fireEvent.click(screen.getByRole("button", { name: "Remove Cursor" }));
    await waitFor(() => expect(screen.queryByRole("list")).toBeNull());
    expect(sent).toEqual([{ method: "DELETE", path: "/api/connect/clients/k1", body: null }]);
  });

  it("says that Claude Desktop only reads the Company Brain, whatever access it has", async () => {
    keys = [{ id: "k1", kind: "claude-desktop", name: "Desk", access: "append", notes: true, brain: { workspace } }];
    show();
    expect((await screen.findByRole("list")).textContent).toContain("Company Brain (Studio), read only");
    fireEvent.click(screen.getByRole("button", { name: "Change Desk" }));
    expect(screen.getByRole("dialog").textContent).toContain("Claude Desktop can only read the Company Brain");
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Cancel" }));
    expect(screen.getByRole("region", { name: "AI tools with a key" }).textContent).toContain("Claude Desktop cannot do this");
  });

  it("gives a key one room, says what it can do there and shows it in the list", async () => {
    const rooms = [{ id: "r1", name: "Launch", workspace }];
    vi.stubGlobal("fetch", (_: RequestInfo | URL, init?: RequestInit) => {
      if (init?.method !== "POST") return answer({ clients: keys, rooms, workspaces: [], url: "", max: 10 });
      sent.push({ method: "POST", path: "", body: JSON.parse(String(init.body)) });
      keys = [{ id: "k1", name: "Claude Code", access: "read", notes: false, rooms: [{ room: "r1" }] }];
      return answer({ client: keys[0], token: "mrc_secret", http: "", stdio: "{}" }, 201);
    });
    show();
    await waitFor(() => expect((screen.getByRole("button", { name: /Add a tool/ }) as HTMLButtonElement).disabled).toBe(false));
    fireEvent.click(screen.getByRole("button", { name: /Add a tool/ }));
    const dialog = screen.getByRole("dialog", { name: "Add a tool" });
    fireEvent.click(within(dialog).getByRole("checkbox", { name: /My notes/ }));
    fireEvent.click(within(dialog).getByRole("checkbox", { name: /Launch/ }));
    expect(dialog.textContent).toContain("It cannot write there.");
    fireEvent.click(within(dialog).getByRole("button", { name: "Make the key" }));
    await screen.findByRole("dialog", { name: "Connect Claude Code" });
    expect(sent[0].body).toMatchObject({ notes: false, rooms: ["r1"] });
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(screen.getByRole("list").textContent).toContain("1 room");
  });

  it("copies the request for a summary and says that web services cannot connect", async () => {
    show();
    fireEvent.click(screen.getByRole("button", { name: /Copy a request for the other assistant/ }));
    expect(copied).toHaveBeenCalledWith(SUMMARY_REQUEST);
    expect(SUMMARY_REQUEST).toContain("save_conversation");
    expect(screen.getByRole("region", { name: "AI tools with a key" }).textContent).toContain("cannot be connected");
  });
});

describe("a key for some notes and for some time", () => {
  it("makes a key that only reads the chosen notes and ends", async () => {
    const answered = fetch;
    vi.stubGlobal("fetch", (input: RequestInfo | URL, init?: RequestInit) =>
      new URL(String(input), "http://127.0.0.1").pathname === "/api/overview"
        ? answer({ notes: [{ id: "n1", title: "Plan", folder: "" }, { id: "n2", title: "Secret", folder: "", locked: true }] })
        : answered(input, init),
    );
    show();
    await waitFor(() => expect((screen.getByRole("button", { name: /Add a tool/ }) as HTMLButtonElement).disabled).toBe(false));
    fireEvent.click(screen.getByRole("button", { name: /Add a tool/ }));
    const dialog = screen.getByRole("dialog", { name: "Add a tool" });
    fireEvent.change(within(dialog).getByLabelText("Which notes"), { target: { value: "some" } });
    expect((within(dialog).getByRole("button", { name: "Make the key" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(await within(dialog).findByLabelText("Plan"));
    expect(within(dialog).queryByLabelText("Secret")).toBeNull();
    fireEvent.change(within(dialog).getByLabelText("Access ends"), { target: { value: "hour" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Make the key" }));
    await screen.findByRole("dialog", { name: "Connect Claude Code" });
    const body = sent[0].body as { only: string[]; access: string; ends: string };
    expect([body.only, body.access]).toEqual([["n1"], "read"]);
    expect(new Date(body.ends).getTime() - Date.now()).toBeGreaterThan(3_500_000);
  });

  it("lists what each key is limited to, and says what a full key may do while the switch is on", async () => {
    keys = [
      { id: "k1", name: "Guest", access: "read", notes: true, only: ["n1", "n2"], ends: "2020-01-01T00:00:00Z" },
      { id: "k2", name: "Writer", access: "full", notes: true },
    ];
    show();
    const list = await screen.findByRole("list");
    expect(list.textContent).toContain("Only 2 chosen notes");
    expect(list.textContent).toContain("Ended");
    expect(list.textContent).toContain("Can add (changes are switched off above)");
    expect(list.textContent).not.toContain("Can change");
  });
});
