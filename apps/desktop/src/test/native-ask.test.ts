import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeAll, expect, it } from "vitest";
import { actions, called, change, entries, job, open, signal } from "./mac.ts";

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

it("starts afresh the next time", async () => {
  await new Promise((done) => setTimeout(done, 5));
  signal({ type: "asked" });
  await waitFor(() => expect(document.querySelector(".transcript")).toBeNull());
});
