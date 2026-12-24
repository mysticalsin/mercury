/// <reference types="vite/client" />
import { fireEvent, waitFor, within } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import page from "../../index.html?raw";

const server = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../shell/api.js", () => ({ api: server.api, ApiError: class extends Error {} }));
vi.mock("../shell/state.js", () => ({
  s: { ws: { id: "studio" } },
  draw: () => {},
  preference: vi.fn(),
  action: vi.fn(),
}));

const dialog = () => document.querySelector<HTMLDialogElement>("#dialog")!;
const button = (name: string) => within(dialog()).getByRole("button", { name });
const type = (name: string, value: string) =>
  fireEvent.input(dialog().querySelector(`[name="${name}"]`)!, { target: { value } });
const calls = () => server.api.mock.calls.map((call) => call[0]);
let fire: (cmd: string) => Promise<void>;
let status: Record<string, unknown>;
const made = Date.UTC(2026, 11, 20, 12);
const on = { on: true, shared: null, folder: "/Volumes/Disk", unread: 0, archives: [] };

beforeAll(async () => {
  document.body.innerHTML = new DOMParser().parseFromString(page, "text/html").body.innerHTML;
  await import("../shell/full-backup.js" as string);
  ({ fire } = await import("../shell/ui.js" as string));
});

beforeEach(() => {
  status = { on: false, shared: null, archives: [] };
  server.api.mockReset();
  server.api.mockImplementation(async (name: string) => {
    if (name === "keep/on") return { recoveryKey: "AAAA-BBBB-CCCC-DDDD-EEEE-FFFF-GGGG-HHHH" };
    if (name === "keep/bring")
      return { notes: "/Users/x/Notes", files: 3, signIns: ["Connected app: Tracker"], notIncluded: [], restartNeeded: true };
    return status;
  });
});

it("shows the recovery key once, with what happens without it, and then backs up", async () => {
  await fire("full-backup");
  await waitFor(() => expect(dialog()).toHaveTextContent("Switch on backups"));
  type("folder", "/Volumes/Disk");
  fireEvent.submit(dialog().querySelector("form")!);
  await waitFor(() => expect(dialog()).toHaveTextContent("AAAA-BBBB-CCCC-DDDD-EEEE-FFFF-GGGG-HHHH"));
  expect(dialog()).toHaveTextContent("Nothing can be brought back without this key.");
  expect(calls()).toEqual(["keep", "keep/on"]);
  status = { ...on, lastBackup: made, problem: "", noBackupSince: null };
  fireEvent.click(button("I have written it down"));
  await waitFor(() => expect(dialog()).toHaveTextContent("Daily backups go to /Volumes/Disk"));
  expect(calls()).toContain("keep/now");
  expect(dialog()).not.toHaveTextContent("AAAA-BBBB");
});

it("says since when there is no backup", async () => {
  status = { ...on, lastBackup: made, problem: "The folder is not there.", noBackupSince: made };
  await fire("full-backup");
  await waitFor(() => expect(dialog()).toHaveTextContent(/No backup since .*20.*The folder is not there\./));
});

it("says which sign-ins must be done again after bringing everything back", async () => {
  await fire("full-bring");
  await waitFor(() => expect(dialog()).toHaveTextContent("Bring everything back"));
  type("file", "/Volumes/Disk/copy.mercurybackup");
  type("key", "AAAA");
  type("notes", "/Users/x/Notes");
  fireEvent.submit(dialog().querySelector("form")!);
  await waitFor(() => expect(dialog()).toHaveTextContent("Connected app: Tracker"));
  expect(dialog()).toHaveTextContent("Quit Mercury and open it again");
  expect(server.api).toHaveBeenLastCalledWith("keep/bring", {
    file: "/Volumes/Disk/copy.mercurybackup",
    key: "AAAA",
    notes: "/Users/x/Notes",
  });
});

it("names what the last backup could not take", async () => {
  const missing = [{ what: "Away.md", why: "It was still in the cloud, not on this computer.", lost: true }];
  status = { ...on, lastBackup: made, problem: "", noBackupSince: null, unread: 1, missing };
  await fire("full-backup");
  await waitFor(() => expect(dialog()).toHaveTextContent("Not in the last backup (1):"));
  expect(dialog()).toHaveTextContent("Away.md: It was still in the cloud");
});

it("names what could not be brought back", async () => {
  const notIncluded = [
    { what: "Projects", why: "This folder could not be read.", lost: true },
    { what: "What Hover remembers", why: "It stays on the computer that learned it.", lost: false },
  ];
  server.api.mockImplementation(async (name: string) =>
    name === "keep/bring" ? { notes: "/Users/x/Notes", files: 3, signIns: [], notIncluded } : status,
  );
  await fire("full-bring");
  await waitFor(() => expect(dialog()).toHaveTextContent("Bring everything back"));
  type("file", "/Volumes/Disk/copy.mercurybackup");
  type("notes", "/Users/x/Notes");
  fireEvent.submit(dialog().querySelector("form")!);
  await waitFor(() => expect(dialog()).toHaveTextContent("so not brought back (1):"));
  expect(dialog()).toHaveTextContent("Projects: This folder could not be read.");
});

it("keeps the recovery key open however often Escape is pressed", async () => {
  await fire("full-backup");
  await waitFor(() => expect(dialog()).toHaveTextContent("Switch on backups"));
  // An ordinary window lets the key through, so the browser closes it.
  expect(fireEvent.keyDown(button("Close"), { key: "Escape" })).toBe(true);
  type("folder", "/Volumes/Disk");
  fireEvent.submit(dialog().querySelector("form")!);
  await waitFor(() => expect(dialog()).toHaveTextContent("I have written it down"));
  for (let i = 0; i < 3; i++)
    expect(fireEvent.keyDown(button("I have written it down"), { key: "Escape" })).toBe(false);
});
