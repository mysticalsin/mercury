import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { ReadAloud } from "../mercury/views/ReadAloud";

let voice = { available: true, reading: false, paused: false };
const sent: unknown[] = [];
const server = () =>
  vi.stubGlobal("fetch", async (_: string, init: RequestInit = {}) => {
    if (init.method === "POST") {
      const { step, text } = JSON.parse(String(init.body));
      sent.push([step, text]);
      voice = { available: true, reading: step !== "stop", paused: step === "pause" };
    }
    return new Response(JSON.stringify(voice));
  });
const click = async (name: string) => fireEvent.click(await screen.findByRole("button", { name }));

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("reads, pauses, goes on and stops, and stops when the note is left", async () => {
  server();
  const view = render(<ReadAloud text="Ship it." say={() => {}} />);
  await click("Read aloud");
  await click("Pause reading");
  await click("Go on reading");
  await click("Stop reading");
  await click("Read aloud");
  await screen.findByRole("button", { name: "Stop reading" });
  view.unmount();
  await waitFor(() => expect(sent.map((s) => (s as string[])[0])).toEqual(["start", "pause", "resume", "stop", "start", "stop"]));
  expect(sent[0]).toEqual(["start", "Ship it."]);
});

it("is not offered where nothing can read", async () => {
  voice = { available: false, reading: false, paused: false };
  server();
  render(<ReadAloud text="Ship it." say={() => {}} />);
  await new Promise((done) => setTimeout(done, 20));
  expect(screen.queryByRole("button")).toBeNull();
});
