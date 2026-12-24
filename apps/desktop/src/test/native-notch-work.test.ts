import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it } from "vitest";
import { actions, answers, called, calls, change, entries, job, open, signal, workspace } from "./mac.ts";

const one = "a".repeat(32);
const two = "b".repeat(32);
const trigger = () => screen.getByRole("button", { name: "Agent activity" });
const content = () => document.querySelector(".notch-content") as HTMLElement;
const approval = {
  status: "waiting",
  wait: "approval",
  question: "Allow send message?",
  proposal: { tool: "send", name: "Send message", text: "Hello team" },
  modelCall: true,
};

beforeAll(async () => {
  // jsdom has no layout: the card's text is short enough to be read whole.
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 40 });
  Object.assign(workspace.personal, { notify: "Everything" });
  answers.displays = [
    { id: 1, name: "Studio", frame: { x: 0, y: 0, width: 2560, height: 1440 }, menuBar: 24, notch: null, here: true },
  ];
  await open("notch");
  await screen.findByRole("button", { name: "Agent activity" });
});
beforeEach(() => {
  calls.length = 0;
  actions.length = 0;
});

it("sits inside the menu bar on a display without a camera housing", async () => {
  await waitFor(() => expect(document.documentElement).toHaveClass("capsule"));
  expect(document.documentElement.style.getPropertyValue("--capsule-height")).toBe("20px");
});

it("says how many wait and counts the steps of several agents", async () => {
  await change(() =>
    entries.push(
      job({ id: one, steps: [{ tool: "Tool", text: "List channels" }] }),
    ),
  );
  await waitFor(() => expect(trigger()).toHaveTextContent("List channels · 1 step"));
  await change(() => entries.push(job({ id: two, agent: "other", steps: [{ tool: "Brain", text: "Read" }] })));
  await waitFor(() => expect(trigger()).toHaveTextContent("2 agents · 2 steps"));
});

it("answers an approval card with the details of the chat", async () => {
  await change(() => {
    entries.splice(entries.findIndex((item) => item.id === two), 1);
    entries.splice(entries.findIndex((item) => item.id === one), 1, job({ id: one, version: 2, ...approval }));
    Object.assign(workspace.inbox, { ids: [one] });
  });
  await waitFor(() => expect(trigger()).toHaveTextContent("1 waiting"));
  signal({ type: "toggle" });
  await waitFor(() => expect(content()).toHaveTextContent("Hello team"));
  expect(content()).toHaveTextContent("Allow send message?");
  const allow = content().querySelector('[data-cmd="approve"]') as HTMLButtonElement;
  await waitFor(() => expect(allow).toBeEnabled());
  fireEvent.click(allow);
  await waitFor(() => expect(actions).toHaveLength(1));
  expect(actions[0]).toMatchObject({ path: "w/studio/action/job.respond", body: { id: one, version: 2, choice: "approve" } });
});

it("closes with Escape on a card, without answering it", async () => {
  await change(() => {
    entries.splice(entries.findIndex((item) => item.id === one), 1, job({ id: one, version: 3, ...approval }));
  });
  if (!content()) signal({ type: "toggle" });
  await waitFor(() => expect(content()).toHaveTextContent("Hello team"));
  actions.length = 0;
  fireEvent.keyDown(content().querySelector("pre") as HTMLElement, { key: "Escape" });
  await waitFor(() => expect(content()).toBeNull());
  expect(actions).toEqual([]);
  signal({ type: "toggle" });
  await waitFor(() => expect(content()).toHaveTextContent("Hello team"));
  expect(content().querySelector('[data-cmd="deny"]')).not.toHaveAttribute("aria-keyshortcuts");
});

it("opens the chat for what a card cannot do here", async () => {
  fireEvent.click(screen.getByRole("button", { name: "Open chat" }));
  await waitFor(() => expect(called("show_main")).toHaveLength(1));
});

it("counts what still needs the person once nothing is left to show", async () => {
  await change(() => Object.assign(workspace.notch, { dismissed: [one] }));
  signal({ type: "toggle" });
  await waitFor(() => expect(content()).toHaveTextContent("1 thing still needs you."));
  fireEvent.click(screen.getByRole("button", { name: "Open" }));
  await waitFor(() => expect(called("show_main")).toEqual([{ route: "canvas" }]));
  await change(() => Object.assign(workspace.notch, { dismissed: [] }));
});

it("says only that work is going on while the display is mirrored", async () => {
  await change(() => entries.push(job({ id: two, prompt: "Secret plan", steps: [] })));
  signal({ type: "presenting", mirrored: true, fullScreen: false });
  if (!content()) signal({ type: "toggle" });
  await waitFor(() => expect(content()).toHaveTextContent("work is going on"));
  expect(document.querySelector(".notch")).not.toHaveTextContent("Secret plan");
  expect(document.querySelector(".notch")).not.toHaveTextContent("Hello team");
  signal({ type: "presenting", mirrored: false, fullScreen: false });
});

it("taps the trackpad on a press", async () => {
  fireEvent.pointerDown(trigger());
  await waitFor(() => expect(called("tap")).toHaveLength(1));
});

it("says what was just finished on this Mac, ticked only where the window showed it", async () => {
  const said = "✓ Step 2: Press Send Message";
  await change(() => {
    entries.splice(0, entries.length, job({ id: one, version: 9, status: "completed", ended: Date.now(),
      steps: [{ tool: "Mac", text: said }, { tool: "Tool", text: "Answered" }] }));
    Object.assign(workspace.inbox, { ids: [one] });
  });
  if (!content()) signal({ type: "toggle" });
  await waitFor(() => expect(content()).toHaveTextContent(said));
});

it("asks for one step on this Mac with a yes for that time only, or a no", async () => {
  const proposal = { tool: "mac_press", name: "Press in an app", verb: "One time", text: "Step 2 of 2: Press Send Message" };
  await change(() => {
    entries.splice(0, entries.length, job({ id: one, version: 11, ...approval, question: "Allow Press in an app?", proposal }));
    Object.assign(workspace.inbox, { ids: [one] });
  });
  if (!content()) signal({ type: "toggle" });
  await waitFor(() => expect(content()).toHaveTextContent("Press Send Message"));
  expect(content().querySelector('[data-cmd="approve"]')).toHaveTextContent("One time");
  expect(content().querySelector('[data-cmd="deny"]')).toHaveTextContent("No");
});
