// "Ask for Touch ID to open Mercury", in the Mac window.
import { fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, expect, it, vi } from "vitest";
import { answers, called, open, workspace } from "./mac.ts";

const cover = () => document.querySelector<HTMLDialogElement>("#app-lock");

beforeAll(async () => {
  Object.assign(workspace.personal, { appLock: true });
  answers.confirm = false;
  location.hash = "#agents";
  await open("main");
  await screen.findByRole("navigation", { name: "Main" });
});
afterEach(() => vi.restoreAllMocks());

it("covers the window when Mercury opens, until macOS says it is the person", async () => {
  await waitFor(() => expect(cover()?.open).toBe(true));
  await waitFor(() => expect(cover()).toHaveTextContent("Mercury stays closed"));
  // Opening Mercury is no proof for a sensitive change.
  expect(called("confirm")).toEqual([{ reason: "open your notes", opening: true }]);
  // Closing the box does not open Mercury.
  cover()!.close();
  expect(cover()!.open).toBe(true);
  answers.confirm = true;
  fireEvent.click(cover()!.querySelector("button")!);
  await waitFor(() => expect(cover()).toBeNull());
});

it("asks again after a pause, and not before one", async () => {
  answers.confirm = false;
  fireEvent.pointerDown(window);
  expect(cover()).toBeNull();
  const later = Date.now() + 6 * 60_000;
  vi.spyOn(Date, "now").mockReturnValue(later);
  fireEvent.pointerDown(window);
  await waitFor(() => expect(cover()?.open).toBe(true));
  answers.confirm = true;
  fireEvent.click(cover()!.querySelector("button")!);
  await waitFor(() => expect(cover()).toBeNull());
});

it("takes no shortcut while it is closed, and stays above a box that opens", async () => {
  answers.confirm = false;
  const later = Date.now() + 12 * 60_000;
  vi.spyOn(Date, "now").mockReturnValue(later);
  fireEvent.pointerDown(window);
  await waitFor(() => expect(cover()?.open).toBe(true));
  const search = () => document.querySelector<HTMLDialogElement>("#dialog")!;
  fireEvent.keyDown(document.body, { key: "k", metaKey: true });
  fireEvent.keyDown(cover()!.querySelector("button")!, { key: "k", metaKey: true });
  expect(search().open).toBe(false);
  // A box that something else opens goes under the cover.
  const raised = vi.spyOn(cover()!, "showModal");
  const box = document.body.appendChild(document.createElement("dialog"));
  box.showModal();
  await waitFor(() => expect(raised).toHaveBeenCalled());
  expect(cover()!.open).toBe(true);
  box.remove();
  answers.confirm = true;
  fireEvent.click(cover()!.querySelector("button")!);
  await waitFor(() => expect(cover()).toBeNull());
});
