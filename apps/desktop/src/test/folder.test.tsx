import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { NoteItem, VaultOverview } from "../mercury/api/client";
import { type Host, Section } from "../mercury/Section";
import { linked } from "../mercury/smart";
import { NotesStudio } from "../mercury/views/NotesStudio";
import { VaultView } from "../mercury/views/VaultView";

const note = (id: string, more: Partial<NoteItem> = {}): NoteItem => ({
  id,
  path: `Notes/${id}.md`,
  title: id,
  folder: "Notes",
  category: "note",
  tags: [],
  aliases: [],
  pinned: false,
  locked: false,
  attachments: [],
  created: "2026-01-01T00:00:00Z",
  updated: "2026-01-01T00:00:00Z",
  body: "text",
  raw_markdown: "",
  word_count: 1,
  outgoing_links: [],
  version: 1,
  ...more,
});

let calls: { at: string; body: unknown }[];
let replies: Record<string, unknown>;
let statuses: Record<string, number>;

beforeEach(() => {
  calls = [];
  replies = { "GET /api/notes/a/mentions": { backlinks: [], unlinked: [] } };
  statuses = {};
  vi.restoreAllMocks();
  vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
    const at = `${init?.method ?? "GET"} ${String(input)}`;
    calls.push({ at, body: init?.body ? JSON.parse(String(init.body)) : null });
    return new Response(JSON.stringify(replies[at] ?? {}), { status: statuses[at] ?? 200 });
  });
});
afterEach(() => vi.useRealTimers());

const count = (at: string) => calls.filter((c) => c.at === at).length;
const overview = (notes: NoteItem[]) =>
  ({
    workspace_path: "/Users/kim/Notes",
    device_name: "Mac",
    manifest: { id: "v", name: "Notes", enabled_plugins: [] },
    notes,
    folders: ["Notes"],
    smart_folders: [],
    meetings: [],
    tasks: [],
    orbs: [],
    skills: [],
    insights: { insights: [] },
  }) as unknown as VaultOverview;

function studio(notes: NoteItem[]) {
  const say = vi.fn();
  render(<NotesStudio overview={overview(notes)} selectedNoteId={notes[0].id} onSelectNote={vi.fn()} onRefresh={vi.fn()} say={say} />);
  return say;
}

describe("a folder as a person has it", () => {
  it("links to a note by its file, with as much of the path as is written", () => {
    const notes = [note("plan", { path: "Projects/Deep/Plan.md", title: "The plan" })];
    expect(linked(notes, "Plan", "Notes")?.id).toBe("plan");
    expect(linked(notes, "Deep/Plan", "Notes")?.id).toBe("plan");
  });

  it("is read again when another program changed it, and not while the window is hidden", async () => {
    vi.useFakeTimers();
    replies["GET /api/changes"] = { revision: 1 };
    replies["GET /api/overview"] = overview([]);
    replies["GET /api/privacy"] = { modelMode: "on_device_only" };
    const host: Host = { go: vi.fn(), say: vi.fn(), openSettings: vi.fn() } as unknown as Host;
    render(<Section view="notes" sub="" host={host} />);
    await act(() => vi.advanceTimersByTimeAsync(1100));
    const read = count("GET /api/overview");
    await act(() => vi.advanceTimersByTimeAsync(2000));
    expect(count("GET /api/overview")).toBe(read);
    replies["GET /api/changes"] = { revision: 2 };
    await act(() => vi.advanceTimersByTimeAsync(1100));
    expect(count("GET /api/overview")).toBe(read + 1);

    const asked = count("GET /api/changes");
    vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    await act(() => vi.advanceTimersByTimeAsync(3000));
    expect(count("GET /api/changes")).toBe(asked);
  });

  it("asks which of two folders is the copy, and says so when switching", async () => {
    const question = "These two folders carry the same identity. Say which one is the copy.";
    replies["POST /api/vault/switch"] = { detail: question, twin: "/Users/kim/Old" };
    statuses["POST /api/vault/switch"] = 409;
    render(<VaultView overview={overview([])} onRefresh={vi.fn()} say={vi.fn()} />);
    fireEvent.change(screen.getByLabelText("Folder"), { target: { value: "/Users/kim/Copy" } });
    fireEvent.click(screen.getByRole("button", { name: "Use this folder" }));
    const other = await screen.findByRole("button", { name: "The copy is /Users/kim/Old" });
    replies["POST /api/vault/switch"] = { ok: true, overview: overview([]) };
    statuses["POST /api/vault/switch"] = 200;
    fireEvent.click(other);
    await waitFor(() => expect(calls.at(-1)?.body).toEqual({ path: "/Users/kim/Copy", copy: "other" }));
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });

  it("lists the files that cannot be read, with the reason", () => {
    const problems = [{ path: "Notes/old.md", reason: "This file is not written as UTF-8 text." }];
    render(<VaultView overview={{ ...overview([]), problems }} onRefresh={vi.fn()} say={vi.fn()} />);
    expect(screen.getByRole("region", { name: "Files that cannot be read" }).textContent).toContain(
      "Notes/old.md: This file is not written as UTF-8 text.",
    );
  });

  it("reads a note whole before it shows one of which only the beginning is here", async () => {
    const cut = note("a", { partial: true, body: "the beginning" });
    replies["GET /api/notes/a"] = { note: note("a", { body: "the beginning and sentinel at the end" }) };
    studio([cut]);
    expect(screen.getByText("Reading the note…")).toBeTruthy();
    expect(await screen.findByText(/sentinel at the end/)).toBeTruthy();
  });

  it("says how many links a new title rewrote and which locked notes it could not look into", async () => {
    replies["POST /api/notes"] = { ok: true, note: note("a", { title: "Port" }), renamed: { links: 2, locked: ["Secret"], failed: [] } };
    const say = studio([note("a", { title: "Harbour" })]);
    fireEvent.click(screen.getByRole("tab", { name: /^Edit$/ }));
    fireEvent.change(screen.getByRole("textbox", { name: "Note title" }), { target: { value: "Port" } });
    fireEvent.click(screen.getByRole("button", { name: /Save/ }));
    await waitFor(() =>
      expect(say).toHaveBeenCalledWith(
        'Saved "Port" in Notes. 2 links rewritten. Not looked into, because they are locked: Secret. Links in them still work',
      ),
    );
  });
});
