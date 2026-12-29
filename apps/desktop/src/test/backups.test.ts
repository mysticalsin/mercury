/// <reference types="vite/client" />
import { fireEvent, waitFor, within } from "@testing-library/react";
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

const made = Date.UTC(2026, 11, 20, 15, 30);
const list = {
  databases: [
    {
      key: "workspace", name: "Workspace", folder: "/state/workspace.sqlite.backups",
      damaged: null, note: null, planned: null,
      backups: [{ file: "20261220T153000000-daily.sqlite", made, kind: "daily", size: 4096 }],
    },
  ],
};

const dialog = () => document.querySelector<HTMLDialogElement>("#dialog")!;
let fire: (cmd: string) => Promise<void>;

beforeAll(async () => {
  document.body.innerHTML = new DOMParser().parseFromString(page, "text/html").body.innerHTML;
  server.api.mockImplementation(async (name: string) => (name === "backups" ? list : { restartNeeded: true }));
  await import("../shell/backups.js" as string);
  ({ fire } = await import("../shell/ui.js" as string));
});

it("asks before a backup is restored and says that Mercury has to be opened again", async () => {
  await fire("backups");
  await waitFor(() => expect(dialog()).toHaveTextContent("Daily"));
  expect(dialog()).toHaveTextContent("/state/workspace.sqlite.backups");
  fireEvent.click(within(dialog()).getByRole("button", { name: /Restore the Workspace backup from/ }));
  await waitFor(() => expect(dialog()).toHaveTextContent("The present state is backed up first."));
  expect(dialog()).toHaveTextContent("text agents read from a note that was locked later");
  expect(server.api.mock.calls.map((call) => call[0])).toEqual(["backups"]);
  fireEvent.submit(dialog().querySelector("form")!);
  await waitFor(() => expect(document.body).toHaveTextContent("Quit Mercury and open it again"));
  expect(server.api).toHaveBeenLastCalledWith("backups/restore", {
    database: "workspace",
    file: "20261220T153000000-daily.sqlite",
  });
});
