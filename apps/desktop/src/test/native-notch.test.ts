import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it } from "vitest";
import { answers, called, calls, change, entries, job, open, signal, workspace } from "./mac.ts";

const id = "a".repeat(32);
const trigger = () => screen.getByRole("button", { name: "Agent activity" });
const content = () => document.querySelector(".notch-content");
const pause = (ms: number) => new Promise((done) => setTimeout(done, ms));

beforeAll(async () => {
  Object.assign(workspace.personal, { notify: "Everything" });
  answers.displays = [
    { id: 1, name: "Studio", frame: { x: 0, y: 0, width: 2560, height: 1440 }, menuBar: 24, notch: null },
    { id: 2, name: "Built-in", frame: { x: 0, y: 1440, width: 1512, height: 982 }, menuBar: 33, notch: { x: 663, y: 1440, width: 186, height: 33 } },
  ];
  await open("notch");
  await screen.findByRole("button", { name: "Agent activity" });
});
beforeEach(() => {
  calls.length = 0;
});

it("draws only the notch, around the camera housing", () => {
  expect(document.querySelector(".top, .agent-dock")).toBeNull();
  const css = document.documentElement.style;
  expect(css.getPropertyValue("--camera")).toBe("186px");
  expect(css.getPropertyValue("--camera-height")).toBe("33px");
  expect(css.getPropertyValue("--below")).toBe("0px");
  expect(document.documentElement).not.toHaveClass("capsule");
});

it("hangs below the menu bar on a display without a camera housing", async () => {
  const both = answers.displays as object[];
  answers.displays = both.slice(0, 1);
  signal({ type: "displays" });
  await waitFor(() => expect(document.documentElement).toHaveClass("capsule"));
  expect(document.documentElement.style.getPropertyValue("--below")).toBe("28px");
  answers.displays = both;
  signal({ type: "displays" });
  await waitFor(() => expect(document.documentElement).not.toHaveClass("capsule"));
});

it("opens while the pointer rests on it and closes after it leaves", async () => {
  signal({ type: "pointer", inside: true, x: 10, y: 10 });
  await pause(150);
  signal({ type: "pointer", inside: false, x: 10, y: 90 });
  await pause(250);
  expect(content()).toBeNull();
  signal({ type: "pointer", inside: true, x: 10, y: 10 });
  await waitFor(() => expect(content()).toHaveTextContent("No current activity"));
  signal({ type: "pointer", inside: false, x: 10, y: 600 });
  await waitFor(() => expect(content()).toBeNull());
  expect(called("let_go")).toEqual([]);
});

it("opens with the shortcut, stays while the pointer is elsewhere, and gives the keyboard back", async () => {
  signal({ type: "toggle" });
  await waitFor(() => expect(content()).not.toBeNull());
  expect(trigger()).toHaveFocus();
  signal({ type: "pointer", inside: false, x: 0, y: 0 });
  await pause(500);
  expect(content()).not.toBeNull();
  fireEvent.keyDown(document.body, { key: "Escape" });
  await waitFor(() => expect(called("let_go")).toHaveLength(1));
  expect(content()).toBeNull();
});

it("shows live work", async () => {
  await change(() => entries.push(job({ id, steps: [{ tool: "Search the web", text: "" }] })));
  await waitFor(() => expect(trigger()).toHaveTextContent("Search the web · 1 step"));
});

it("drops a card while another app is in front, and none while the workspace is", async () => {
  const set = (version: number, status: string) =>
    change(() => entries.splice(entries.findIndex((item) => item.id === id), 1, job({ id, version, status, result: "Two suppliers", ended: Date.now() })));
  signal({ type: "front", front: true });
  await set(2, "completed");
  await pause(80);
  expect(document.querySelector(".notch.open")).toBeNull();
  await set(3, "running");
  signal({ type: "front", front: false });
  await set(4, "completed");
  await waitFor(() => expect(document.querySelector(".notch.open [role=status]")).toHaveTextContent("Mercury"));
  fireEvent.click(screen.getByRole("button", { name: "Open" }));
  await waitFor(() => expect(called("show_main")).toEqual([{ route: "agents/mercury/main" }]));
});

it("drops a test card when Settings asks, even in front of the workspace", async () => {
  signal({ type: "front", front: true });
  signal({ type: "test" });
  await waitFor(() => expect(document.querySelector(".notch.open [role=status]")).toHaveTextContent("Test notification"));
  fireEvent.click(screen.getByRole("button", { name: "Review" }));
  await waitFor(() => expect(called("show_main")).toEqual([{ route: "canvas" }]));
});
