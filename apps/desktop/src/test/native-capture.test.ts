import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";
import { actions, called, calls, open, signal } from "./mac.ts";

const box = () => screen.getByRole("textbox", { name: "What to keep" });
const type = (value: string) => fireEvent.input(box(), { target: { value } });

beforeAll(async () => {
  await open("ask");
  await screen.findByRole("region", { name: "Ask Mercury" });
});

it("opens with the words of the link and saves nothing by itself", async () => {
  signal({ type: "capture", text: "Low water at six" });
  await screen.findByRole("region", { name: "Capture" });
  expect(box()).toHaveValue("Low water at six");
  await waitFor(() => expect(box()).toHaveFocus());
  expect(actions).toEqual([]);
});

it("keeps the window while there are words in it, and saves them where the person says", async () => {
  calls.length = 0;
  type("Order the sailcloth");
  await waitFor(() => expect(called("keep_open")).toEqual([{ keep: true }]));
  fireEvent.input(screen.getByRole("textbox", { name: "Folder" }), { target: { value: "Boat" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(actions.map((action) => action.path)).toEqual(["capture"]));
  expect(actions[0].body).toEqual({ text: "Order the sailcloth", folder: "Boat" });
  await waitFor(() => expect(box()).toHaveValue(""));
  await waitFor(() => expect(called("keep_open").at(-1)).toEqual({ keep: false }));
});

it("sends a lone address as a link", async () => {
  actions.length = 0;
  type("https://www.example.org/tides");
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(actions.map((action) => action.path)).toEqual(["capture/link"]));
  expect(actions[0].body).toEqual({ url: "https://www.example.org/tides", folder: "Boat" });
});

it("saves a pasted file at once", async () => {
  actions.length = 0;
  const file = new File(["abc"], "plan.txt", { type: "text/plain" });
  fireEvent.paste(box(), { clipboardData: { files: [file] } });
  await waitFor(() => expect(actions.map((action) => action.path)).toEqual(["capture"]));
  expect(actions[0].body).toEqual({ name: "plan.txt", contentBase64: "YWJj", folder: "Boat" });
});

it("goes back to asking when the ask key is used", async () => {
  signal({ type: "asked" });
  await screen.findByRole("region", { name: "Ask Mercury" });
});

it("lets the window hide again when choosing a file is cancelled", async () => {
  signal({ type: "capture" });
  await screen.findByRole("region", { name: "Capture" });
  type("");
  calls.length = 0;
  let chooser: HTMLInputElement | undefined;
  const click = vi.spyOn(HTMLInputElement.prototype, "click").mockImplementation(function (this: HTMLInputElement) {
    chooser = this;
  });
  fireEvent.click(screen.getByRole("button", { name: "Add a file" }));
  await waitFor(() => expect(chooser).toBeDefined());
  expect(called("keep_open").at(-1)).toEqual({ keep: true });
  chooser!.oncancel?.(new Event("cancel"));
  click.mockRestore();
  await waitFor(() => expect(called("keep_open").at(-1)).toEqual({ keep: false }));
});
