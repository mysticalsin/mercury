import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { NoteItem, VaultOverview } from "../mercury/api/client";
import { DropOrb } from "../mercury/components/DropOrb";
import { plainSpeechText, savedVoiceUri, saveVoiceUri, speakText, stopSpeaking } from "../mercury/speech";
import { ConnectionsView } from "../mercury/views/ConnectionsView";
import { MeetingsView } from "../mercury/views/MeetingsView";
import { MindHomeView } from "../mercury/views/MindHomeView";
import { WritingStyleView } from "../mercury/views/WritingStyleView";

const SAMPLE_NOTES: NoteItem[] = [
  {
    id: "note-open-1",
    path: "Notes/Launch Checklist.md",
    title: "Launch Checklist",
    folder: "Notes",
    category: "note",
    tags: ["release"],
    aliases: [],
    department: null,
    author: "Tony",
    pinned: true,
    locked: false,
    source_app: null,
    source_ref: null,
    attachments: [],
    created: "2026-12-20T00:00:00Z",
    updated: "2026-12-21T00:00:00Z",
    body: "- Ship Rust core.\n- Verify local search.\n- Don't leak secrets.",
    raw_markdown: "- Ship Rust core.",
    word_count: 10,
    outgoing_links: [],
  },
  {
    id: "note-locked-1",
    path: "Notes/Private Vault Key.md",
    title: "Private Vault Key",
    folder: "Notes",
    category: "note",
    tags: ["private"],
    aliases: [],
    department: null,
    author: "Tony",
    pinned: false,
    locked: true,
    source_app: null,
    source_ref: null,
    attachments: [],
    created: "2026-12-20T00:00:00Z",
    updated: "2026-12-21T00:00:00Z",
    body: "",
    raw_markdown: "",
    word_count: 0,
    outgoing_links: [],
  },
];

const OVERVIEW: VaultOverview = {
  workspace_path: "/tmp/mercury-test",
  device_name: "Test Mac",
  manifest: {
    id: "ws-1",
    name: "Mercury",
    format_version: 1,
    created: "2026-12-20T00:00:00Z",
    updated: "2026-12-21T00:00:00Z",
    department: null,
    enabled_plugins: [],
  },
  notes: SAMPLE_NOTES,
  folders: ["Notes", "Quick Notes", "Drafts"],
  smart_folders: [],
  meetings: [],
  insights: {
    generatedAt: "2026-12-21T00:00:00Z",
    headline: "All clear",
    dueSoonCount: 0,
    unpushedEnterpriseCount: 0,
    meetingActionsCount: 0,
    unlinkedBridgesCount: 0,
    insights: [],
  },
  tasks: [],
  orbs: [],
  runs: [],
  skills: [],
  saved_views: [],
  graph: { nodes: [], edges: [], layout_ms: 1 },
  unlinked_mentions: [],
  health: {
    score: 96,
    status: "healthy",
    link_density_pct: 50,
    task_completion_pct: 100,
    orphan_notes: 0,
    unlinked_opportunities: 0,
    active_orbs: 0,
    recommendations: [],
  },
};

function okJson(data: unknown): Response {
  return new Response(JSON.stringify(data), {
    status: 200,
    headers: { "content-type": "application/json" },
  });
}

describe("Mercury 0.2.0 Field Guide Flows", () => {
  beforeEach(() => {
    localStorage.clear();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("G-Orb: stages capture for destination review, rejects files over 10 MB, and saves only on confirm", async () => {
    const fetchMock = vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
      const url = String(input);
      if (url === "/api/notes" && init?.method === "POST") {
        return okJson({ ok: true, note: { ...SAMPLE_NOTES[0], id: "note-drop", title: "Release follow-up" } });
      }
      if (url === "/api/tasks" && init?.method === "POST") {
        return okJson({ ok: true, task: { id: "task-drop", title: "Verify TLS" } });
      }
      return okJson({ ok: true });
    });

    const onRefresh = vi.fn();
    const say = vi.fn();
    render(<DropOrb onRefresh={onRefresh} onAskMind={vi.fn()} onOpenNote={vi.fn()} say={say} />);

    fireEvent.click(screen.getByTestId("lb-drop-orb-btn"));
    expect(screen.getByTestId("lb-drop-orb-panel")).toBeInTheDocument();

    // Oversized (>10 MB) file is rejected locally before any network request.
    const bigFile = new File(["x"], "huge-video.mov", { type: "video/quicktime" });
    Object.defineProperty(bigFile, "size", { value: 11 * 1024 * 1024 });
    fireEvent.change(screen.getByTestId("lb-drop-orb-file-input"), {
      target: { files: [bigFile] },
    });
    expect(screen.getByTestId("lb-drop-orb-error")).toHaveTextContent("10 MB");
    expect(fetchMock).not.toHaveBeenCalled();

    // Typing text shows Destination Review without saving yet.
    fireEvent.change(screen.getByTestId("lb-drop-orb-input"), {
      target: { value: "Release follow-up notes for Friday" },
    });
    expect(screen.getByTestId("lb-drop-orb-review")).toBeInTheDocument();
    expect(fetchMock).not.toHaveBeenCalled();

    // Switch destination to To-do and confirm.
    fireEvent.click(screen.getByRole("radio", { name: /Create To-do/i }));
    fireEvent.click(screen.getByTestId("lb-drop-orb-confirm"));

    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        "/api/tasks",
        expect.objectContaining({ method: "POST" }),
      );
    });
    expect(onRefresh).toHaveBeenCalledTimes(1);
  });

  it("G-Style: excludes locked notes from profile selection and adapts drafts locally", async () => {
    vi.spyOn(globalThis, "fetch").mockImplementation(async (input) => {
      const url = String(input);
      if (url === "/api/style/profile") {
        return okJson({
          ok: true,
          profile: {
            sampleCount: 1,
            maxSamples: 12,
            sourceNoteIds: ["note-open-1"],
            sourceNoteTitles: ["Launch Checklist"],
            avgWordsPerSentence: 6.0,
            avgSentencesPerParagraph: 2.0,
            tone: "Concise & scannable",
            usesBullets: true,
            usesHeadings: false,
            usesContractions: true,
            usesFirstPerson: false,
            signatureWords: ["rust", "local"],
            guidance: ["Prefer crisp bullet lists over dense multi-clause paragraphs."],
          },
        });
      }
      if (url === "/api/style/adapt") {
        return okJson({
          ok: true,
          profile: {
            sampleCount: 1,
            maxSamples: 12,
            sourceNoteIds: ["note-open-1"],
            sourceNoteTitles: ["Launch Checklist"],
            avgWordsPerSentence: 6.0,
            avgSentencesPerParagraph: 2.0,
            tone: "Concise & scannable",
            usesBullets: true,
            usesHeadings: false,
            usesContractions: true,
            usesFirstPerson: false,
            signatureWords: ["rust", "local"],
            guidance: ["Prefer crisp bullet lists over dense multi-clause paragraphs."],
          },
          result: {
            original: "We do not ship until checks pass.",
            adapted: "- We don't ship until checks pass.",
            changes: ["Applied natural contractions.", "Formatted into concise bullets."],
            sampleCount: 1,
            tone: "Concise & scannable",
          },
        });
      }
      return okJson({ ok: true });
    });

    render(
      <WritingStyleView overview={OVERVIEW} onRefresh={vi.fn()} onOpenNote={vi.fn()} say={vi.fn()} />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("lb-style-tone")).toHaveTextContent("Concise & scannable");
    });
    expect(screen.getByTestId("lb-style-locked-badge")).toHaveTextContent("1 locked note excluded");
    expect(screen.queryByText("Private Vault Key")).not.toBeInTheDocument();

    fireEvent.change(screen.getByTestId("lb-style-draft-input"), {
      target: { value: "We do not ship until checks pass." },
    });
    fireEvent.click(screen.getByTestId("lb-style-adapt-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("lb-style-adapted-result")).toHaveTextContent(
        "- We don't ship until checks pass.",
      );
    });
  });

  it("G-Listen: parses VTT transcript into review preview before saving meeting", async () => {
    const fetchMock = vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
      const url = String(input);
      if (url === "/api/meetings/import-transcript") {
        return okJson({
          ok: true,
          preview: {
            format: "vtt",
            suggestedTitle: "Design Sync",
            durationMinutes: 12,
            normalizedTranscript: "Maya Chen: Decision: Ship local-first audio.",
            summary: "Ship local-first audio.",
            attendees: ["Maya Chen"],
            decisions: ["Ship local-first audio."],
            actionItems: [{ text: "@maya will verify transcript review", owner: "maya", due: null, done: false }],
            risks: [],
            secretRedactions: 1,
          },
        });
      }
      if (url === "/api/meetings" && init?.method === "POST") {
        return okJson({
          ok: true,
          meeting: {
            id: "mtg-vtt-1",
            path: "Meetings/Design Sync.md",
            title: "Design Sync",
            date: "2026-12-22",
            durationMinutes: 12,
            attendees: ["Maya Chen"],
            summary: "Ship local-first audio.",
            decisions: ["Ship local-first audio."],
            actionItems: [],
            risks: [],
            ontologyCandidates: [],
            transcript: "Maya Chen: Decision: Ship local-first audio.",
            created: "2026-12-22T00:00:00Z",
            updated: "2026-12-22T00:00:00Z",
          },
        });
      }
      return okJson({ ok: true });
    });

    const onRefresh = vi.fn();
    render(
      <MeetingsView
        overview={OVERVIEW}
        enterprise={null}
        onSetupSpeech={vi.fn()}
        onRefresh={onRefresh}
        say={vi.fn()}
      />,
    );

    const vtt = new File(["WEBVTT\n\n00:00:01.000 --> 00:12:00.000\n<v Maya Chen>Decision: Ship local-first audio.</v>\n"], "design-sync.vtt", {
      type: "text/vtt",
    });
    Object.defineProperty(vtt, "text", {
      value: async () => "WEBVTT\n\n00:00:01.000 --> 00:12:00.000\n<v Maya Chen>Decision: Ship local-first audio.</v>\n",
    });
    fireEvent.change(screen.getByTestId("lb-meeting-file-input"), { target: { files: [vtt] } });

    await waitFor(() => {
      expect(screen.getByTestId("lb-transcript-import-preview")).toBeInTheDocument();
    });
    expect(screen.getByTestId("lb-transcript-import-preview")).toHaveTextContent("1 secret redacted");
    // Must NOT have saved the meeting before the user confirms!
    expect(
      fetchMock.mock.calls.some(([u, init]) => String(u) === "/api/meetings" && init?.method === "POST"),
    ).toBe(false);

    fireEvent.click(screen.getByTestId("lb-meeting-save-btn"));
    await waitFor(() => {
      expect(
        fetchMock.mock.calls.some(([u, init]) => String(u) === "/api/meetings" && init?.method === "POST"),
      ).toBe(true);
    });
    expect(onRefresh).toHaveBeenCalledTimes(1);
  });

  it("G-Share: creates one-time temporary share token excluding locked notes and revokes it", async () => {
    const grant = {
      id: "shr_test123",
      clientName: "Claude Desktop",
      noteIds: ["note-open-1"],
      noteTitles: ["Launch Checklist"],
      createdAt: "2026-12-22T00:00:00Z",
      expiresAt: "2026-12-22T00:15:00Z",
      remainingSeconds: 890,
      active: true,
      revoked: false,
      readCount: 0,
      lastReadAt: null,
      audit: [],
    };
    vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
      const url = String(input);
      if (url === "/api/oauth/providers") return okJson({ providers: [], apps: { families: [] } });
      if (url === "/api/connectors") return okJson({ platform: "macos", connectors: [] });
      if (url === "/api/custom-mcp") return okJson({ servers: [] });
      if (url === "/api/privacy") {
        return okJson({ storageMode: "this_mac", modelMode: "on_device_only", mcpSafeAppendOnly: true });
      }
      if (url === "/api/connect/status") {
        return okJson({ vaultPath: "/tmp", binaryPath: "local-brain", mcpHttpUrl: "http://127.0.0.1:4321/mcp", clients: [], localLlms: [] });
      }
      if (url === "/api/share/grants" && !init?.method) {
        return okJson({ ok: true, grants: [], maxNotes: 8, maxMinutes: 15 });
      }
      if (url === "/api/share/grants" && init?.method === "POST") {
        return okJson({
          ok: true,
          grant,
          token: "merc_share_onetime123456",
          readUrl: "http://127.0.0.1:4321/api/share/read",
        });
      }
      if (url === "/api/share/grants/shr_test123" && init?.method === "DELETE") {
        return okJson({
          ok: true,
          grant: { ...grant, active: false, revoked: true, remainingSeconds: 0 },
        });
      }
      return okJson({ ok: true });
    });

    render(
      <ConnectionsView
        initialSection="mcp"
        notes={SAMPLE_NOTES}
        onRefresh={vi.fn()}
        say={vi.fn()}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("lb-temp-shares-card")).toBeInTheDocument();
    });
    expect(screen.getByTestId("lb-share-locked-badge")).toHaveTextContent("1 locked excluded");
    expect(screen.queryByTestId("lb-share-note-note-locked-1")).not.toBeInTheDocument();

    fireEvent.change(screen.getByTestId("lb-share-client-input"), {
      target: { value: "Claude Desktop" },
    });
    fireEvent.click(screen.getByTestId("lb-share-note-note-open-1"));
    fireEvent.click(screen.getByTestId("lb-share-create-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("lb-share-token-reveal")).toHaveTextContent("merc_share_onetime123456");
    });

    fireEvent.click(screen.getByTestId("lb-share-revoke-shr_test123"));
    await waitFor(() => {
      expect(screen.getByTestId("lb-share-grants-list")).toHaveTextContent("Revoked");
    });
  });

  it("H-Speak: strips Markdown, persists voice choice, and toggles Speak / Stop on assistant replies", async () => {
    expect(plainSpeechText("# Hello\n- **Bold** [[Wiki|Alias]] `code`")).toBe("Hello Bold Alias code");

    const cancel = vi.fn();
    const speak = vi.fn();
    class FakeUtterance {
      text: string;
      voice: unknown = null;
      onend: (() => void) | null = null;
      onerror: ((ev: { error?: string }) => void) | null = null;
      constructor(text: string) {
        this.text = text;
      }
    }
    Object.defineProperty(window, "SpeechSynthesisUtterance", {
      configurable: true,
      value: FakeUtterance,
    });
    Object.defineProperty(window, "speechSynthesis", {
      configurable: true,
      value: {
        cancel,
        speak,
        getVoices: () => [{ voiceURI: "samantha-local", name: "Samantha", lang: "en-US", localService: true }],
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      },
    });

    saveVoiceUri("samantha-local");
    expect(savedVoiceUri()).toBe("samantha-local");
    expect(speakText("Ready to read aloud.")).toBe(true);
    expect(speak).toHaveBeenCalledTimes(1);
    stopSpeaking();
    expect(cancel).toHaveBeenCalled();

    vi.spyOn(globalThis, "fetch").mockImplementation(async (input) => {
      if (String(input) === "/api/agent/threads") {
        return okJson({
          threads: [
            {
              id: "thr-1",
              title: "Launch check",
              updatedAt: "2026-12-22T00:00:00Z",
              messages: [
                {
                  id: "msg-a1",
                  role: "assistant",
                  text: "Everything is ready on **this Mac**.",
                  createdAt: "2026-12-22T00:00:00Z",
                  citations: [],
                  toolCalls: [],
                },
              ],
            },
          ],
        });
      }
      return okJson({ ok: true });
    });

    render(
      <MindHomeView
        overview={OVERVIEW}
        enterprise={null}
        privacy={{ storageMode: "this_mac", modelMode: "on_device_only", mcpSafeAppendOnly: true }}
        onTogglePrivacy={vi.fn()}
        onRefresh={vi.fn()}
        onOpenNote={vi.fn()}
        onNavigate={vi.fn()}
        go={vi.fn()}
        say={vi.fn()}
      />,
    );

    const speakBtn = await screen.findByTestId("lb-speak-reply-btn");
    expect(screen.getByTestId("lb-voice-select")).toHaveValue("samantha-local");
    fireEvent.click(speakBtn);
    expect(speakBtn).toHaveTextContent("Stop");
    fireEvent.click(speakBtn);
    expect(speakBtn).toHaveTextContent("Speak");
  });
});
