import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { NoteItem, SmartFolder, VaultOverview } from "../mercury/api/client";
import { linked, matches } from "../mercury/smart";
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

  it("keep web links and online accounts out of what was synced from this Mac", () => {
    const synced = folder({ sourceApp: "mac-synced" });
    expect(matches(synced, note("a", { source_app: "apple_notes" }), now)).toBe(true);
    for (const source_app of ["google_gmail", "github", "web", undefined]) {
      expect(matches(synced, note("b", { source_app }), now)).toBe(false);
    }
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
    // The saved search is lost for good, so it asks first.
    expect(calls.map((c) => c.at)).not.toContain("DELETE /api/smart-folders/sf");
    click("Confirm removing the smart folder Old one");
    await waitFor(() => expect(calls.map((c) => c.at)).toContain("DELETE /api/smart-folders/sf"));
  });
});

describe("a link", () => {
  it("leads to the note with that id, else to the one in the same folder, then the oldest", () => {
    const notes = [
      note("new", { title: "Plan", created: "2026-03-01T00:00:00Z" }),
      note("old", { title: "Plan", created: "2026-01-01T00:00:00Z" }),
      note("work", { title: "Plan", folder: "Work", created: "2026-04-01T00:00:00Z" }),
      note("was", { title: "Other", aliases: ["Plan"], folder: "Work", created: "2025-01-01T00:00:00Z" }),
    ];
    expect(linked(notes, "plan", "Notes")?.id).toBe("old");
    expect(linked(notes, "Plan#Steps", "Work")?.id).toBe("work");
    expect(linked(notes, "new", "Work")?.id).toBe("new");
    expect(linked(notes, "Nothing", "Notes")).toBeUndefined();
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

/** Answers one address with an error until `mend` is called. */
function broken(at: string) {
  const answer = globalThis.fetch;
  let failing = true;
  vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) =>
    failing && `${init?.method ?? "GET"} ${String(input)}` === at
      ? new Response(JSON.stringify({ error: "The vault is busy." }), { status: 500 })
      : answer(input, init),
  );
  return () => void (failing = false);
}

describe("the new windows", () => {
  it.each([
    ["Trash", "Trash", "GET /api/trash", "Reading the trash…", "The trash is empty.", { items: [] }],
    ["Templates", "Templates", "GET /api/templates", "Reading your templates…", /No templates yet/, { templates: [] }],
    ["Older versions", "Older versions", "GET /api/notes/a/versions", "Reading older versions…", /No older version yet/, { versions: [] }],
  ])("%s says that it is loading, and can try again after a failure", async (button, name, at, loading, empty, reply) => {
    replies[at] = reply;
    const mend = broken(at);
    studio([note("a")]);
    click(button);
    const window = dialog(name);
    expect(window.getByRole("status")).toHaveTextContent(loading);
    expect(await window.findByRole("alert")).toBeInTheDocument();
    expect(window.queryByRole("status")).not.toBeInTheDocument();
    mend();
    fireEvent.click(window.getByRole("button", { name: "Try again" }));
    expect(await window.findByText(empty)).toBeInTheDocument();
    expect(window.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("puts the keyboard on Keep, and Escape drops the question before it closes the trash", async () => {
    replies["GET /api/trash"] = { items: [{ id: "t1", kind: "note", title: "Plan", path: "Notes/Plan.md", deletedAt: "" }] };
    studio([note("a")]);
    click("Trash");
    const ask = await screen.findByRole("button", { name: "Delete Plan for good" });
    ask.focus();
    fireEvent.click(ask);
    expect(screen.getByRole("button", { name: "Keep" })).toHaveFocus();
    const window = screen.getByRole("dialog", { name: "Trash" });
    fireEvent(window, new Event("cancel", { cancelable: true }));
    expect(screen.queryByRole("button", { name: "Keep" })).not.toBeInTheDocument();
    expect(ask).toHaveFocus();
    fireEvent(window, new Event("cancel", { cancelable: true }));
    expect(screen.queryByRole("dialog", { name: "Trash" })).not.toBeInTheDocument();
  });

  it("deletes for good once, however often the button is pressed", async () => {
    replies["GET /api/trash"] = { items: [{ id: "t1", kind: "note", title: "Plan", path: "Notes/Plan.md", deletedAt: "" }] };
    studio([note("a")]);
    click("Trash");
    fireEvent.click(await screen.findByRole("button", { name: "Delete Plan for good" }));
    const yes = screen.getByRole("button", { name: "Yes, delete for good" });
    fireEvent.click(yes);
    fireEvent.click(yes);
    await waitFor(() => expect(sent("DELETE /api/trash/t1")).toHaveLength(1));
  });

  it("makes a smart folder with Enter", async () => {
    studio([note("a")]);
    click("New smart folder");
    const form = dialog("New smart folder");
    type(form.getByLabelText("Name"), "Bids");
    type(form.getByLabelText("Words"), "bid");
    fireEvent.keyDown(form.getByLabelText("Words"), { key: "Enter" });
    await waitFor(() => expect(sent("POST /api/smart-folders")).toHaveLength(1));
  });
});

describe("keyboard and screen reader", () => {
  it("moves through the editor views with the arrow keys", () => {
    studio([note("a")]);
    const edit = screen.getByRole("tab", { name: "Edit" });
    const split = screen.getByRole("tab", { name: "Split" });
    expect(split).toHaveAttribute("tabindex", "-1");
    edit.focus();
    fireEvent.keyDown(edit, { key: "ArrowRight" });
    expect(split).toHaveFocus();
    expect(split).toHaveAttribute("aria-selected", "true");
    fireEvent.keyDown(split, { key: "End" });
    expect(screen.getByRole("tab", { name: "Preview" })).toHaveFocus();
  });

  it("reaches the file picker, names the fields and says which folder is chosen", () => {
    studio([note("a")]);
    expect(document.querySelector('input[type="file"]')).not.toHaveAttribute("hidden");
    expect(screen.getByRole("textbox", { name: "Note title" })).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Note text" })).toBeInTheDocument();
    expect(screen.getByRole("searchbox", { name: "Filter notes" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /All notes/ })).toHaveAttribute("aria-current", "true");
  });
});

describe("an unsaved new note", () => {
  it("is not replaced by a template without a yes, and is still there after Keep", async () => {
    replies["GET /api/templates"] = { templates: ["Weekly"] };
    replies["GET /api/templates/Weekly"] = { name: "Weekly", body: "## Agenda\n" };
    studio([note("a")]);
    click(/^New$/);
    const page = () => screen.getByPlaceholderText(/Write here/);
    type(page(), "words I typed");
    click("Templates");
    fireEvent.click(await screen.findByRole("button", { name: "New note from Weekly" }));
    const keep = await screen.findByRole("button", { name: "Keep my note" });
    expect(keep).toHaveFocus();
    fireEvent.click(keep);
    expect(screen.queryByRole("dialog", { name: "Templates" })).not.toBeInTheDocument();
    expect(page()).toHaveValue("words I typed");

    click("Templates");
    fireEvent.click(await screen.findByRole("button", { name: "New note from Weekly" }));
    fireEvent.click(await screen.findByRole("button", { name: "Replace it" }));
    expect(page()).toHaveValue("## Agenda\n");
    click("Discard");
  });
});

describe("saving over a newer text of a locked note", () => {
  it("says that the newer text is lost for good before it does it", async () => {
    const locked = note("a", { locked: true, body: "[Locked Note]" });
    replies["POST /api/notes/a/unlock"] = { note: { ...locked, title: "Secret", body: "first" } };
    const answer = globalThis.fetch;
    let changed = true;
    vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
      const reply = await answer(input, init);
      if (!changed || String(input) !== "/api/notes/a/locked") return reply;
      changed = false;
      return new Response(JSON.stringify({ error: "This note changed." }), { status: 409 });
    });
    studio([locked]);
    fireEvent.click(screen.getByTestId("lb-unlock-note-btn"));
    type(screen.getByPlaceholderText(/Passphrase/), "open sesame");
    click("Unlock");
    type(await screen.findByPlaceholderText(/Write here/), "mine");
    click("Save");
    fireEvent.click(await screen.findByRole("button", { name: "Save mine over it" }));
    expect(screen.getByText(/no older versions.*lost for good/)).toBeInTheDocument();
    expect(sent("POST /api/notes/a/locked")).toHaveLength(1);
    expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
    click("Cancel");
    expect(screen.getByRole("button", { name: "Save mine over it" })).toHaveFocus();
    click("Save mine over it");
    click("Yes, save over it");
    await waitFor(() => expect(sent("POST /api/notes/a/locked")).toHaveLength(2));
  });
});

/** Opens the locked note "a", whose text on disk the caller can change afterwards. */
async function openLocked(disk: { body: string; version: number }) {
  const locked = note("a", { locked: true, body: "[Locked Note]" });
  const answer = globalThis.fetch;
  vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
    const reply = await answer(input, init);
    if (String(input) === "/api/notes/a/unlock") return new Response(JSON.stringify({ note: { ...locked, title: "Secret", ...disk } }));
    if (String(input) === "/api/notes/a/locked") return new Response(JSON.stringify({ error: "This note changed." }), { status: 409 });
    return reply;
  });
  studio([locked]);
  fireEvent.click(screen.getByTestId("lb-unlock-note-btn"));
  type(screen.getByPlaceholderText(/Passphrase/), "open sesame");
  click("Unlock");
  return screen.findByPlaceholderText(/Write here/);
}

describe("discarding", () => {
  it("shows the newer text of a locked note after a clash", async () => {
    const disk = { body: "first", version: 1 };
    const page = await openLocked(disk);
    type(page, "mine");
    Object.assign(disk, { body: "theirs", version: 2 });
    click("Save");
    fireEvent.click(await screen.findByRole("button", { name: "Discard mine" }));
    click("Yes, discard it");
    await waitFor(() => expect(screen.getByPlaceholderText(/Write here/)).toHaveValue("theirs"));
    expect(screen.queryByRole("button", { name: "Discard" })).not.toBeInTheDocument();
  });

  it("asks before typed text is dropped, and Escape or Keep leaves it", () => {
    studio([note("a")]);
    const page = () => screen.getByPlaceholderText(/Write here/);
    type(page(), "words I typed");
    click("Discard");
    expect(page()).toHaveValue("words I typed");
    expect(screen.getByRole("button", { name: "Keep my note" })).toHaveFocus();
    fireEvent.keyDown(screen.getByRole("button", { name: "Keep my note" }), { key: "Escape" });
    expect(screen.queryByRole("button", { name: "Keep my note" })).not.toBeInTheDocument();
    click("Discard");
    click("Keep my note");
    expect(screen.getByRole("button", { name: "Discard" })).toHaveFocus();
    expect(page()).toHaveValue("words I typed");
    click("Discard");
    click("Yes, discard it");
    expect(page()).toHaveValue("text");
  });

  it("does not ask when no text was typed", () => {
    studio([note("a")]);
    click(/^New$/);
    click("Discard");
    expect(screen.queryByRole("button", { name: "Keep my note" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Discard" })).not.toBeInTheDocument();
  });
});

describe("removing a smart folder", () => {
  // WebKit does not focus a clicked button, so nothing here may wait for it to lose focus.
  it("is called off by a press anywhere else or by Escape", () => {
    studio([note("a")], [folder({ name: "Old one" })]);
    const armed = () => screen.queryByRole("button", { name: "Confirm removing the smart folder Old one" });
    click("Remove the smart folder Old one");
    fireEvent.pointerDown(armed()!);
    expect(armed()).toBeInTheDocument();
    fireEvent.pointerDown(document.body);
    expect(armed()).not.toBeInTheDocument();
    click("Remove the smart folder Old one");
    fireEvent.keyDown(document.body, { key: "Escape" });
    expect(armed()).not.toBeInTheDocument();
    expect(calls.map((c) => c.at)).not.toContain("DELETE /api/smart-folders/sf");
  });
});

describe("an unsaved note", () => {
  const PREFIX = "mercury.noteDraft/";
  const written = () => Object.keys(localStorage).filter((key) => key.startsWith(PREFIX));

  function open(path: string, notes: NoteItem[]) {
    const overview = { workspace_path: path, notes, folders: ["Notes"], smart_folders: [] } as unknown as VaultOverview;
    return render(
      <NotesStudio overview={overview} selectedNoteId={notes[0]?.id ?? null} onSelectNote={vi.fn()} onRefresh={vi.fn()} say={vi.fn()} />,
    );
  }

  it("is written down under its folder and note, and cleared on discard", () => {
    localStorage.clear();
    const view = open("/vault-kept", [note("a")]);
    type(screen.getByDisplayValue("text"), "half a thought");
    expect(written()).toEqual([PREFIX + JSON.stringify(["/vault-kept", "a"])]);
    expect(localStorage.getItem(written()[0])).toContain("half a thought");
    click("Discard");
    click("Yes, discard it");
    expect(written()).toEqual([]);
    view.unmount();
  });

  it("comes back after a reload", () => {
    localStorage.clear();
    const draft = { title: "a", folder: "Notes", category: "note", department: "", tagsText: "", body: "from before", version: 1 };
    localStorage.setItem(PREFIX + JSON.stringify(["/vault-reloaded", "a"]), JSON.stringify(draft));
    open("/vault-reloaded", [note("a")]);
    expect(screen.getByDisplayValue("from before")).toBeTruthy();
  });

  it("is not left written down once its note is locked", () => {
    localStorage.clear();
    localStorage.setItem(PREFIX + JSON.stringify(["/vault-locked", "a"]), JSON.stringify({ body: "secret" }));
    open("/vault-locked", [note("a", { locked: true, body: "" })]);
    expect(written()).toEqual([]);
  });
});

describe("what people found", () => {
  const locked = note("a", { title: "Secret", locked: true, updated: "2026-05-01T00:00:00Z" });

  it("opens an empty draft with New while a locked note is on top", () => {
    studio([locked]);
    fireEvent.click(screen.getByTestId("lb-new-note-btn"));
    expect(screen.getByRole("textbox", { name: /title/i })).toBeTruthy();
    expect(screen.queryByText(/Unlock with passphrase/i)).toBeNull();
    expect(screen.queryByDisplayValue(/checklist item/i)).toBeNull();
  });

  it("starts a new note with no text of its own", async () => {
    studio([note("a")]);
    fireEvent.click(screen.getByTestId("lb-new-note-btn"));
    type(screen.getByRole("textbox", { name: /title/i }), "Only a title");
    click(/^Save/);
    await waitFor(() => expect(sent("POST /api/notes")).toHaveLength(1));
    expect(sent("POST /api/notes")[0]).toMatchObject({ title: "Only a title", body: "" });
  });

  it("says the limit of an attachment and sends nothing", async () => {
    const say = studio([note("a")]);
    const big = new File(["x"], "scan.pdf");
    Object.defineProperty(big, "size", { value: 12 * 1024 * 1024 });
    fireEvent.change(document.querySelector('input[type="file"]')!, { target: { files: [big] } });
    await waitFor(() => expect(say).toHaveBeenCalledWith("This file is larger than 11 MB, so it was not attached."));
    expect(calls.some((c) => c.at.includes("attachments"))).toBe(false);
  });

  it("renames a folder, and deletes one only after saying how many notes go", async () => {
    replies["DELETE /api/folders?name=Work"] = { ok: true, trashed: 2, folders: ["Notes"] };
    const say = studio([note("a", { folder: "Work" }), note("b", { folder: "Work/Bids" })]);
    click(/^Work/);
    click("Rename folder");
    type(screen.getByRole("textbox", { name: "New folder name" }), "Trade");
    click("Rename");
    await waitFor(() => expect(sent("PATCH /api/folders")).toEqual([{ from: "Work", to: "Trade" }]));

    click(/^Work/);
    click("Delete folder");
    expect(screen.getByRole("alertdialog").textContent).toContain("Its 2 notes go to the Trash.");
    expect(calls.some((c) => c.at.startsWith("DELETE /api/folders"))).toBe(false);
    click("Delete");
    await waitFor(() => expect(say).toHaveBeenCalledWith('Deleted the folder "Work". 2 notes are in the Trash'));
  });
});
