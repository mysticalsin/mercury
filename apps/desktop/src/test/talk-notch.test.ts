import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import { actions, called, change, open, signal, workspace } from "./mac.ts";

const state = (more: object = {}) =>
  window.dispatchEvent(
    new CustomEvent("talk-state", {
      detail: { live: true, muted: false, phase: "listening", heard: "", saying: "", level: 0, error: "", note: "", work: [], held: [], ...more },
    }),
  );
const strip = () => screen.queryByRole("region", { name: "Talking with Mercury" });
const press = async (name: string) => {
  actions.length = 0;
  fireEvent.click(screen.getByRole("button", { name }));
  await waitFor(() => expect(actions).toHaveLength(1));
  return actions[0];
};

beforeAll(async () => {
  await open("notch");
  await screen.findByRole("button", { name: "Agent activity" });
});
beforeEach(() => {
  actions.length = 0;
});

it("shows nothing until a conversation is going on", () => {
  expect(strip()).toBeNull();
});

it("captions what is heard and then what is said, with a light for loudness", () => {
  state({ heard: "what is due", level: 0.5 });
  expect(strip()).toHaveTextContent("Listening");
  expect(strip()).toHaveTextContent("what is due");
  expect((document.querySelector(".talk-light") as HTMLElement).style.transform).toBe("scale(1.5)");
  const end = screen.getByRole("button", { name: "End" });
  state({ phase: "speaking", saying: "Two things are due." });
  expect(strip()).toHaveTextContent("Two things are due.");
  state({ phase: "speaking", saying: "The report is one.", level: 0.2 });
  expect(strip()).toHaveTextContent("The report is one.");
  expect(screen.getByRole("button", { name: "Stop talking" })).toBeVisible();
  expect(end).not.toBeNull();
});

it("mutes with the button and with the keys, stops the voice and ends", async () => {
  state();
  expect(await press("Mute")).toEqual({ path: "talk/mute", body: { muted: true } });
  state({ muted: true, phase: "muted", error: "The microphone is in use." });
  expect(strip()).toHaveTextContent("The microphone is in use.");
  expect(await press("Unmute")).toEqual({ path: "talk/mute", body: { muted: false } });
  actions.length = 0;
  fireEvent.keyDown(document.body, { key: "M", metaKey: true, shiftKey: true });
  await waitFor(() => expect(actions).toEqual([{ path: "talk/mute", body: { muted: false } }]));
  state({ phase: "speaking", saying: "A long story." });
  expect((await press("Stop talking")).path).toBe("talk/quiet");
  expect((await press("End")).path).toBe("talk/end");
});

it("offers to send or dismiss what was not sent, and to stop a request", async () => {
  state({
    held: [{ id: 3, words: "mumble", why: "I am not sure I heard this right." }],
    work: [{ run: "r1", words: "Compare suppliers", status: "running" }],
  });
  expect(strip()).toHaveTextContent("Not sent mumble");
  expect(await press("Send")).toEqual({ path: "talk/held", body: { id: 3, send: true } });
  expect(await press("Dismiss")).toEqual({ path: "talk/held", body: { id: 3, send: false } });
  expect(await press("Stop: Compare suppliers")).toEqual({ path: "talk/cancel", body: { run: "r1" } });
  window.dispatchEvent(new CustomEvent("talk-state", { detail: { live: false } }));
  expect(strip()).toBeNull();
});

it("sends the person to the chat to dictate, since this window has no message box", async () => {
  const usual = globalThis.fetch;
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    if (url === "/api/talk/start") return Response.json({ detail: "No on-device model for this language." }, { status: 422 });
    if (url === "/api/voice/models") return Response.json([{ id: "tiny", status: "installed" }]);
    return usual(url, init);
  });
  const { talk } = await import("../shell/talk.js");
  await talk();
  expect(screen.queryByRole("button", { name: "Dictate instead" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Open the chat" }));
  await waitFor(() => expect(called("show_main")).toEqual([{ route: "agents/mercury" }]));
  vi.stubGlobal("fetch", usual);
});

it("keeps the state and the buttons but no words while details are hidden or the screen is mirrored", async () => {
  state({
    heard: "my secret words",
    held: [{ id: 3, words: "private mumble", why: "I am not sure I heard this right." }],
    work: [{ run: "r1", words: "Compare the merger", status: "running" }],
  });
  expect(strip()).toHaveTextContent("my secret words");
  const hidden = () => {
    expect(strip()).toHaveTextContent("Details are hidden");
    expect(strip()).toHaveTextContent("Listening");
    for (const words of ["my secret words", "private mumble", "Compare the merger"]) expect(strip()!.innerHTML).not.toContain(words);
    expect(screen.queryByRole("button", { name: "Send" })).toBeNull();
    for (const name of ["Mute", "End", "Dismiss", "Stop request 1"]) expect(screen.getByRole("button", { name })).toBeVisible();
  };
  await change(() => Object.assign(workspace.personal, { discreet: true }));
  await waitFor(hidden);
  await change(() => Object.assign(workspace.personal, { discreet: false }));
  await waitFor(() => expect(strip()).toHaveTextContent("my secret words"));
  signal({ type: "presenting", mirrored: true, fullScreen: false });
  await waitFor(hidden);
  signal({ type: "presenting", mirrored: false, fullScreen: false });
  await waitFor(() => expect(strip()).toHaveTextContent("Compare the merger"));
  window.dispatchEvent(new CustomEvent("talk-state", { detail: { live: false } }));
});
