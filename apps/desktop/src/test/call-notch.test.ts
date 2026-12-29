import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";
import { change, open, signal, workspace } from "./mac.ts";

const asked: string[] = [];
let hint: object | null = { heard: "What does it cost?", text: "12 euro per seat.", title: "Atlas pricing", left: 9000 };
let slow = 0;
const card = () => document.querySelector(".call-hint");
let seconds = 0;
/** The recording goes on by one second. */
const tick = () => signal({ type: "recording", on: true, paused: false, seconds: ++seconds });

beforeAll(async () => {
  await open("notch");
  await screen.findByRole("button", { name: "Agent activity" });
  const usual = globalThis.fetch;
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    if (!url.startsWith("/api/call/hint")) return usual(url, init);
    asked.push(url);
    const found = { next: asked.length, hint };
    if (slow) vi.setSystemTime(Date.now() + slow);
    return Response.json(found);
  });
});

it("looks for no suggestion until the person switches them on", async () => {
  tick();
  await new Promise((done) => setTimeout(done, 30));
  expect(asked).toEqual([]);
  expect(card()).toBeNull();
});

it("shows one suggestion at a time, and takes it away after ten seconds", async () => {
  const timers = vi.spyOn(globalThis, "setTimeout");
  await change(() => Object.assign(workspace.personal, { callHints: true }));
  tick();
  await waitFor(() => expect(card()).toHaveTextContent("12 euro per seat."));
  expect(card()).toHaveTextContent("Atlas pricing");
  tick();
  tick();
  await new Promise((done) => setTimeout(done, 20));
  expect(asked).toHaveLength(1);
  const [leave] = timers.mock.calls.find(([, after]) => after === 10_000)!;
  timers.mockRestore();
  // Nothing new was said meanwhile.
  const kept = hint;
  hint = null;
  (leave as () => void)();
  expect(card()).toBeNull();
  await new Promise((done) => setTimeout(done, 20));
  hint = kept;
});

it("does not show one that arrives too late", async () => {
  asked.length = 0;
  slow = 9500;
  vi.useFakeTimers({ toFake: ["Date"] });
  tick();
  await waitFor(() => expect(asked).toHaveLength(1));
  await new Promise((done) => setTimeout(done, 30));
  expect(card()).toBeNull();
  vi.useRealTimers();
  slow = 0;
});

it("shows none while details are hidden or the screen is mirrored, and takes away the one there is", async () => {
  tick();
  await waitFor(() => expect(card()).not.toBeNull());
  signal({ type: "presenting", mirrored: true, fullScreen: false });
  await waitFor(() => expect(card()).toBeNull());
  asked.length = 0;
  tick();
  await new Promise((done) => setTimeout(done, 30));
  expect(asked).toEqual([]);
  signal({ type: "presenting", mirrored: false, fullScreen: false });
});

it("can be dismissed", async () => {
  tick();
  await waitFor(() => expect(card()).not.toBeNull());
  hint = null;
  fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
  await waitFor(() => expect(card()).toBeNull());
});
