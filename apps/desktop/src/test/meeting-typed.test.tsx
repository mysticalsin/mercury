import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { keep } from "../mercury/kept";
import { BeforeCall } from "../mercury/views/BeforeCall";
import { MeetingsView } from "../mercury/views/MeetingsView";

const note = (id: string, title: string, over: object = {}) => ({
  id, title, date: "2026-12-14", summary: "", attendees: [], decisions: [], actionItems: [], risks: [], questions: [],
  ontologyCandidates: [], templateSections: [], version: "v1", transcript: "", ...over,
});
const done = { text: "Book the follow-up", owner: "You", due: "friday", dueDay: "2026-12-18", done: true };
const two = [note("m1", "Glaze review", { actionItems: [done] }), note("m2", "Kiln status")];

let sent: { method: string; path: string; body: Record<string, unknown> | null }[];
beforeEach(() => {
  sent = [];
  localStorage.clear();
  for (const key of ["title", "transcript", "form", "agenda", "edit.m1", "edit.m2"]) keep(`meeting.${key}`, "");
  vi.stubGlobal("fetch", async (url: string, init: RequestInit = {}) => {
    const path = new URL(url, "http://127.0.0.1").pathname.replace("/api/", "");
    sent.push({ method: init.method ?? "GET", path, body: typeof init.body === "string" ? JSON.parse(init.body) : null });
    let body: object = { ok: true };
    if (path === "meetings/upcoming") body = { events: [], mac: false, problem: "", model: "" };
    if (path === "capture") body = { message: "Saved, and searchable.", refused: [] };
    return new Response(JSON.stringify(body), { status: 200 });
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (meetings: object[] = two, say = vi.fn()) =>
  render(<MeetingsView overview={{ meetings } as never} enterprise={null} onSetupSpeech={vi.fn()} onRefresh={vi.fn()} say={say} />);
const click = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));
const field = (label: string | RegExp) => screen.getByLabelText(label) as HTMLInputElement;
const add = (input: HTMLElement, name: string, text: string) => {
  const file = new File([text], name);
  file.text = async () => text;
  file.arrayBuffer = async () => new TextEncoder().encode(text).buffer as ArrayBuffer;
  fireEvent.change(input, { target: { files: [file] } });
};

it("adds a transcript file below the typed notes and never takes them away", async () => {
  const say = vi.fn();
  show([], say);
  const box = field("Transcript or live notes");
  fireEvent.change(box, { target: { value: "My own notes" } });
  const input = screen.getByLabelText(/Add transcript file/);
  add(input, "other.txt", "From the file\n");
  await waitFor(() => expect(box.value).toBe("My own notes\nFrom the file\n"));
  add(input, "empty.txt", "");
  await waitFor(() => expect(say).toHaveBeenCalledWith("empty.txt has no words in it"));
  add(input, "talk.vtt", "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHello\n");
  await waitFor(() => expect(say).toHaveBeenCalledWith(expect.stringContaining("caption file")));
  expect(box.value).toBe("My own notes\nFrom the file\n");
});

it("keeps typed text, the language and an open editor after a reload", async () => {
  show();
  click("Edit");
  fireEvent.change(field("Decisions, one per line"), { target: { value: "Fire on Monday" } });
  click(/Kiln status/);
  expect(screen.queryByRole("form", { name: "Edit meeting" })).toBeNull();
  click(/Glaze review/);
  expect(field("Decisions, one per line").value).toBe("Fire on Monday");
  keep("meeting.language", "en");
  keep("meeting.agenda", "Budget");
  keep("chat.draft", "not for later");
  vi.resetModules();
  const after = await import("../mercury/kept");
  expect(after.keptText("meeting.language")).toBe("en");
  expect(after.keptText("meeting.agenda")).toBe("Budget");
  expect(after.keptText("meeting.edit.m1")).toContain("Fire on Monday");
  expect(after.keptText("chat.draft")).toBe("");
});

it("throws the editor's text away on Cancel, and with a meeting that is locked or gone", () => {
  const view = show();
  click("Edit");
  fireEvent.change(field("Summary"), { target: { value: "Secret" } });
  click("Cancel");
  click("Edit");
  expect(field("Summary").value).toBe("");
  fireEvent.change(field("Summary"), { target: { value: "Secret" } });
  view.unmount();
  show([two[1]]);
  expect(JSON.stringify({ ...localStorage })).not.toContain("Secret");
});

it("shows a finished action as finished", () => {
  show();
  const card = screen.getByText("Book the follow-up").closest("li")!;
  expect(within(card).getByText("done")).toBeInTheDocument();
  expect(within(card).queryByRole("button", { name: /Confirm/ })).toBeNull();
});

it("brings the note into view when a meeting is chosen", async () => {
  const scrolled = vi.spyOn(Element.prototype, "scrollIntoView");
  show();
  click(/Kiln status/);
  await waitFor(() => expect(scrolled).toHaveBeenCalledWith({ block: "start" }));
});

it("closes the Lock form and says the rule", () => {
  show();
  click("Lock");
  expect(screen.getByText("At least 12 characters.")).toBeInTheDocument();
  fireEvent.keyDown(screen.getByLabelText("Passphrase"), { key: "Escape" });
  expect(screen.queryByRole("form", { name: "Lock this meeting" })).toBeNull();
  click("Lock");
  click("Cancel");
  expect(screen.queryByRole("form", { name: "Lock this meeting" })).toBeNull();
});

it("takes a calendar file where no Mac calendar is read", async () => {
  const say = vi.fn();
  render(<BeforeCall title="" people={[]} onTitle={vi.fn()} onPerson={vi.fn()} onMeeting={vi.fn()} say={say} />);
  add(await screen.findByLabelText("Add a calendar file"), "week.ics", "BEGIN:VCALENDAR");
  await waitFor(() => expect(say).toHaveBeenCalledWith("Saved, and searchable."));
  expect(sent.find((r) => r.path === "capture")?.body).toMatchObject({ name: "week.ics", contentBase64: btoa("BEGIN:VCALENDAR") });
  await waitFor(() => expect(sent.filter((r) => r.path === "meetings/upcoming")).toHaveLength(2));
});
