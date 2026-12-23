import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { NoteItem, SmartFolder, VaultOverview } from "../mercury/api/client";
import { matches } from "../mercury/smart";
import { NotesStudio } from "../mercury/views/NotesStudio";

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

const folder = (more: Partial<SmartFolder>): SmartFolder => ({
  id: "sf",
  name: "Mine",
  icon: "search",
  tags: [],
  pinnedOnly: false,
  hasChecklist: false,
  ...more,
});

let calls: { at: string; body: unknown }[];
let replies: Record<string, unknown>;

beforeEach(() => {
  calls = [];
  replies = { "GET /api/notes/a/mentions": { backlinks: [], unlinked: [] } };
  vi.restoreAllMocks();
  vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
    const at = `${init?.method ?? "GET"} ${String(input)}`;
    calls.push({ at, body: init?.body ? JSON.parse(String(init.body)) : null });
    return new Response(JSON.stringify(replies[at] ?? {}), { status: 200 });
  });
});

const sent = (at: string) => calls.filter((c) => c.at === at).map((c) => c.body);

function studio(notes: NoteItem[], smart: SmartFolder[] = []) {
  const overview = { notes, folders: ["Notes", "Work"], smart_folders: smart } as unknown as VaultOverview;
  const say = vi.fn();
  render(
    <NotesStudio overview={overview} selectedNoteId={notes[0]?.id ?? null} onSelectNote={vi.fn()} onRefresh={vi.fn()} say={say} />,
  );
  return say;
}

const click = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));
const dialog = (name: string) => within(screen.getByRole("dialog", { name }));
const type = (box: HTMLElement, value: string) => fireEvent.change(box, { target: { value } });

describe("smart folders", () => {
  const now = Date.parse("2026-01-11T00:00:00Z");

  it("match on folder, words and age, and never on the text of a locked note", () => {
    const old = note("Harbour", { folder: "Work/Bids", body: "rope" });
    expect(matches(folder({ folder: "Work", text: "ROPE", olderDays: 7 }), old, now)).toBe(true);
    expect(matches(folder({ withinDays: 7 }), old, now)).toBe(false);
    expect(matches(folder({ folder: "Wor" }), old, now)).toBe(false);
    expect(matches(folder({ text: "rope" }), { ...old, locked: true }, now)).toBe(false);
  });

  it("are made and removed in the interface", async () => {
    studio([note("a")], [folder({ name: "Old one" })]);
    click("New smart folder");
    const form = dialog("New smart folder");
    const make = form.getByRole("button", { name: "Make smart folder" });
    type(form.getByLabelText("Name"), "Bids");
    expect(make).toBeDisabled();
    type(form.getByLabelText("Words"), "bid");
    type(form.getByLabelText("Changed in the last (days)"), "30");
    fireEvent.click(make);
    await waitFor(() => expect(sent("POST /api/smart-folders")).toHaveLength(1));
    expect(sent("POST /api/smart-folders")[0]).toMatchObject({ name: "Bids", text: "bid", withinDays: 30 });
    click("Remove the smart folder Old one");
    await waitFor(() => expect(calls.map((c) => c.at)).toContain("DELETE /api/smart-folders/sf"));
  });
});

describe("trash", () => {
  const items = [
    { id: "t1", kind: "note", title: "Plan", path: "Notes/Plan.md", deletedAt: "2026-01-02T00:00:00Z" },
    { id: "bad", kind: "damaged", title: "An item that cannot be read", path: ".rain/trash/bad", deletedAt: "", problem: "The record is damaged." },
  ];

  it("restores one, and deletes or empties only after a question", async () => {
    replies["GET /api/trash"] = { items };
    studio([note("a")]);
    click("Trash");
    expect(await screen.findByText("The record is damaged.")).toBeInTheDocument();
    expect(screen.getByText(/\.rain\/trash\/bad/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Restore An item that cannot be read" })).not.toBeInTheDocument();
    click("Restore Plan");
    await waitFor(() => expect(sent("POST /api/trash/t1/restore")).toHaveLength(1));

    click("Delete An item that cannot be read for good");
    expect(sent("DELETE /api/trash/bad")).toHaveLength(0);
    click("Yes, delete for good");
    await waitFor(() => expect(sent("DELETE /api/trash/bad")).toHaveLength(1));

    click("Empty the trash");
    expect(sent("DELETE /api/trash")).toHaveLength(0);
    click("Yes, delete for good");
    await waitFor(() => expect(sent("DELETE /api/trash")).toHaveLength(1));
  });
});

describe("templates", () => {
  it("start a new note, and a note is saved as one", async () => {
    replies["GET /api/templates"] = { templates: ["Weekly"] };
    replies["GET /api/templates/Weekly"] = { name: "Weekly", body: "## Agenda\n" };
    studio([note("a")]);
    click("Templates");
    fireEvent.click(await screen.findByRole("button", { name: "Save as template" }));
    await waitFor(() => expect(sent("POST /api/notes/a/template")).toEqual([{ name: "a" }]));
    fireEvent.click(await screen.findByRole("button", { name: "New note from Weekly" }));
    await waitFor(() => expect(screen.getByPlaceholderText(/Write here/)).toHaveValue("## Agenda\n"));
    expect(screen.getByPlaceholderText("Note title…")).toHaveValue("");
  });
});

describe("older versions", () => {
  it("are listed, shown and restored", async () => {
    replies["GET /api/notes/a/versions"] = { versions: [{ id: "9", saved: "2026-01-02T00:00:00Z", title: "Before" }] };
    replies["GET /api/notes/a/versions/9"] = { version: { id: "9", saved: "", title: "Before", body: "old words" } };
    replies["POST /api/notes/a/versions/9/restore"] = { note: note("a") };
    studio([note("a")]);
    click("Older versions");
    fireEvent.click(await screen.findByRole("button", { name: /Before/ }));
    expect(await screen.findByText("old words")).toBeInTheDocument();
    click("Restore this version");
    await waitFor(() => expect(sent("POST /api/notes/a/versions/9/restore")).toEqual([{ version: 1 }]));
  });
});

describe("a locked note", () => {
  it("is edited and saved while it stays locked", async () => {
    const locked = note("a", { locked: true, body: "[Locked Note]" });
    replies["POST /api/notes/a/unlock"] = { note: { ...locked, title: "Secret", body: "first" } };
    replies["POST /api/notes/a/locked"] = { note: { ...locked, title: "Secret", body: "second", version: 2 } };
    const say = studio([locked]);
    fireEvent.click(screen.getByTestId("lb-unlock-note-btn"));
    type(screen.getByPlaceholderText(/Passphrase/), "open sesame");
    click("Unlock");
    const page = await waitFor(() => screen.getByPlaceholderText(/Write here/));
    type(page, "second");
    click("Lock note");
    expect(say).toHaveBeenLastCalledWith("Save or discard your changes first");
    expect(screen.queryByTestId("lb-notes-push-enterprise-btn")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Older versions" })).not.toBeInTheDocument();
    click("Save");
    await waitFor(() =>
      expect(sent("POST /api/notes/a/locked")).toEqual([
        { passphrase: "open sesame", title: "Secret", body: "second", tags: [], version: 1 },
      ]),
    );
    await waitFor(() => expect(screen.queryByRole("button", { name: "Discard" })).not.toBeInTheDocument());
    expect(sent("POST /api/notes")).toHaveLength(0);
    click("Lock note");
    expect(screen.getByTestId("lb-unlock-note-btn")).toBeInTheDocument();
  });
});
