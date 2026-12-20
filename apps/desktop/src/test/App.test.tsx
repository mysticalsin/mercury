import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ConnectStatus, GenUiDocument, VaultOverview } from "../api/client";
import { App } from "../App";

const MOCK_OVERVIEW: VaultOverview = {
  workspace_path: "/Users/rainmaker/RainLocalBrain",
  manifest: {
    id: "vault-rain-demo",
    name: "Rain Second Brain",
    format_version: 1,
    created: "2026-12-12T00:00:00Z",
    updated: "2026-12-12T00:00:00Z",
    department: "Executive",
    enabled_plugins: ["tasks", "orbs", "skills", "mcp", "genui"],
  },
  folders: ["Notes", "Sales & Bids"],
  smart_folders: [
    {
      id: "sf_checklists",
      name: "Checklists",
      icon: "check-square",
      tags: [],
      sourceApp: null,
      department: null,
      pinnedOnly: false,
      hasChecklist: true,
    },
  ],
  meetings: [
    {
      id: "mtg-1",
      path: "Meetings/2026-12-20 Solara Bid Sync.md",
      title: "Solara Bid Sync",
      date: "2026-12-20",
      durationMinutes: 30,
      department: "Bid & Pre-sales",
      attendees: ["Claire Martin"],
      summary: "Confirmed 48h DORA SLA and 42% margin floor.",
      decisions: ["Adopt 48h DORA SLA"],
      actionItems: [{ text: "Send redline by Friday", owner: "claire", due: "2026-12-26", done: false }],
      risks: ["German legal review timing"],
      ontologyCandidates: [{ typeId: "decision", title: "Adopt 48h DORA SLA", snippet: "Decision: Adopt 48h DORA SLA" }],
      transcript: "Decision: Adopt 48h DORA SLA",
      pushedTo: null,
      created: "2026-12-20T00:00:00Z",
      updated: "2026-12-20T00:00:00Z",
    },
  ],
  insights: {
    generatedAt: "2026-12-20T00:00:00Z",
    headline: "1 priority task(s), 2 enterprise-ready note(s), 1 meeting action(s)",
    dueSoonCount: 1,
    unpushedEnterpriseCount: 2,
    meetingActionsCount: 1,
    unlinkedBridgesCount: 1,
    insights: [
      {
        id: "ins_1",
        kind: "enterprise_push",
        urgency: "medium",
        title: "Ready for Enterprise: DORA Margin Guardrail",
        detail: "Department: Finance | 8 words in Notes",
        actionLabel: "Review & Push",
        targetTab: "gateway",
        itemId: "note-dora",
      },
    ],
  },
  notes: [
    {
      id: "note-dora",
      path: "Notes/DORA Margin Guardrail.md",
      title: "DORA Margin Guardrail",
      folder: "Notes",
      category: "playbook",
      tags: ["dora", "rfp"],
      aliases: ["DORA Guardrail"],
      department: "Finance",
      author: "Clara Vance",
      pinned: true,
      locked: false,
      source_app: "apple_notes",
      source_ref: "apple-note:1",
      attachments: [],
      created: "2026-12-12T00:00:00Z",
      updated: "2026-12-12T00:00:00Z",
      body: "# DORA Guardrail\n\n- [ ] Protect 42% gross margin on regulated EU deals.",
      raw_markdown: "---\nid: note-dora\n---\n- [ ] Protect 42% gross margin on regulated EU deals.",
      word_count: 11,
      outgoing_links: [],
    },
    {
      id: "note-rfp",
      path: "Notes/Frankfurt Bank RFP Strategy.md",
      title: "Frankfurt Bank RFP Strategy",
      folder: "Sales & Bids",
      category: "deal",
      tags: ["rfp", "banking"],
      aliases: [],
      department: "Sales",
      author: "Liam Mercer",
      pinned: false,
      locked: false,
      source_app: null,
      source_ref: null,
      attachments: [],
      created: "2026-12-12T00:00:00Z",
      updated: "2026-12-12T00:00:00Z",
      body: "Apply the DORA Margin Guardrail before final pricing approval.",
      raw_markdown: "---\nid: note-rfp\n---\nApply the DORA Margin Guardrail before final pricing approval.",
      word_count: 9,
      outgoing_links: [],
    },
  ],
  tasks: [
    {
      id: "task-1",
      path: "Tasks/Verify DORA pricing floor.md",
      title: "Verify DORA pricing floor",
      status: "todo",
      priority: "urgent",
      assignee: "Clara",
      due: "2026-12-20",
      source: "[[Frankfurt Bank RFP Strategy]]",
      orb: null,
      tags: ["rfp"],
      created: "2026-12-12T00:00:00Z",
      updated: "2026-12-12T00:00:00Z",
      body: "Confirm gross margin stays above 42%.",
    },
  ],
  orbs: [
    {
      id: "orb-weaver",
      folder: "Orbs/Graph Weaver",
      path: "Orbs/Graph Weaver/ORB.md",
      name: "Graph Weaver",
      avatar: "GW",
      color: "#C7DF4E",
      effort: "medium",
      tools: ["links__scan_unlinked", "noura__remember"],
      reads: ["Notes"],
      triggers: ["schedule */30 * * * *"],
      paused: false,
      instructions: "Surface unlinked note mentions across the vault.",
      memory_md: "# Memory\nReady.",
      heartbeat_md: "Check unlinked mentions.",
      created: "2026-12-12T00:00:00Z",
      updated: "2026-12-12T00:00:00Z",
    },
  ],
  runs: [],
  skills: [
    {
      id: "skill-rfp",
      slug: "rfp-dora-guardian",
      path: "Skills/rfp-dora-guardian/SKILL.md",
      name: "RFP DORA Guardian",
      description: "Verifies DORA compliance and margin guardrails.",
      department: "Sales",
      rainmaker: "Clara Vance",
      version: "1.0.0",
      status: "validated",
      body: "Check margin floor and DORA clauses.",
    },
  ],
  saved_views: [
    {
      id: "view-1",
      slug: "executive-canvas",
      title: "Executive Canvas",
      prompt: "Visualize my entire Second Brain",
      lens: "overview",
      created: "2026-12-12T00:00:00Z",
    },
  ],
  graph: {
    nodes: [
      {
        id: "note-dora",
        kind: "note",
        label: "DORA Margin Guardrail",
        path: "Notes/DORA Margin Guardrail.md",
        group: "Finance",
        degree: 1,
        fx: 0.35,
        fy: 0.45,
        meta: "playbook",
      },
      {
        id: "note-rfp",
        kind: "note",
        label: "Frankfurt Bank RFP Strategy",
        path: "Notes/Frankfurt Bank RFP Strategy.md",
        group: "Sales",
        degree: 1,
        fx: 0.65,
        fy: 0.55,
        meta: "deal",
      },
    ],
    edges: [
      {
        from: "note-rfp",
        to: "note-dora",
        kind: "unlinked_mention",
        label: "DORA Margin Guardrail",
      },
    ],
    layout_ms: 1.4,
  },
  unlinked_mentions: [
    {
      source_note_id: "note-rfp",
      source_title: "Frankfurt Bank RFP Strategy",
      source_path: "Notes/Frankfurt Bank RFP Strategy.md",
      target_note_id: "note-dora",
      target_title: "DORA Margin Guardrail",
      matched_text: "DORA Margin Guardrail",
      excerpt: "Apply the DORA Margin Guardrail before final pricing approval.",
    },
  ],
  health: {
    score: 84,
    status: "healthy",
    link_density_pct: 50,
    task_completion_pct: 60,
    orphan_notes: 0,
    unlinked_opportunities: 1,
    active_orbs: 1,
    recommendations: ["Convert 1 unlinked mention into a live wikilink."],
  },
};

const MOCK_GENUI: GenUiDocument = {
  id: "genui-1",
  prompt: "Visualize my entire Second Brain",
  title: "Rain Second Brain Overview",
  summary: "Live GenUI visualization synthesized from your local Markdown vault.",
  lens: "overview",
  generated_at: "2026-12-12T00:00:00Z",
  planner: "rust-local-compiler",
  blocks: [
    {
      id: "b-kpi",
      component: "kpi_strip",
      title: "Vault Pulse",
      subtitle: null,
      span: "full",
      data: {
        items: [
          { label: "Brain Health", value: "84/100", hint: "healthy", tone: "pousse" },
          { label: "Knowledge Notes", value: "2", hint: "1 unlinked bridge", tone: "ardoise" },
        ],
      },
    },
    {
      id: "b-mentions",
      component: "mention_actions",
      title: "1-Click Unlinked Bridges",
      subtitle: "Prose-only matches ready to wire into the graph",
      span: "half",
      data: { mentions: MOCK_OVERVIEW.unlinked_mentions },
    },
    {
      id: "b-tasks",
      component: "task_board",
      title: "Active Commitments",
      subtitle: null,
      span: "half",
      data: { tasks: MOCK_OVERVIEW.tasks },
    },
  ],
};

const MOCK_CONNECT: ConnectStatus = {
  vaultPath: "/Users/rainmaker/RainLocalBrain",
  binaryPath: "/usr/local/bin/local-brain",
  mcpHttpUrl: "http://127.0.0.1:47200/mcp",
  clients: [
    {
      id: "claude-desktop",
      name: "Claude Desktop",
      transport: "stdio",
      config_path: "/Users/rainmaker/Library/Application Support/Claude/claude_desktop_config.json",
      detected: true,
      installed: false,
      one_click_supported: true,
      cli_command: "local-brain connect --client claude-desktop",
      snippet_json: '{"mcpServers":{"rain-local-brain":{"command":"local-brain","args":["mcp"]}}}',
    },
  ],
  localLlms: [
    { id: "ollama", name: "Ollama", endpoint: "http://127.0.0.1:11434", online: true, models: ["llama3.2"] },
  ],
  activeLlm: { provider: "rust-local", endpoint: null, model: null, hasApiKey: false },
};

const MOCK_CONNECTORS = [
  { id: "apple_notes", name: "Apple Notes", category: "apple", description: "Reads NoteStore.sqlite", readOnly: true, requiresFda: true, detectedOnDisk: true, enabled: true, paused: false, watchedFolders: [], selectedChats: [], syncedCount: 1 },
  { id: "imessage", name: "iMessage & Messages", category: "messaging", description: "Reads chat.db", readOnly: true, requiresFda: true, detectedOnDisk: false, enabled: false, paused: false, watchedFolders: [], selectedChats: [], syncedCount: 0 },
  { id: "obsidian", name: "Obsidian Vault", category: "knowledge", description: "Syncs Markdown notes", readOnly: true, requiresFda: false, detectedOnDisk: false, enabled: false, paused: false, watchedFolders: [], selectedChats: [], syncedCount: 0 },
];

function makeJsonResponse(body: unknown) {
  return Promise.resolve(
    new Response(JSON.stringify(body), {
      status: 200,
      headers: { "Content-Type": "application/json" },
    }),
  );
}

describe("Rain Local Brain Mac Gateway App", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    let enterpriseState: Record<string, unknown> = {
      connected: false,
      targets: [],
      recentPushes: [],
    };
    vi.spyOn(globalThis, "fetch").mockImplementation((input, init) => {
      const url = typeof input === "string" ? input : input.toString();
      const method = init?.method ?? "GET";

      if (url === "/api/overview") return makeJsonResponse(MOCK_OVERVIEW);
      if (url === "/api/agent/threads") return makeJsonResponse({ threads: [] });
      if (url === "/api/privacy") return makeJsonResponse({ storageMode: "this_mac", modelMode: "on_device_only", mcpSafeAppendOnly: true });
      if (url === "/api/agent/ask" && method === "POST") {
        return makeJsonResponse({
          ok: true,
          thread: {
            id: "chat_1",
            title: "DORA margin rules",
            updatedAt: "2026-12-20T00:00:00Z",
            messages: [
              { id: "m1", role: "user", text: "What is our DORA floor?", createdAt: "2026-12-20T00:00:00Z", citations: [], toolCalls: [] },
              {
                id: "m2",
                role: "assistant",
                text: "Grounded answer: Protect 42% gross margin on regulated EU deals [1].",
                createdAt: "2026-12-20T00:00:01Z",
                planner: "rust-local",
                citations: [{ index: 1, kind: "note", id: "note-dora", title: "DORA Margin Guardrail", source: "Notes/DORA Margin Guardrail.md", excerpt: "Protect 42% gross margin" }],
                toolCalls: [{ tool: "search_local_mind", summary: "SQLite FTS5 returned 1 match", ok: true }],
              },
            ],
          },
          reply: {
            id: "m2",
            role: "assistant",
            text: "Grounded answer: Protect 42% gross margin on regulated EU deals [1].",
            createdAt: "2026-12-20T00:00:01Z",
            citations: [],
            toolCalls: [{ tool: "search_local_mind", summary: "SQLite FTS5 returned 1 match", ok: true }],
          },
        });
      }
      if (url === "/api/connectors") return makeJsonResponse({ platform: "macos", connectors: MOCK_CONNECTORS });
      if (url === "/api/custom-mcp") return makeJsonResponse({ servers: [] });
      if (url === "/api/gateway/suggestions") return makeJsonResponse({ connected: Boolean(enterpriseState.connected), rules: [], suggestions: [] });
      if (url === "/api/enterprise/ontologies") return makeJsonResponse({ brains: [{ brainId: "c_bid", label: "Bid & Pre-sales", objectCount: 12, typeCount: 5 }] });
      if (url === "/api/enterprise/pull-skills" && method === "POST") {
        return makeJsonResponse({ ok: true, report: { pulledCount: 3, departments: ["Bid & Pre-sales"], skills: ["DORA RFP"] } });
      }
      if (url === "/api/genui" && method === "POST") return makeJsonResponse(MOCK_GENUI);
      if (url.includes("/link-mention") && method === "POST") {
        return makeJsonResponse({ ok: true, matched_text: "DORA Margin Guardrail" });
      }
      if (url.startsWith("/api/tasks/") && method === "PATCH") {
        return makeJsonResponse({ ok: true, task: { ...MOCK_OVERVIEW.tasks[0], status: "in-progress" } });
      }
      if (url.includes("/checklist/toggle") && method === "POST") {
        return makeJsonResponse({
          ok: true,
          note: { ...MOCK_OVERVIEW.notes[0], body: "# DORA Guardrail\n\n- [x] Protect 42% gross margin on regulated EU deals." },
        });
      }
      if (url === "/api/connect/status") return makeJsonResponse(MOCK_CONNECT);
      if (url === "/api/enterprise/status") return makeJsonResponse(enterpriseState);
      if (url === "/api/enterprise/connect" && method === "POST") {
        enterpriseState = {
          connected: true,
          serverUrl: "https://secondary-mcp-dev.tony-walteur.workers.dev/bridge",
          email: "head_bid@corp.example",
          tenantId: "tenant_demo",
          tokenHint: "sec_pat_••••cdef",
          targets: [
            { brainId: "c_bid", label: "Bid & Pre-sales", type: "team", publication: "review", canDirectPublish: false, restricted: false },
          ],
          recentPushes: [],
        };
        return makeJsonResponse(enterpriseState);
      }
      if (url === "/api/enterprise/push" && method === "POST") {
        const parsed = init?.body ? (JSON.parse(String(init.body)) as Record<string, unknown>) : {};
        const dryRun = parsed.dryRun === true;
        return makeJsonResponse({
          dryRun,
          targetBrainId: "c_bid",
          targetLabel: "Bid & Pre-sales",
          route: "review_queue",
          willQueueForReview: true,
          proposalId: dryRun ? null : "prop_lb_1",
          createdObjects: dryRun ? [] : [{ id: "obj_1", typeId: "account", title: "Solara Wind BV" }],
          createdLinksCount: dryRun ? 0 : 1,
          retainedMemoriesCount: dryRun ? 0 : 1,
          firewall: {
            cleanTitle: "DORA Margin Guardrail",
            cleanText: "Protect 42% gross margin on regulated EU deals.",
            excludedSegments: [{ line: 2, category: "health", excerpt: "knee checkup" }],
            redactedSecrets: [],
            blockedBySecrets: false,
            contactsMaskedCount: 0,
            sensitivityFlags: [],
          },
          structured: {
            records: [{ typeId: "account", title: "Solara Wind BV", props: {} }],
            memoryNotes: [],
            warnings: [],
          },
        });
      }
      if (url.startsWith("/api/notes/") && url.endsWith("/mentions")) {
        return makeJsonResponse({ note_id: "note-dora", title: "DORA Margin Guardrail", backlinks: [], unlinked: [] });
      }
      if (url === "/mcp" && method === "POST") {
        return makeJsonResponse({
          jsonrpc: "2.0",
          id: 1,
          result: { tools: [{ name: "brain_overview", description: "Overview" }, { name: "ask_mind", description: "Ask Mind" }] },
        });
      }
      return makeJsonResponse({});
    });
  });

  it("renders Halos Mind Home, Proactive Insights, and answers via Personal Agent with citations", async () => {
    render(<App />);

    expect(await screen.findByText("Your Mind, Sovereign on This Mac")).toBeInTheDocument();
    expect(screen.getByText("mercury")).toBeInTheDocument();
    expect(screen.getByText("by rain")).toBeInTheDocument();
    expect(screen.getByText("Ready for Enterprise: DORA Margin Guardrail")).toBeInTheDocument();

    fireEvent.change(screen.getByTestId("lb-mind-ask-input"), {
      target: { value: "What is our DORA floor?" },
    });
    fireEvent.click(screen.getByTestId("lb-mind-ask-submit"));

    expect(await screen.findByText(/Protect 42% gross margin/i)).toBeInTheDocument();
    expect(screen.getByText(/search_local_mind/i)).toBeInTheDocument();
  });

  it("renders Apple Notes 3-pane Studio and toggles interactive checklists on disk", async () => {
    render(<App />);
    await screen.findByText("Your Mind, Sovereign on This Mac");

    fireEvent.click(screen.getByRole("button", { name: /notes studio/i }));
    expect(await screen.findByTestId("lb-notes-studio")).toBeInTheDocument();
    expect(screen.getAllByText("Sales & Bids").length).toBeGreaterThanOrEqual(1);
    expect(screen.getByText("Checklists")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("lb-notes-preview-toggle"));
    const checkbox = await screen.findByRole("checkbox");
    fireEvent.click(checkbox);

    await waitFor(() => {
      expect(globalThis.fetch).toHaveBeenCalledWith(
        "/api/notes/note-dora/checklist/toggle",
        expect.objectContaining({ method: "POST" }),
      );
    });
  });

  it("renders Halos Pro Meetings Studio with decisions and action items", async () => {
    render(<App />);
    await screen.findByText("Your Mind, Sovereign on This Mac");

    fireEvent.click(screen.getByRole("button", { name: /meetings/i }));
    expect(await screen.findByTestId("lb-meetings-view")).toBeInTheDocument();
    expect(screen.getByText("Adopt 48h DORA SLA")).toBeInTheDocument();
    expect(screen.getByText("Send redline by Friday")).toBeInTheDocument();
  });

  it("renders Mac On-Device Connectors and runs a live 18-tool MCP self-test", async () => {
    render(<App />);
    await screen.findByText("Your Mind, Sovereign on This Mac");

    fireEvent.click(screen.getByRole("button", { name: /connections/i }));
    expect(await screen.findByText("Apple Notes")).toBeInTheDocument();
    expect(screen.getByText("Claude Desktop")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /test 18 mcp tools/i }));
    await waitFor(() => {
      expect(screen.getByText(/ask_mind/i)).toBeInTheDocument();
    });
  });

  it("signs in to Enterprise Gateway, pulls department skills, and pushes a note through the Privacy Firewall", async () => {
    render(<App />);
    await screen.findByText("Your Mind, Sovereign on This Mac");

    fireEvent.click(screen.getByTestId("lb-nav-gateway"));
    expect(await screen.findByTestId("lb-enterprise-cloud-card")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText(/Rain Personal Access Token/i), {
      target: { value: `sec_pat_demo.${"a".repeat(48)}` },
    });
    fireEvent.click(screen.getByTestId("lb-enterprise-signin-btn"));
    expect(await screen.findByText(/Signed in · head_bid@corp.example/i)).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("lb-pull-skills-btn"));
    await waitFor(() => {
      expect(globalThis.fetch).toHaveBeenCalledWith(
        "/api/enterprise/pull-skills",
        expect.objectContaining({ method: "POST" }),
      );
    });

    // Switch to Apple Notes Studio and push note through Privacy Firewall preview -> live commit
    fireEvent.click(screen.getByRole("button", { name: /notes studio/i }));
    const pushBtn = await screen.findByTestId("lb-notes-push-enterprise-btn");
    fireEvent.click(pushBtn);

    expect(await screen.findByTestId("lb-enterprise-push-modal")).toBeInTheDocument();
    expect(await screen.findByTestId("lb-firewall-preview")).toBeInTheDocument();
    expect(screen.getByText(/knee checkup/i)).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("lb-enterprise-confirm-btn"));
    expect(await screen.findByTestId("lb-enterprise-push-done")).toBeInTheDocument();
    expect(screen.getByText(/Queued in Waiting/i)).toBeInTheDocument();
  });

  it("switches to GenUI Canvas and triggers 1-click link mention & task cycle", async () => {
    render(<App />);
    await screen.findByText("Your Mind, Sovereign on This Mac");

    fireEvent.click(screen.getByRole("button", { name: /genui canvas/i }));
    expect(await screen.findByText("Rain Second Brain Overview")).toBeInTheDocument();

    fireEvent.click(await screen.findByRole("button", { name: /^link$/i }));
    await waitFor(() => {
      expect(globalThis.fetch).toHaveBeenCalledWith(
        "/api/notes/note-dora/link-mention",
        expect.objectContaining({ method: "POST" }),
      );
    });

    fireEvent.click(await screen.findByRole("button", { name: /^todo$/i }));
    await waitFor(() => {
      expect(globalThis.fetch).toHaveBeenCalledWith(
        "/api/tasks/task-1",
        expect.objectContaining({ method: "PATCH" }),
      );
    });
  });
});
