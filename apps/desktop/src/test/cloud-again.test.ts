// The question asked when a notes folder says cloud models are allowed and this Mac has no yes.
import { fireEvent, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, expect, it, vi } from "vitest";

const sent: unknown[] = [];
let askAgain = true;
let ask: () => Promise<void>;
let state: { ws: unknown };

beforeAll(async () => {
  document.body.innerHTML = '<div id="app"></div><dialog id="dialog"></dialog><div id="tip"></div>';
  vi.stubGlobal("fetch", async (url: string, init: RequestInit) => {
    if (url !== "/api/privacy") return Response.json({});
    if (init.method === "POST") {
      sent.push(JSON.parse(init.body as string));
      askAgain = false;
      return Response.json({ ok: true });
    }
    return Response.json({ storageMode: "this_mac", modelMode: "on_device_only", mcpSafeAppendOnly: true, askAgain });
  });
  ({ askCloudAgain: ask } = await import("../shell/cloud-again.js" as string));
  ({ s: state } = await import("../shell/state.js" as string));
  state.ws = { personal: { setup: true } };
});
afterEach(() => {
  sent.length = 0;
  askAgain = true;
  document.querySelector<HTMLDialogElement>("#dialog")!.close();
});

const box = () => document.querySelector<HTMLDialogElement>("#dialog")!;

it.each([
  ["Allow cloud models", "cloud_enabled"],
  ["Keep on this computer", "on_device_only"],
])("says why it asks again and saves %s", async (name, modelMode) => {
  await ask();
  expect(box()).toHaveTextContent("needs your yes on this Mac");
  expect(box()).toHaveTextContent("nothing is sent");
  expect(sent).toEqual([]);
  fireEvent.click(within(box()).getByRole("button", { name, hidden: true }));
  await waitFor(() => expect(sent).toMatchObject([{ modelMode, mcpSafeAppendOnly: true }]));
  await waitFor(() => expect(box().open).toBeFalsy());
  await ask();
  expect(box().open).toBeFalsy();
});

it("asks again when another folder is opened", async () => {
  window.dispatchEvent(new Event("mercury-folder-opened"));
  await waitFor(() => expect(box().open).toBeTruthy());
});
