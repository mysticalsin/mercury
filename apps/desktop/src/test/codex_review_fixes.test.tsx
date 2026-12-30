import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { VaultOverview } from "../mercury/api/client";
import { DropOrb } from "../mercury/components/DropOrb";
import { RecallView } from "../mercury/views/RecallView";
import { TemporaryShares } from "../mercury/views/TemporaryShares";
import { TodayView } from "../mercury/views/TodayView";

const OVERVIEW = {
  workspace_path: "/tmp/mercury-test",
  device_name: "Test Mac",
  manifest: { id: "ws-1", name: "Mercury", format_version: 1, created: "", updated: "", department: null, enabled_plugins: [] },
  notes: [],
  tasks: [],
  meetings: [],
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

describe("Codex review fixes for the restored Field Guide", () => {
  beforeEach(() => {
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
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
});
