import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";
import { actions, called, calls, change, entries, job, open, signal } from "./mac.ts";

const box = () => screen.getByRole("textbox");

beforeAll(async () => {
  entries.push(job({ id: "b".repeat(32), created: Date.now() - 60000, status: "completed", prompt: "Something older", result: "Old" }));
  await open("ask");
  await screen.findByRole("region", { name: "Ask Mercury" });
});

it("starts with an empty box and the keyboard in it", async () => {
  signal({ type: "asked" });
  await waitFor(() => expect(box()).toHaveFocus());
  expect(document.querySelector(".transcript, .top, .notch, .agent-dock")).toBeNull();
});

it("sends to Mercury and shows only this conversation", async () => {
  fireEvent.input(box(), { target: { value: "Compare suppliers" } });
  fireEvent.submit(box().closest("form") as HTMLElement);
  await waitFor(() => expect(actions.map((action) => action.path)).toEqual(["w/studio/action/job.send"]));
  expect(actions[0].body).toMatchObject({ thread: "main", prompt: "Compare suppliers" });
  await change(() => entries.push(job({ id: "c".repeat(32), prompt: "Compare suppliers" })));
  await waitFor(() => expect(document.querySelector(".transcript")).toHaveTextContent("Compare suppliers"));
  expect(document.querySelector(".transcript")).not.toHaveTextContent("Something older");
});

it("closes with Escape and with its button", async () => {
  fireEvent.keyDown(box(), { key: "Escape" });
  await waitFor(() => expect(called("let_go")).toHaveLength(1));
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  await waitFor(() => expect(called("let_go")).toHaveLength(2));
});

it("saves what was typed as a note", async () => {
  actions.length = 0;
  fireEvent.input(box(), { target: { value: "Call the printer\nabout the proofs" } });
  fireEvent.click(screen.getByRole("button", { name: "Save as note" }));
  await waitFor(() => expect(actions).toHaveLength(1));
  expect(actions[0]).toEqual({ path: "notes", body: { title: "Call the printer", body: "Call the printer\nabout the proofs" } });
  await waitFor(() => expect(box()).toHaveValue(""));
});

it("stays open while a file is chosen", async () => {
  fireEvent.click(screen.getByRole("button", { name: "Attach a file" }));
  await waitFor(() => expect(called("keep_open")).toEqual([{ keep: true }]));
});

it("attaches the chosen file even when the window was redrawn while the picker was open", async () => {
  let picker: HTMLInputElement | undefined;
  const click = vi.spyOn(HTMLInputElement.prototype, "click").mockImplementation(function (this: HTMLInputElement) {
    picker = this;
  });
  calls.length = 0;
  actions.length = 0;
  fireEvent.click(screen.getByRole("button", { name: "Attach a file" }));
  await waitFor(() => expect(picker).toBeDefined());
  await change(() => entries.push(job({ id: "d".repeat(32), prompt: "An answer arrives" })));
  Object.defineProperty(picker, "files", { value: [new File(["x"], "plan.txt", { type: "text/plain" })] });
  fireEvent.change(picker as HTMLInputElement);
  await waitFor(() => expect(actions.map((action) => action.path)).toEqual(["w/studio/upload"]));
  await waitFor(() => expect(called("keep_open").at(-1)).toEqual({ keep: false }));
  click.mockRestore();
});

it("starts afresh the next time", async () => {
  await new Promise((done) => setTimeout(done, 5));
  signal({ type: "asked" });
  await waitFor(() => expect(document.querySelector(".transcript")).toBeNull());
});
