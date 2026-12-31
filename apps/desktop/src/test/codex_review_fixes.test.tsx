import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { NoteItem, VaultOverview } from "../mercury/api/client";
import { DropOrb } from "../mercury/components/DropOrb";
import { RecallView } from "../mercury/views/RecallView";
import { TemporaryShares } from "../mercury/views/TemporaryShares";
import { TodayView } from "../mercury/views/TodayView";
import { keep } from "../mercury/kept";
import { WritingStyleView } from "../mercury/views/WritingStyleView";
import { MindHomeView } from "../mercury/views/MindHomeView";

const OVERVIEW = {
  workspace_path: "/tmp/mercury-test",
  device_name: "Test Mac",
  manifest: { id: "ws-1", name: "Mercury", format_version: 1, created: "", updated: "", department: null, enabled_plugins: [] },
  notes: [],
  tasks: [],
  meetings: [],
  skills: [],
  insights: { insights: [], generated_at: "" },
  graph: { nodes: [], edges: [] },
} as unknown as VaultOverview;

/** jsdom's File has no working text(); read it the way the browser does. */
function textFile(content: string, name: string, type: string): File {
  const file = new File([content], name, { type });
  Object.defineProperty(file, "text", { value: async () => content });
  return file;
}

function okJson(data: unknown): Response {
  return new Response(JSON.stringify(data), { status: 200, headers: { "content-type": "application/json" } });
}


function makeNotes(count: number, lockedCount = 0): NoteItem[] {
  const out: NoteItem[] = [];
  for (let i = 1; i <= count; i++) {
    out.push({
      id: `n-${i}`,
      title: `Unlocked Note ${i}`,
      path: `Notes/note-${i}.md`,
      folder: i > 24 ? "Archive" : "Notes",
      body: `Body of note ${i}`,
      tags: [],
      updated: new Date(Date.now() - i * 60_000).toISOString(),
      created: new Date(Date.now() - i * 60_000).toISOString(),
      locked: false,
      outgoing_links: [],
    } as unknown as NoteItem);
  }
  for (let i = 1; i <= lockedCount; i++) {
    out.push({
      id: `locked-${i}`,
      title: `Secret Locked ${i}`,
      path: `Notes/locked-${i}.md`,
      folder: "Private",
      body: "",
      tags: [],
      updated: new Date().toISOString(),
      created: new Date().toISOString(),
      locked: true,
      outgoing_links: [],
    } as unknown as NoteItem);
  }
  return out;
}

describe("Codex review fixes for the restored Field Guide", () => {
  beforeEach(() => {
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
    for (const key of ["style.draft", "style.result", "today.capture", "recall.query", "share.client"]) keep(key, "");
  });
  afterEach(() => {
    vi.restoreAllMocks();
    vi.useRealTimers();
  });

  it("Drop Orb Ask receives the text of the staged file", async () => {
    const onAskMind = vi.fn();
    render(<DropOrb onRefresh={vi.fn()} onAskMind={onAskMind} onOpenNote={vi.fn()} say={vi.fn()} />);
    fireEvent.click(screen.getByTestId("lb-drop-orb-btn"));
    const file = textFile("Quarterly plan: hire two engineers.", "plan.md", "text/markdown");
    fireEvent.change(screen.getByTestId("lb-drop-orb-file-input"), { target: { files: [file] } });
    fireEvent.click(screen.getByRole("radio", { name: /Ask Mercury/i }));
    fireEvent.click(screen.getByTestId("lb-drop-orb-confirm"));
    await waitFor(() => expect(onAskMind).toHaveBeenCalled());
    expect(onAskMind.mock.calls[0][0]).toContain("plan.md");
    expect(onAskMind.mock.calls[0][0]).toContain("Quarterly plan: hire two engineers.");
    expect(onAskMind.mock.calls[0][0]).toContain("Attached file contents:");
  });

  it("Drop Orb Ask keeps a file it cannot read staged and says why", async () => {
    const onAskMind = vi.fn();
    render(<DropOrb onRefresh={vi.fn()} onAskMind={onAskMind} onOpenNote={vi.fn()} say={vi.fn()} />);
    fireEvent.click(screen.getByTestId("lb-drop-orb-btn"));
    const file = new File([new Uint8Array([0x89, 0x50, 0x4e, 0x47])], "photo.png", { type: "image/png" });
    fireEvent.change(screen.getByTestId("lb-drop-orb-file-input"), { target: { files: [file] } });
    fireEvent.click(screen.getByRole("radio", { name: /Ask Mercury/i }));
    fireEvent.click(screen.getByTestId("lb-drop-orb-confirm"));
    expect(await screen.findByTestId("lb-drop-orb-error")).toHaveTextContent("not a text file");
    expect(onAskMind).not.toHaveBeenCalled();
    expect(screen.getByTestId("lb-drop-orb-review")).toBeInTheDocument();
  });

  it("Today refuses a text file over 50,000 characters instead of saving part of it", async () => {
    const fetchMock = vi.spyOn(globalThis, "fetch").mockImplementation(async () => okJson({ ok: true, note: {} }));
    const say = vi.fn();
    render(<TodayView overview={OVERVIEW} motionMode="reduced" onOpenNote={vi.fn()} onNavigate={vi.fn()} onAskMind={vi.fn()} onRefresh={vi.fn()} say={say} />);
    const big = textFile("a".repeat(50_001), "long.md", "text/markdown");
    const orb = screen.getByLabelText("Open Mercury Brain or drop files to capture");
    await act(async () => {
      fireEvent.drop(orb, { dataTransfer: { files: [big] } });
    });
    await waitFor(() => expect(say).toHaveBeenCalledWith(expect.stringContaining("nothing was saved")));
    expect(fetchMock.mock.calls.filter(([url, init]) => String(url) === "/api/notes" && init?.method === "POST")).toHaveLength(0);
  });

  it("Today lists note checkboxes, meeting actions and to-dos from the unified task source", async () => {
    vi.spyOn(globalThis, "fetch").mockImplementation(async () => okJson({ ok: true }));
    const host = {
      tasks: vi.fn(async () => [
        { key: "note:1", from: "note", title: "Send the invoice", done: false, status: "todo", due: "", owner: "", source: "n1", sourceTitle: "", version: "v1" },
        { key: "meeting:1", from: "meeting", title: "Book the room", done: false, status: "todo", due: "", owner: "", source: "m1", sourceTitle: "", version: "v1" },
        { key: "todo:1", from: "todo", title: "Already done", done: true, status: "done", due: "", owner: "", source: "t1", sourceTitle: "", version: "v1" },
      ]),
      setTask: vi.fn(async () => ({})),
    };
    render(<TodayView overview={OVERVIEW} motionMode="reduced" onOpenNote={vi.fn()} onNavigate={vi.fn()} onAskMind={vi.fn()} onRefresh={vi.fn()} say={vi.fn()} host={host as never} />);
    expect(await screen.findByText("Send the invoice")).toBeInTheDocument();
    expect(screen.getByText("Book the room")).toBeInTheDocument();
    expect(screen.queryByText("Already done")).not.toBeInTheDocument();
    expect(screen.queryByText(/All caught up/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByText("Send the invoice"));
    await waitFor(() => expect(host.setTask).toHaveBeenCalledWith(expect.objectContaining({ key: "note:1", status: "done" })));
  });

  it("Today does not tick off a fixed promise", async () => {
    const fetchMock = vi.spyOn(globalThis, "fetch").mockImplementation(async () => okJson({ ok: true }));
    const host = {
      tasks: vi.fn(async () => [
        { key: "promise:1", from: "promise", title: "Call Ana back", done: false, status: "todo", due: "", owner: "", source: "p1", sourceTitle: "", version: "v1", fixed: true },
      ]),
      setTask: vi.fn(async () => ({})),
    };
    render(<TodayView overview={OVERVIEW} motionMode="reduced" onOpenNote={vi.fn()} onNavigate={vi.fn()} onAskMind={vi.fn()} onRefresh={vi.fn()} say={vi.fn()} host={host as never} />);
    const row = (await screen.findByText("Call Ana back")).closest("button");
    expect(row).toBeDisabled();
    fireEvent.click(row!);
    await act(async () => {});
    expect(host.setTask).not.toHaveBeenCalled();
    expect(fetchMock.mock.calls.filter(([, init]) => init?.method === "PATCH")).toHaveLength(0);
  });

  it("Recall opens a Brain knowledge hit through the knowledge opener", async () => {
    vi.spyOn(globalThis, "fetch").mockImplementation(async (input) => {
      if (String(input).startsWith("/api/search")) {
        return okJson({ results: [{ kind: "knowledge", id: "k-42", title: "Refund policy", snippet: "Refunds within 30 days", score: 1 }], elapsedMs: 1 });
      }
      return okJson({ ok: true });
    });
    render(<RecallView overview={OVERVIEW} onOpenNote={vi.fn()} onAskMind={vi.fn()} go={vi.fn()} />);
    fireEvent.change(screen.getByLabelText("Search Recall"), { target: { value: "refund" } });
    const row = (await screen.findByText("Refund policy")).closest("button");
    expect(row).toHaveAttribute("data-cmd", "knowledge");
    expect(row).toHaveAttribute("data-key", "k-42");
  });

  it("Temporary shares refresh while the page stays open and expire by the clock", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const start = Date.now();
    let reads = 0;
    const grant = () => ({
      id: "shr_1",
      clientName: "Cursor",
      noteIds: ["n1"],
      noteTitles: ["Launch"],
      createdAt: new Date(start).toISOString(),
      expiresAt: new Date(start + 5 * 60_000).toISOString(),
      remainingSeconds: 300,
      active: true,
      revoked: false,
      readCount: reads,
      lastReadAt: null,
      audit: [],
    });
    vi.spyOn(globalThis, "fetch").mockImplementation(async () => okJson({ ok: true, grants: [grant()] }));
    render(<TemporaryShares notes={[]} say={vi.fn()} />);
    expect(await screen.findByText("Active · 5m left")).toBeInTheDocument();
    reads = 2;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(11_000);
    });
    expect(await screen.findByText("2 reads")).toBeInTheDocument();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(5 * 60_000);
    });
    expect(await screen.findByText("Expired")).toBeInTheDocument();
  });

  it("TemporaryShares lets users reach notes beyond the first 24 via filter and Show all while excluding locked notes", async () => {
    vi.spyOn(globalThis, "fetch").mockImplementation(async () => okJson({ ok: true, grants: [] }));
    const notes = makeNotes(30, 2);
    render(<TemporaryShares notes={notes} say={vi.fn()} />);
    expect(screen.queryByText("Unlocked Note 28")).not.toBeInTheDocument();
    expect(screen.queryByText("Secret Locked 1")).not.toBeInTheDocument();

    // Filter finds note 28 directly and still hides locked notes
    fireEvent.change(screen.getByTestId("lb-share-note-filter"), { target: { value: "Note 28" } });
    expect(await screen.findByText("Unlocked Note 28")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("lb-share-note-n-28"));
    expect(screen.getByText(/1 \/ 8 selected/)).toBeInTheDocument();

    fireEvent.change(screen.getByTestId("lb-share-note-filter"), { target: { value: "Secret Locked" } });
    expect(screen.queryByText("Secret Locked 1")).not.toBeInTheDocument();

    // Clear filter and use Show all to reach note 30
    fireEvent.change(screen.getByTestId("lb-share-note-filter"), { target: { value: "" } });
    fireEvent.click(screen.getByTestId("lb-share-show-all"));
    expect(await screen.findByText("Unlocked Note 30")).toBeInTheDocument();
    expect(screen.queryByText("Secret Locked 1")).not.toBeInTheDocument();
  });

  it("WritingStyleView lets users reach sample notes beyond the first 24 via filter and Show all while excluding locked notes", async () => {
    vi.spyOn(globalThis, "fetch").mockImplementation(async () =>
      okJson({
        ok: true,
        profile: {
          sampleCount: 12,
          maxSamples: 12,
          tone: "direct",
          avgWordsPerSentence: 11,
          avgSentencesPerParagraph: 2,
          usesBullets: true,
          usesHeadings: false,
          usesContractions: true,
          usesFirstPerson: true,
          signatureWords: [],
          guidance: [],
          sourceIds: [],
        },
      }),
    );
    const notes = makeNotes(30, 2);
    const overview = { ...OVERVIEW, notes } as unknown as VaultOverview;
    render(<WritingStyleView overview={overview} onOpenNote={vi.fn()} onRefresh={vi.fn()} say={vi.fn()} />);
    expect(await screen.findByTestId("lb-style-tone")).toBeInTheDocument();
    expect(screen.queryByText("Unlocked Note 28")).not.toBeInTheDocument();
    expect(screen.queryByText("Secret Locked 1")).not.toBeInTheDocument();

    fireEvent.change(screen.getByTestId("lb-style-note-filter"), { target: { value: "Note 28" } });
    expect(await screen.findByText("Unlocked Note 28")).toBeInTheDocument();

    fireEvent.change(screen.getByTestId("lb-style-note-filter"), { target: { value: "" } });
    fireEvent.click(screen.getByTestId("lb-style-show-all"));
    expect(await screen.findByText("Unlocked Note 30")).toBeInTheDocument();
    expect(screen.queryByText("Secret Locked 1")).not.toBeInTheDocument();
  });

  it("RecallView lets users expand beyond 24 memories and surfaces search failures", async () => {
    vi.spyOn(globalThis, "fetch").mockImplementation(async (input) => {
      if (String(input).startsWith("/api/search")) {
        return new Response(JSON.stringify({ error: "Index busy" }), { status: 503, headers: { "content-type": "application/json" } });
      }
      return okJson({ ok: true });
    });
    const notes = makeNotes(30, 1);
    const overview = { ...OVERVIEW, notes } as unknown as VaultOverview;
    render(<RecallView overview={overview} onOpenNote={vi.fn()} onAskMind={vi.fn()} go={vi.fn()} />);
    expect(screen.queryByText("Unlocked Note 30")).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId("lb-recall-show-all"));
    expect(await screen.findByText("Unlocked Note 30")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Search Recall"), { target: { value: "busy" } });
    expect(await screen.findByTestId("lb-recall-error")).toHaveTextContent(/Search failed/i);
  });

  it("Today reports failed file saves and distinguishes partial success without counting failures", async () => {
    const fetchMock = vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
      if (String(input) === "/api/notes" && init?.method === "POST") {
        const body = JSON.parse(String(init.body));
        if (body.title === "broken") {
          return new Response(JSON.stringify({ error: "Disk full" }), { status: 500, headers: { "content-type": "application/json" } });
        }
        return okJson({ ok: true, note: {} });
      }
      return okJson({ ok: true });
    });
    const say = vi.fn();
    const onRefresh = vi.fn();
    render(<TodayView overview={OVERVIEW} motionMode="reduced" onOpenNote={vi.fn()} onNavigate={vi.fn()} onAskMind={vi.fn()} onRefresh={onRefresh} say={say} />);
    const orb = screen.getByLabelText("Open Mercury Brain or drop files to capture");

    // Single failed file: error surfaced, nothing counted, onRefresh not called
    const broken = textFile("hello", "broken.md", "text/markdown");
    await act(async () => {
      fireEvent.drop(orb, { dataTransfer: { files: [broken] } });
    });
    await waitFor(() => expect(say).toHaveBeenCalledWith(expect.stringContaining("broken.md")));
    expect(say.mock.calls[0][0]).toContain("Disk full");
    expect(onRefresh).not.toHaveBeenCalled();

    // Mixed batch: 1 succeeds, 1 fails
    say.mockClear();
    const good = textFile("good text", "good.md", "text/markdown");
    await act(async () => {
      fireEvent.drop(orb, { dataTransfer: { files: [good, broken] } });
    });
    await waitFor(() => expect(say).toHaveBeenCalledWith(expect.stringContaining("Captured 1 file")));
    expect(say.mock.calls[0][0]).toContain("broken.md");
    expect(say.mock.calls[0][0]).toContain("Disk full");
    expect(onRefresh).toHaveBeenCalledTimes(1);
    expect(fetchMock).toHaveBeenCalled();
  });

  it("Writing style keeps an unsaved draft and its adapted result across a tab change", async () => {
    keep("style.draft", "");
    keep("style.result", "");
    vi.spyOn(globalThis, "fetch").mockImplementation(async (input) => {
      if (String(input).includes("/api/style/adapt")) {
        return okJson({ ok: true, profile: { sampleCount: 1, maxSamples: 12, tone: "direct", avgWordsPerSentence: 10, avgSentencesPerParagraph: 2, usesBullets: false, usesHeadings: false, usesContractions: false, usesFirstPerson: false, signatureWords: [], guidance: [], sourceIds: [] }, result: { original: "Ship it", adapted: "Ship it now.", changes: ["Added now."], sampleCount: 1, tone: "direct" } });
      }
      return okJson({ ok: true, profile: { sampleCount: 1, maxSamples: 12, tone: "direct", avgWordsPerSentence: 10, avgSentencesPerParagraph: 2, usesBullets: false, usesHeadings: false, usesContractions: false, usesFirstPerson: false, signatureWords: [], guidance: [], sourceIds: [] } });
    });
    const overview = { ...OVERVIEW, notes: makeNotes(2) } as unknown as VaultOverview;
    const first = render(<WritingStyleView overview={overview} onOpenNote={vi.fn()} onRefresh={vi.fn()} say={vi.fn()} />);
    const box = await screen.findByTestId("lb-style-draft-input");
    fireEvent.change(box, { target: { value: "Unsaved draft about the harbour" } });
    first.unmount();
    render(<WritingStyleView overview={overview} onOpenNote={vi.fn()} onRefresh={vi.fn()} say={vi.fn()} />);
    expect(await screen.findByTestId("lb-style-draft-input")).toHaveValue("Unsaved draft about the harbour");
  });

  it("Today, Recall and Temporary shares keep unsaved text across a tab change", async () => {
    keep("today.capture", "");
    keep("recall.query", "");
    keep("share.client", "");
    vi.spyOn(globalThis, "fetch").mockImplementation(async () => okJson({ ok: true, grants: [], results: [] }));
    const today = render(<TodayView overview={OVERVIEW} motionMode="reduced" onOpenNote={vi.fn()} onNavigate={vi.fn()} onAskMind={vi.fn()} onRefresh={vi.fn()} say={vi.fn()} />);
    const capture = today.container.querySelector(".today-capture-row input, .today-capture-row textarea") as HTMLInputElement;
    fireEvent.change(capture, { target: { value: "Call the harbour office" } });
    today.unmount();
    const todayAgain = render(<TodayView overview={OVERVIEW} motionMode="reduced" onOpenNote={vi.fn()} onNavigate={vi.fn()} onAskMind={vi.fn()} onRefresh={vi.fn()} say={vi.fn()} />);
    expect((todayAgain.container.querySelector(".today-capture-row input, .today-capture-row textarea") as HTMLInputElement).value).toBe("Call the harbour office");
    todayAgain.unmount();

    const recall = render(<RecallView overview={OVERVIEW} onOpenNote={vi.fn()} onAskMind={vi.fn()} go={vi.fn()} />);
    fireEvent.change(screen.getByLabelText("Search Recall"), { target: { value: "harbour" } });
    recall.unmount();
    const recallAgain = render(<RecallView overview={OVERVIEW} onOpenNote={vi.fn()} onAskMind={vi.fn()} go={vi.fn()} />);
    expect(screen.getByLabelText("Search Recall")).toHaveValue("harbour");
    recallAgain.unmount();

    const shares = render(<TemporaryShares notes={[]} say={vi.fn()} />);
    fireEvent.change(screen.getByTestId("lb-share-client-input"), { target: { value: "Cursor" } });
    shares.unmount();
    render(<TemporaryShares notes={[]} say={vi.fn()} />);
    expect(screen.getByTestId("lb-share-client-input")).toHaveValue("Cursor");
  });

  it("Drop Orb reuses the Store note when attaching the file fails, and refuses an empty file before saving", async () => {
    let notePosts = 0;
    let attachPosts = 0;
    vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.endsWith("/api/notes") && init?.method === "POST") {
        notePosts += 1;
        return okJson({ ok: true, note: { id: "store-1" } });
      }
      if (url.includes("/attachments") && init?.method === "POST") {
        attachPosts += 1;
        if (attachPosts === 1) return new Response(JSON.stringify({ error: "upload failed" }), { status: 500, headers: { "content-type": "application/json" } });
        return okJson({ ok: true, note: { id: "store-1" }, attachment: {} });
      }
      return okJson({ ok: true });
    });
    render(<DropOrb onRefresh={vi.fn()} onAskMind={vi.fn()} onOpenNote={vi.fn()} say={vi.fn()} />);
    fireEvent.click(screen.getByTestId("lb-drop-orb-btn"));
    const empty = new File([], "empty.txt", { type: "text/plain" });
    fireEvent.change(screen.getByTestId("lb-drop-orb-file-input"), { target: { files: [empty] } });
    fireEvent.click(screen.getByTestId("lb-drop-orb-confirm"));
    expect(await screen.findByTestId("lb-drop-orb-error")).toHaveTextContent("empty");
    expect(notePosts).toBe(0);

    const file = new File(["hello"], "hello.txt", { type: "text/plain" });
    Object.defineProperty(file, "arrayBuffer", { value: async () => new TextEncoder().encode("hello").buffer });
    fireEvent.change(screen.getByTestId("lb-drop-orb-file-input"), { target: { files: [file] } });
    fireEvent.click(screen.getByTestId("lb-drop-orb-confirm"));
    await waitFor(() => expect(attachPosts).toBe(1));
    expect(notePosts).toBe(1);
    fireEvent.click(screen.getByTestId("lb-drop-orb-confirm"));
    await waitFor(() => expect(attachPosts).toBe(2));
    expect(notePosts).toBe(1);
  });

  it("Ask keeps a later handoff until the answer in flight finishes", async () => {
    let release: (value: Response) => void = () => {};
    const first = new Promise<Response>((resolve) => {
      release = resolve;
    });
    const asked: string[] = [];
    vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
      
      if (String(input).endsWith("/api/agent/ask") && init?.method === "POST") {
        const body = JSON.parse(String(init.body));
        asked.push(body.prompt);
        if (body.prompt === "first question") return first;
        return okJson({ ok: true, thread: { id: "t2", title: body.prompt, updatedAt: "", messages: [] }, reply: { id: "r2", role: "assistant", text: "ok", createdAt: "", citations: [], toolCalls: [] } });
      }
      return okJson({ ok: true, threads: [] });
    });
    const props = {
      overview: OVERVIEW,
      enterprise: null,
      privacy: { storageMode: "this_mac", modelMode: "on_device_only", mcpSafeAppendOnly: true },
      onTogglePrivacy: vi.fn(),
      onRefresh: vi.fn(),
      onOpenNote: vi.fn(),
      onNavigate: vi.fn(),
      go: vi.fn(),
      say: vi.fn(),
      onConsumePendingPrompt: () => holder.view?.rerender(<MindHomeView {...props} pendingPrompt={null} />),
    } as const;
    const holder: { view?: ReturnType<typeof render> } = {};
    const view = (holder.view = render(<MindHomeView {...props} pendingPrompt="first question" />));
    await waitFor(() => expect(asked).toEqual(["first question"]));
    view.rerender(<MindHomeView {...props} pendingPrompt="second question" />);
    await act(async () => {});
    expect(asked).toEqual(["first question"]);
    await act(async () => {
      release(okJson({ ok: true, thread: { id: "t1", title: "first", updatedAt: "", messages: [] }, reply: { id: "r1", role: "assistant", text: "ok", createdAt: "", citations: [], toolCalls: [] } }));
    });
    await waitFor(() => expect(asked).toEqual(["first question", "second question"]));
  });
});
