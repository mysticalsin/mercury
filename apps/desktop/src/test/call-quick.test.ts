import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import { actions, called, change, open, signal, workspace } from "./mac.ts";

const panel = () => screen.queryByRole("region", { name: "Help during this call" });
const box = () => screen.getByRole("textbox", { name: "Ask your notes about this call" });
const press = (name: string) => fireEvent.click(within(panel()!).getByRole("button", { name }));
const sent: { path: string; body: unknown }[] = [];
let lines: object[] = [];
let checked: object = {};

beforeAll(async () => {
  await open("ask");
  await screen.findByRole("region", { name: "Ask Mercury" });
  const usual = globalThis.fetch;
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    if (!url.startsWith("/api/call/")) return usual(url, init);
    sent.push({ path: url.slice(5), body: init?.body ? JSON.parse(String(init.body)) : null });
    if (url === "/api/call/ask") return new Response(lines.map((line) => JSON.stringify(line) + "\n").join(""));
    if (url === "/api/call/check") return Response.json(checked);
    return Response.json({ said: [{ who: "Others", text: "Is the price fixed?" }] });
  });
});
beforeEach(() => {
  sent.length = 0;
  actions.length = 0;
});

it("shows nothing about a call while none is recorded", () => {
  expect(panel()).toBeNull();
});

it("takes the keyboard when the key is pressed in a call, and does not start talking aloud", async () => {
  Object.assign(workspace.personal, { talkStart: "Listening" });
  await change(() => {});
  signal({ type: "recording", on: true, paused: false, seconds: 5 });
  await waitFor(() => expect(panel()).not.toBeNull());
  signal({ type: "asked", key: true });
  await waitFor(() => expect(box()).toHaveFocus());
  expect(actions.map((action) => action.path)).not.toContain("talk/start");
  expect(called("record")).toEqual([]);
});

it("streams the answer and names the notes it comes from", async () => {
  lines = [
    { kind: "sources", question: "What does Atlas cost?", sources: [{ index: 1, title: "Atlas pricing", passage: "12 euro" }] },
    { kind: "text", text: "It is " },
    { kind: "end", text: "It is 12 euro [1].", note: "" },
  ];
  fireEvent.input(box(), { target: { value: "What does Atlas cost?" } });
  fireEvent.submit(box().closest("form") as HTMLElement);
  await waitFor(() => expect(panel()).toHaveTextContent("It is 12 euro [1]."));
  expect(panel()).toHaveTextContent("Atlas pricing");
  expect(sent[0]).toEqual({ path: "call/ask", body: { question: "What does Atlas cost?" } });
  press("Answer what I just asked");
  await waitFor(() => expect(sent.at(-1)).toEqual({ path: "call/ask", body: { question: "" } }));
});

it("shows what was just said, and a verdict with its source or none", async () => {
  press("What was just said");
  await waitFor(() => expect(panel()).toHaveTextContent("Others: Is the price fixed?"));
  checked = { statement: "It costs 30.", verdict: "differs", why: "", quote: "costs 12 euro", source: { title: "Atlas pricing" }, sources: [] };
  press("Check this");
  await waitFor(() => expect(panel()).toHaveTextContent("This does not fit what you know."));
  expect(panel()).toHaveTextContent("Atlas pricing: “costs 12 euro”");
  checked = { statement: "Zebras.", verdict: "unknown", why: "Nothing in your notes or the Brain speaks about this.", sources: [] };
  press("Check this");
  await waitFor(() => expect(panel()).toHaveTextContent("Cannot tell. Nothing in your notes"));
});

it("draws no words of the call while details are hidden", async () => {
  await change(() => Object.assign(workspace.personal, { discreet: true }));
  await waitFor(() => expect(panel()).toHaveTextContent("Details are hidden."));
  expect(panel()).not.toHaveTextContent("Zebras");
  await change(() => Object.assign(workspace.personal, { discreet: false }));
});

it("never starts talking on the key during a recording, also when the words are hidden", async () => {
  const pressed = async () => {
    actions.length = 0;
    signal({ type: "asked", key: true });
    await new Promise((done) => setTimeout(done, 30));
    expect(actions.map((action) => action.path)).not.toContain("talk/start");
  };
  await change(() => Object.assign(workspace.personal, { discreet: true }));
  await waitFor(() => expect(panel()).toHaveTextContent("Details are hidden."));
  await pressed();
  await change(() => Object.assign(workspace.personal, { discreet: false }));
  signal({ type: "presenting", mirrored: true, fullScreen: false });
  await waitFor(() => expect(panel()).toHaveTextContent("Details are hidden."));
  await pressed();
  signal({ type: "presenting", mirrored: false, fullScreen: false });
});

it("says whose words are checked when nothing is typed", async () => {
  await change(() => Object.assign(workspace.personal, { discreet: false }));
  signal({ type: "recording", on: true, paused: false, seconds: 6 });
  await waitFor(() => expect(box()).toBeInTheDocument());
  expect(within(panel()!).getByRole("button", { name: "Check this" })).toHaveAttribute(
    "title",
    "Checks what you typed, or else what the others said last, or what you said if they said nothing",
  );
  signal({ type: "recording", on: false, paused: false, seconds: 0 });
  await waitFor(() => expect(panel()).toBeNull());
});
