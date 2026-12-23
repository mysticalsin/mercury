/// <reference types="vite/client" />
// What the check of the record of actions says on screen.
import { waitFor } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";
import page from "../../index.html?raw";

const server = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../shell/api.js", () => ({ api: server.api, ApiError: class extends Error {} }));
vi.mock("../shell/state.js", () => ({
  s: { ws: { id: "studio" } },
  draw: () => {},
  preference: vi.fn(),
  action: vi.fn(),
}));

const noticed = Date.UTC(2026, 11, 20, 15, 30);
const gap = {
  entry: 11,
  at: noticed,
  text: "The file is older than the record on this Mac. 5 newer entries are not in it.",
  by: "owner@example.invalid",
  confirmed: noticed + 60_000,
};
const clean = { ok: true, entries: 7, problems: [], notes: [], gaps: [], confirm: [], unchecked: false };
let check: object = clean;

const dialog = () => document.querySelector<HTMLDialogElement>("#dialog")!;
let fire: (cmd: string) => Promise<void>;

beforeAll(async () => {
  document.body.innerHTML = new DOMParser().parseFromString(page, "text/html").body.innerHTML;
  server.api.mockImplementation(async (name: string) =>
    name === "actions/verify" ? check : { entries: [], next: null, days: 365 },
  );
  await import("../shell/actions.js" as string);
  ({ fire } = await import("../shell/ui.js" as string));
});

it("says that nothing was changed only when the record holds no restore and no gap", async () => {
  await fire("action-record-check");
  await waitFor(() => expect(dialog()).toHaveTextContent("Nothing was changed or removed. 7 entries checked."));

  check = { ...clean, gaps: [gap] };
  await fire("action-record-check");
  await waitFor(() => expect(dialog()).toHaveTextContent("5 newer entries are not in it."));
  expect(dialog()).not.toHaveTextContent("Nothing was changed or removed");
  expect(dialog()).toHaveTextContent("A restore or missing entries are in this record. 7 entries checked.");
  expect(dialog()).toHaveTextContent(/Noticed December 20 .* Confirmed by owner@example\.invalid on /);
});
