import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { Host } from "../mercury/Section";
import { MeetingsView } from "../mercury/views/MeetingsView";

const meeting = {
  id: "m1", date: "2026-12-14", title: "Glaze review", summary: "", attendees: [], decisions: [], actionItems: [], risks: [], questions: [],
  ontologyCandidates: [], templateSections: [], version: "v1", transcript: "[00:00] You: Good morning.\n[01:05] Others: Order the clay.",
};

// Only the Mac app can be connected to a company.
let macApp = false;
vi.mock("../native", async (original) => ({ ...(await original<object>()), can: (ability: string) => macApp && ability === "companies" }));

let sent: { method: string; path: string; query: string; body: unknown }[];
beforeEach(() => {
  sent = [];
  vi.stubGlobal("URL", Object.assign(URL, { createObjectURL: () => "blob:sound", revokeObjectURL() {} }));
  vi.stubGlobal("Audio", class { onended = null; play = async () => {}; pause() {} });
  vi.stubGlobal("fetch", async (url: string, init: RequestInit = {}) => {
    const at = new URL(url, "http://127.0.0.1");
    const path = at.pathname.replace("/api/", "");
    const method = init.method ?? "GET";
    sent.push({ method, path, query: at.search, body: typeof init.body === "string" ? JSON.parse(init.body) : null });
    let body: object = { ok: true };
    if (path === "meetings") body = { meetings: [meeting], locked: [{ id: "m9", lockedAt: "2026-12-01T10:00:00Z" }] };
    if (path === "meetings/keep") body = { soundDays: 0, transcriptDays: 0 };
    const limit = sent.at(-1)!.body as { transcriptDays?: number; confirmed?: boolean } | null;
    if (path === "meetings/keep" && method === "PUT" && limit?.transcriptDays && !limit.confirmed) body = { removes: 2 };
    if (path === "meetings/m1/places")
      body = { transcript: true, sound: { seconds: 600, until: 1 }, tasks: [{ id: "t", title: "Order the clay" }], sentTo: "Operations" };
    if (path === "company") body = { companies: [{ name: "Harbour Works" }] };
    if (path === "company/sent")
      body = { items: [{ kind: "meeting", id: "m1", name: "Harbour Works" }, { kind: "note", id: "m1", name: "Another Company" }, { kind: "meeting", id: "m2", name: "A Third" }] };
    if (path.endsWith("/minutes")) body = { draft: null, templates: ["General"], template: "General", model: "a", leaves: false, unavailable: "", busy: false };
    return new Response(JSON.stringify(body), { status: 200 });
  });
});
afterEach(() => {
  cleanup();
  macApp = false;
  vi.unstubAllGlobals();
});

const show = () =>
  render(<MeetingsView overview={{ meetings: [meeting] } as never} enterprise={null} onSetupSpeech={vi.fn()} onRefresh={vi.fn()} say={vi.fn()} />);
const posted = (path: string) => sent.find((r) => r.method !== "GET" && r.path === path);
const click = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));
const type = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });

it("lists every place before deleting and does only what is ticked", async () => {
  show();
  click("Delete meeting");
  await screen.findByText("This meeting is in these places");
  expect(screen.getByText(/also sent to Operations/)).toBeInTheDocument();
  expect(screen.getByRole("checkbox", { name: /kept sound, 10 minutes/ })).toBeDisabled();
  // With the note it only goes to the trash, so no box says it is deleted for good.
  expect(screen.queryByRole("checkbox", { name: /Only the transcript/ })).toBeNull();
  expect(posted("meetings/m1/delete")).toBeUndefined();
  fireEvent.click(screen.getByRole("checkbox", { name: /The note/ }));
  fireEvent.click(screen.getByRole("checkbox", { name: /kept sound/ }));
  fireEvent.click(screen.getByRole("checkbox", { name: /1 task made from it: Order the clay/ }));
  click("Delete what is ticked");
  await waitFor(() => expect(posted("meetings/m1/delete")?.body).toEqual({ note: false, transcript: false, sound: false, tasks: true }));
});

it("names the company Brain and the companies it went to, and takes a shared part back from there", async () => {
  macApp = true;
  const inBrain = [{ source: "s1", title: "Glaze review, decisions", state: "approved", at: 0 }];
  const ask = vi.fn(async (op: string) => {
    if (op === "unshare") inBrain.pop();
    return { shared: op === "shared" ? [...inBrain] : [] };
  });
  render(<MeetingsView overview={{ meetings: [meeting] } as never} enterprise={null} onSetupSpeech={vi.fn()} onRefresh={vi.fn()} say={vi.fn()} host={{ meeting: ask } as unknown as Host} />);
  click("Delete meeting");
  const places = await screen.findByRole("form", { name: "Delete meeting" });
  await waitFor(() => expect(places).toHaveTextContent("Glaze review, decisions"));
  expect(places).toHaveTextContent("also sent to Harbour Works.");
  expect(places).not.toHaveTextContent(/Another Company|A Third/);
  const back = () => within(places).getByRole("button", { name: /^Take back/ });
  fireEvent.click(back());
  expect(ask).not.toHaveBeenCalledWith("unshare", expect.anything());
  fireEvent.click(back());
  await waitFor(() => expect(ask).toHaveBeenCalledWith("unshare", { source: "s1" }));
  // Taking back is not deleting: the window stays, and nothing was deleted.
  await waitFor(() => expect(places).not.toHaveTextContent("Glaze review, decisions"));
  expect(posted("meetings/m1/delete")).toBeUndefined();
});

it("locks a meeting with a passphrase and unlocks one that shows nothing but that it is there", async () => {
  show();
  click("Lock");
  type("Passphrase", "too short");
  expect(screen.getByRole("button", { name: "Lock meeting" })).toBeDisabled();
  type("Passphrase", "four grey herons");
  // A new passphrase is typed twice, so that a slip cannot lose the meeting.
  type("Type it again", "four grey heron");
  expect(screen.getByRole("button", { name: "Lock meeting" })).toBeDisabled();
  type("Type it again", "four grey herons");
  click("Lock meeting");
  await waitFor(() => expect(posted("meetings/m1/lock")?.body).toEqual({ passphrase: "four grey herons" }));
  await screen.findByText("Locked meeting");
  click("Open");
  const unlock = screen.getByRole("form", { name: "Unlock this meeting" });
  fireEvent.change(unlock.querySelector("input")!, { target: { value: "four grey herons" } });
  fireEvent.submit(unlock);
  await waitFor(() => expect(posted("meetings/m9/unlock")?.body).toEqual({ passphrase: "four grey herons" }));
});

it("saves how long things are kept", async () => {
  show();
  await screen.findByText("How long to keep");
  type("Days to keep the sound (0 deletes it once the note is made)", "7");
  click("Save");
  await waitFor(() => expect(posted("meetings/keep")?.body).toEqual({ soundDays: 7, transcriptDays: 0, confirmed: false }));
});

it("says how many transcripts a limit removes and asks before saving it", async () => {
  show();
  await screen.findByText("How long to keep");
  type("Days to keep a transcript (0 keeps it)", "30");
  click("Save");
  await screen.findByText(/removes the transcript of 2 meetings now/);
  click("Save and remove");
  await waitFor(() => expect(sent.at(-1)?.body).toEqual({ soundDays: 0, transcriptDays: 30, confirmed: true }));
});

it("plays from the line that is pressed, asking only for that stretch", async () => {
  show();
  fireEvent.click(await screen.findByRole("button", { name: "[01:05] Others: Order the clay." }));
  await waitFor(() => expect(sent.find((r) => r.path === "meetings/m1/sound")?.query).toBe("?from=65&seconds=30"));
  expect(screen.getByRole("button", { name: "Stop playing" })).toBeInTheDocument();
});
