// "Agents may not read this", and the list of who has read a note or a Brain item.
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { FolderAccess, NoteAccess } from "../mercury/components/AgentsAccess";
import { showReaders } from "../shell/readers.js";

let sent: [string, unknown][];
let replies: Record<string, unknown>;

beforeEach(() => {
  sent = [];
  replies = {};
  document.body.replaceChildren();
  vi.restoreAllMocks();
  vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
    const at = `${init?.method ?? "GET"} ${String(input)}`;
    if (init?.body) sent.push([at, JSON.parse(String(init.body))]);
    return new Response(JSON.stringify(replies[at] ?? {}), { status: 200 });
  });
});

const since = Date.parse("2026-12-01T10:00:00Z");
const read = { reader: "Scout", via: "agent", at: since + 60_000 };

it("closes a note to agents and shows who read it", async () => {
  replies["GET /api/notes/a/readers"] = { closed: false, closedFolder: null, since, readers: [read, { ...read, reader: "Editor key", via: "tool" }] };
  replies["POST /api/notes/a/closed"] = { closed: true, closedFolder: null, since, readers: [] };
  render(<NoteAccess id="a" changed="Notes" say={vi.fn()} />);
  const box = await screen.findByRole("checkbox", { name: "Agents may not read this" });
  expect(screen.getByRole("list", { name: "Read by", hidden: true })).toHaveTextContent("Scout, agent");
  expect(document.body).toHaveTextContent("Editor key, outside tool or key");
  fireEvent.click(box);
  await waitFor(() => expect(box).toBeChecked());
  expect(sent).toEqual([["POST /api/notes/a/closed", { closed: true }]]);
  expect(document.body).toHaveTextContent("No agent, outside tool or key has read it.");
});

it("leaves a note of a closed folder to the folder", async () => {
  replies["GET /api/notes/a/readers"] = { closed: false, closedFolder: "Private", since, readers: [] };
  render(<NoteAccess id="a" changed="Private" say={vi.fn()} />);
  const box = await screen.findByRole("checkbox", { name: "Agents may not read this" });
  expect(box).toBeChecked();
  expect(box).toBeDisabled();
  expect(document.body).toHaveTextContent("The folder Private is closed to agents");
});

it("closes a folder, and a folder inside a closed one follows it", async () => {
  replies["POST /api/folders/closed"] = { folders: ["Private"] };
  const changed = vi.fn();
  const view = render(<FolderAccess folder="Private" chosen={[]} onChange={changed} say={vi.fn()} />);
  fireEvent.click(screen.getByRole("checkbox"));
  await waitFor(() => expect(changed).toHaveBeenCalledWith(["Private"]));
  expect(sent).toEqual([["POST /api/folders/closed", { name: "Private", closed: true }]]);
  view.rerender(<FolderAccess folder="private/Plans" chosen={["Private"]} onChange={changed} say={vi.fn()} />);
  expect(screen.getByRole("checkbox")).toBeChecked();
  expect(screen.getByRole("checkbox")).toBeDisabled();
});

it("lists who read a Brain item", async () => {
  document.body.innerHTML = '<dialog id="dialog"><div data-readers="k1"></div></dialog>';
  replies["GET /api/items/k1/readers"] = { since, readers: [read] };
  await showReaders("k1");
  expect(document.querySelector("[data-readers]")).toHaveTextContent("Scout, agent");
  expect(document.querySelector("[data-readers]")).toHaveTextContent("Your own reading is not in it.");
});
