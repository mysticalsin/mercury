import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cover, keepOpen, openPoints } from "../mercury/agenda";
import type { MeetingRecord } from "../mercury/api/client";
import { keep, keptText } from "../mercury/kept";
import type { Host } from "../mercury/Section";
import { AfterCall, SharedLeft } from "../mercury/views/AfterCall";
import { BeforeCall } from "../mercury/views/BeforeCall";

const meeting = { id: "mtg-1", title: "Harbour works", attendees: ["Claire Dubois"] } as MeetingRecord;
let events: unknown[];
let model: string;
let fetched: string[];

beforeEach(() => {
  events = [];
  model = "";
  fetched = [];
  keep("meeting.agenda", "");
  vi.stubGlobal("fetch", async (url: string) => {
    fetched.push(url);
    const body = url.includes("/export?")
      ? { name: "note.md", data: btoa("# Harbour works") }
      : { events, mac: false, problem: "", model };
    return new Response(JSON.stringify(body), { status: 200 });
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const click = (name: string) => fireEvent.click(screen.getByRole("button", { name }));

function before(answer: object = { earlier: [], mine: [], theirs: [], decisions: [], notes: [] }) {
  const props = { onTitle: vi.fn(), onPerson: vi.fn(), onMeeting: vi.fn(), say: vi.fn() };
  const host = { meeting: vi.fn(async () => answer), go: vi.fn() } as unknown as Host;
  render(<BeforeCall title="Harbour works" people={[]} host={host} {...props} />);
  return { ...props, host };
}

describe("before a meeting", () => {
  it("works with an empty calendar, and links each line of the brief to its source", async () => {
    const line = { store: "meeting", source: "mtg-0", title: "Harbour works 2", text: "Dredge in May.", who: "" };
    const { onMeeting, host } = before({ earlier: [], mine: [], theirs: [], decisions: [line], notes: [{ id: "n1", title: "Claire" }] });
    expect(screen.queryByText("Coming up in your calendar")).not.toBeInTheDocument();
    click("Prepare the brief");
    await screen.findByRole("region", { name: "Brief" });
    expect(host.meeting).toHaveBeenCalledWith("brief", { title: "Harbour works", people: [] });
    click("Harbour works 2");
    expect(onMeeting).toHaveBeenCalledWith("mtg-0");
    click("Claire");
    expect(host.go).toHaveBeenCalledWith("notes/open:n1");
    // No model is chosen, so none is offered.
    expect(screen.queryByRole("button", { name: /^Word it with/ })).not.toBeInTheDocument();
  });

  it("says how many notes the brief left out, and why", async () => {
    const brief = { earlier: [], mine: [], theirs: [], decisions: [], notes: [] };
    before({ ...brief, leftOut: { closed: 1, locked: 2 } });
    click("Prepare the brief");
    await screen.findByText("Left out: 1 note closed to agents and 2 notes that are locked.");
    cleanup();
    before({ ...brief, leftOut: { closed: 0, locked: 0 } });
    click("Prepare the brief");
    await screen.findByRole("region", { name: "Brief" });
    expect(screen.queryByText(/Left out/)).not.toBeInTheDocument();
  });

  it("takes the title of an event, and an invited person only when added by hand", async () => {
    events = [{ title: "Tide talk", start: 0, allDay: false, invited: ["Omar Reef"], from: "Apple Calendar" }];
    const { onTitle, onPerson } = before();
    fireEvent.click(await screen.findByRole("button", { name: "Prepare for Tide talk" }));
    expect(onTitle).toHaveBeenCalledWith("Tide talk");
    expect(onPerson).not.toHaveBeenCalled();
    click("Add Omar Reef");
    expect(onPerson).toHaveBeenCalledWith("Omar Reef");
  });

  it("keeps the agenda, and what is not ticked stays open", () => {
    before();
    fireEvent.change(screen.getByLabelText("Agenda, one point per line"), { target: { value: "Budget\nDates" } });
    fireEvent.click(screen.getByRole("checkbox", { name: "Budget" }));
    expect(keptText("meeting.agenda")).toBe("[x] Budget\nDates");
    expect(openPoints(keptText("meeting.agenda"))).toEqual(["Dates"]);
    expect(cover("[x] Budget", 0, false)).toBe("Budget");
  });

  it("marks what stays open on a typed meeting as such", async () => {
    const sent: unknown[] = [];
    vi.stubGlobal("fetch", async (_url: string, init: RequestInit) => {
      sent.push(JSON.parse(init.body as string));
      return new Response(JSON.stringify({ meeting }), { status: 200 });
    });
    await keepOpen({ ...meeting, version: "1" }, "[x] Budget\nDates");
    expect(sent).toEqual([{ stillOpen: ["Dates"], version: "1" }]);
  });
});

describe("after a meeting", () => {
  function after() {
    const meetingAsk = vi.fn(async (op: string) => {
      if (op === "followup") return { agent: "a1", thread: "t1" };
      if (op === "preview") return { title: "Harbour works, 2026-12-01", text: "## Decisions\n\n- Dredge in May." };
      if (op === "people") return { people: [{ name: "Claire Dubois", page: null, offered: [{ id: "r1", name: "Claire Dubois" }] }] };
      return { shared: [] };
    });
    const host = { meeting: meetingAsk, openThread: vi.fn() } as unknown as Host;
    const say = vi.fn();
    render(<AfterCall meeting={meeting} host={host} say={say} />);
    return { asked: meetingAsk, host, say };
  }

  it("drafts a mail card and opens its chat, and sends nothing itself", async () => {
    const { asked, host, say } = after();
    expect(screen.getByRole("button", { name: "Draft the follow-up" })).toBeDisabled();
    fireEvent.change(screen.getByLabelText("Send the follow-up to"), { target: { value: "claire@acme.example, bo@acme.example" } });
    click("Draft the follow-up");
    await waitFor(() => expect(host.openThread).toHaveBeenCalledWith("a1", "t1"));
    expect(asked).toHaveBeenCalledWith("followup", { id: "mtg-1", to: ["claire@acme.example", "bo@acme.example"] });
    expect(say).toHaveBeenCalledWith(expect.stringContaining("Nothing is sent"));
  });

  it("shows the words before they are shared, without the transcript unless it is ticked", async () => {
    const { asked } = after();
    click("Share to the company Brain");
    expect(screen.getByRole("checkbox", { name: "Transcript" })).not.toBeChecked();
    expect(screen.queryByRole("button", { name: "Share these words for review" })).not.toBeInTheDocument();
    click("Show what would be shared");
    // The title goes to the company Brain too, so it is among the words shown.
    expect(await screen.findByLabelText("What will be shared")).toHaveTextContent("Harbour works, 2026-12-01");
    expect(asked).not.toHaveBeenCalledWith("share", expect.anything());
    click("Share these words for review");
    await waitFor(() =>
      expect(asked).toHaveBeenCalledWith("share", { id: "mtg-1", parts: ["summary", "decisions", "actions"], seen: "Harbour works, 2026-12-01\n\n## Decisions\n\n- Dredge in May." }),
    );
  });

  it("looks again after a refusal, a cancel or a change of the meeting", async () => {
    const meetingAsk = vi.fn(async (op: string) => {
      if (op === "preview") return { title: "Harbour works", text: "Dredge in May." };
      if (op === "share") throw new Error("The meeting changed since you looked. Look again, then share.");
      return { shared: [] };
    });
    const host = { meeting: meetingAsk } as unknown as Host;
    const say = vi.fn();
    const view = render(<AfterCall meeting={{ ...meeting, version: "1" }} host={host} say={say} />);
    const look = async () => {
      click("Show what would be shared");
      await screen.findByRole("button", { name: "Share these words for review" });
    };
    const againOffered = () => expect(screen.getByRole("button", { name: "Show what would be shared" })).toBeInTheDocument();
    click("Share to the company Brain");
    await look();
    click("Share these words for review");
    await waitFor(() => expect(say).toHaveBeenCalledWith(expect.stringContaining("Look again")));
    await waitFor(againOffered);
    await look();
    click("Cancel");
    click("Share to the company Brain");
    againOffered();
    await look();
    view.rerender(<AfterCall meeting={{ ...meeting, version: "2" }} host={host} say={say} />);
    againOffered();
  });

  it("still offers to take back what was shared of a meeting that is gone", async () => {
    const left = [{ source: "s1", title: "Redundancy plan", state: "pending", at: 0 }];
    const meetingAsk = vi.fn(async (op: string) => ({ shared: op === "shared" ? left.splice(0) : [] }));
    render(<SharedLeft host={{ meeting: meetingAsk } as unknown as Host} say={vi.fn()} />);
    await screen.findByText("Redundancy plan");
    expect(screen.getByText("Shared from meetings you deleted or locked")).toBeInTheDocument();
    expect(meetingAsk).toHaveBeenCalledWith("shared", {});
    click("Take back");
    click("Take back for good");
    await waitFor(() => expect(meetingAsk).toHaveBeenCalledWith("unshare", { source: "s1" }));
    await waitFor(() => expect(screen.queryByText("Redundancy plan")).not.toBeInTheDocument());
  });

  it("links a person to their page only on a press, and copies without the transcript", async () => {
    const copied = vi.fn(async () => {});
    vi.stubGlobal("navigator", { clipboard: { writeText: copied } });
    const { asked } = after();
    click("Link people to their pages");
    const link = await screen.findByRole("button", { name: "Link to Claire Dubois" });
    expect(asked).not.toHaveBeenCalledWith("link", expect.anything());
    fireEvent.click(link);
    await waitFor(() => expect(asked).toHaveBeenCalledWith("link", { id: "mtg-1", name: "Claire Dubois", page: "r1" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Copy as Markdown" })).toBeEnabled());
    click("Copy as Markdown");
    await waitFor(() => expect(copied).toHaveBeenCalledWith("# Harbour works"));
    expect(fetched.at(-1)).toBe("/api/meetings/mtg-1/export?format=md&transcript=false");
  });
});
