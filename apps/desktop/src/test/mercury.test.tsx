/// <reference types="vite/client" />
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  ConnectStatus,
  GenUiDocument,
  HindsightGraphPayload,
  OAuthAppsSummary,
  OAuthProviderView,
  VaultOverview,
} from "../mercury/api/client";
import * as audio from "../mercury/audio";
import { keep } from "../mercury/kept";
import { type Host, Section } from "../mercury/Section";
import { ConnectionsView } from "../mercury/views/ConnectionsView";
import styles from "../mercury/styles/rain.css?raw";

const MOCK_OVERVIEW: VaultOverview = {
  workspace_path: "/Users/rainmaker/Mercury",
  device_name: "Tony's MacBook Pro",
  manifest: {
    id: "vault-mercury-demo",
    name: "Mercury Brain",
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
      tools: ["links__scan_unlinked", "mercury__remember"],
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
        fx: 350,
        fy: 260,
        meta: "playbook",
      },
      {
        id: "note-rfp",
        kind: "note",
        label: "Frankfurt Bank RFP Strategy",
        path: "Notes/Frankfurt Bank RFP Strategy.md",
        group: "Sales",
        degree: 1,
        fx: 650,
        fy: 340,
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

const MOCK_HINDSIGHT: HindsightGraphPayload = {
  nodes: [
    {
      id: "note:note-dora",
      sourceId: "note-dora",
      sourceKind: "note",
      factType: "world",
      entityType: null,
      label: "DORA Margin Guardrail",
      snippet: "Protect 42% gross margin on regulated EU deals.",
      path: "Notes/DORA Margin Guardrail.md",
      clusterKey: "frankfurt bank",
      clusterLabel: "Frankfurt Bank",
      entities: ["Frankfurt Bank", "DORA Compliance"],
      tags: ["dora", "rfp"],
      degree: 2,
      proofCount: 1,
      confidence: 0.92,
      connectivityHeat: 0.8,
      recencyHeat: 0.9,
      occurredAt: "2026-12-12T00:00:00Z",
      mentionedAt: "2026-12-20T00:00:00Z",
      fx: 340,
      fy: 280,
    },
    {
      id: "obs:frankfurt",
      sourceId: "obs:frankfurt",
      sourceKind: "observation",
      factType: "observation",
      entityType: null,
      label: "Frankfurt Bank Convergence Pattern",
      snippet: "Frankfurt Bank recurs across 3 local memories.",
      path: null,
      clusterKey: "frankfurt bank",
      clusterLabel: "Frankfurt Bank",
      entities: ["Frankfurt Bank"],
      tags: ["banking"],
      degree: 1,
      proofCount: 3,
      confidence: 0.88,
      connectivityHeat: 0.6,
      recencyHeat: 1.0,
      occurredAt: "2026-12-20T00:00:00Z",
      mentionedAt: "2026-12-20T00:00:00Z",
      fx: 420,
      fy: 310,
    },
  ],
  edges: [
    {
      from: "obs:frankfurt",
      to: "note:note-dora",
      linkType: "causal",
      weight: 0.9,
      entityName: "Frankfurt Bank",
      label: "synthesized_from",
    },
  ],
  entities: [
    {
      id: "ent:account:frankfurt_bank",
      canonicalName: "Frankfurt Bank",
      entityType: "Account",
      aliases: [],
      mentionCount: 3,
      coOccurring: ["DORA Compliance"],
      tags: ["banking", "rfp"],
      firstSeen: "2026-12-12T00:00:00Z",
      lastSeen: "2026-12-20T00:00:00Z",
      summary: "Regulated EU banking RFP with 42% margin guardrail.",
      memories: [
        {
          sourceId: "note-rfp",
          sourceKind: "note",
          title: "Frankfurt Bank RFP Strategy",
          factType: "world",
          excerpt: "Apply the DORA Margin Guardrail before final pricing approval.",
          occurredAt: "2026-12-12T00:00:00Z",
        },
      ],
    },
  ],
  observations: [
    {
      id: "obs:frankfurt",
      title: "Frankfurt Bank Convergence Pattern",
      text: "Frankfurt Bank recurs across 3 local memories.",
      clusterKey: "Frankfurt Bank",
      entities: ["Frankfurt Bank"],
      tags: ["banking"],
      proofCount: 3,
      confidence: 0.88,
      basedOn: [],
      updatedAt: "2026-12-20T00:00:00Z",
    },
  ],
  mentalModels: [
    {
      id: "mm:frankfurt",
      name: "Frankfurt Bank — Operating Model",
      domain: "Account",
      summary: "Grounded in 3 local sources with active DORA SLA.",
      confidence: 0.89,
      status: "fresh",
      entities: ["Frankfurt Bank"],
      openRisks: [],
      basedOn: [],
      refreshedAt: "2026-12-20T00:00:00Z",
    },
  ],
  labels: {
    attributes: [
      {
        key: "entity_type",
        description: "Canonical ontology classes",
        kind: "value",
        values: [{ value: "Account", description: "Clients" }],
      },
    ],
    updatedAt: "2026-12-20T00:00:00Z",
  },
  stats: {
    worldCount: 1,
    experienceCount: 0,
    observationCount: 1,
    mentalModelCount: 1,
    entityCount: 1,
    edgeCounts: { causal: 1 },
    lockedNotesExcluded: 0,
    layoutMs: 0.8,
    lastReflectedAt: "2026-12-20T00:00:00Z",
  },
};

const MOCK_OAUTH_PROVIDERS: OAuthProviderView[] = [
  {
    id: "google_gmail",
    name: "Gmail",
    category: "Google Workspace",
    family: "google",
    description: "Sync inbox threads into local Markdown with read-only Gmail OAuth.",
    scopes: ["gmail.readonly"],
    redirectUri: "http://127.0.0.1:47200/api/oauth/google_gmail/callback",
    readyForOneClick: true,
    clientSource: "env",
    connected: false,
    pendingBrowserAuth: false,
    syncedCount: 0,
    paused: false,
    syncIntervalMins: 30,
  },
  {
    id: "google_calendar",
    name: "Google Calendar",
    category: "Google Workspace",
    family: "google",
    description: "Feed Today's live Schedule directly from Google Calendar.",
    scopes: ["calendar.readonly"],
    redirectUri: "http://127.0.0.1:47200/api/oauth/google_calendar/callback",
    readyForOneClick: true,
    clientSource: "env",
    connected: true,
    pendingBrowserAuth: false,
    accountEmail: "tony@mercury.local",
    syncedCount: 6,
    paused: false,
    syncIntervalMins: 30,
  },
];

const MOCK_OAUTH_APPS: OAuthAppsSummary = {
  brokerUrl: null,
  families: [
    {
      family: "google",
      label: "Google (Gmail, Calendar, Drive)",
      configured: true,
      source: "env",
      clientIdHint: "123456…test",
      hasClientSecret: false,
      envVarHint: "MERCURY_GOOGLE_CLIENT_ID",
    },
  ],
};

const MOCK_GENUI: GenUiDocument = {
  id: "genui-1",
  prompt: "Visualize my entire Second Brain",
  title: "Mercury Brain Overview",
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
  vaultPath: "/Users/rainmaker/Mercury",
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
      snippet_json: '{"mcpServers":{"mercury-brain":{"command":"local-brain","args":["mcp"]}}}',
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

type Reply = (init?: RequestInit) => unknown;

/** Answers some requests in its own way for one test. */
function answer(replies: Record<string, Reply>) {
  const usual = vi.mocked(globalThis.fetch).getMockImplementation() as typeof fetch;
  vi.mocked(globalThis.fetch).mockImplementation(async (input, init) => {
    const reply = replies[`${init?.method ?? "GET"} ${String(input)}`];
    if (!reply) return usual(input, init);
    const body = await reply(init);
    return body instanceof Response ? body : makeJsonResponse(body);
  });
}
const PICTURE = { id: "a1", name: "plan.png", mime: "image/png", path: "a1.png", size_bytes: 2048 };
const sent = (path: string) =>
  vi
    .mocked(globalThis.fetch)
    .mock.calls.filter(([url]) => url === path)
    .map(([, init]) => JSON.parse(String(init?.body)));

/** Shows a place in the section. Moving on from there works as it does in the shell. */
function open(route: string) {
  const element = (at: string) => {
    const [view, sub = ""] = at.split("/");
    return <Section view={view} sub={decodeURIComponent(sub)} host={host} />;
  };
  const host = {
    say: vi.fn(),
    alerts: vi.fn(),
    speechSetup: vi.fn(),
    open: vi.fn(),
    go: vi.fn((next: string) => page.rerender(element(next))),
  } satisfies Host;
  const page = render(element(route));
  return host;
}

const MOCK_ALERT_PREFS = {
  enabled: true,
  desktopNotifications: true,
  overdueTaskAlerts: true,
  meetingPrepAlerts: true,
  ontologyDriftAlerts: true,
  connectorNudges: true,
  securityAlerts: true,
  knowledgeBridgeAlerts: true,
  quietHoursEnabled: false,
};

const MOCK_ALERTS = {
  alerts: [
    {
      id: "task:due:task-1",
      severity: "critical",
      category: "task_due",
      sourceApp: "apple_reminders",
      title: "Verify DORA pricing floor",
      detail: "Due today · owner Clara",
      actionLabel: "Complete Now",
      actionKind: "complete_task",
      targetId: "task-1",
      secondaryId: null,
      createdAt: "2026-12-20T00:00:00Z",
    },
    {
      id: "conn:nudge:google_workspace",
      severity: "info",
      category: "connector",
      sourceApp: "google_gmail",
      title: "Connect Gmail & Google Calendar in 1 click",
      detail: "Stream inbox threads and calendar events locally.",
      actionLabel: "Connect Apps",
      actionKind: "open_connections",
      targetId: "google_gmail",
      secondaryId: null,
      createdAt: "2026-12-20T00:00:00Z",
    },
  ],
  unreadCount: 2,
  criticalCount: 1,
  attentionCount: 0,
  dismissedCount: 0,
  snoozedCount: 0,
  preferences: MOCK_ALERT_PREFS,
  evaluatedAt: "2026-12-20T00:00:00Z",
};

describe("Mercury section", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
    keep("meeting.form", "");
    vi.spyOn(window, "open").mockImplementation(() => null);
    // The department server's screens show only where an address is set.
    let enterpriseState: Record<string, unknown> = {
      serverUrl: "https://old.corp.example/bridge",
      connected: false,
      targets: [],
      recentPushes: [],
    };
    let alertsState = structuredClone(MOCK_ALERTS);
    vi.spyOn(globalThis, "fetch").mockImplementation((input, init) => {
      const url = typeof input === "string" ? input : input.toString();
      const method = init?.method ?? "GET";

      if (url === "/api/overview") return makeJsonResponse(MOCK_OVERVIEW);
      if (url === "/api/alerts") return makeJsonResponse(alertsState);
      if (url === "/api/alerts/preferences" && method === "POST") {
        const parsed = init?.body ? JSON.parse(String(init.body)) : MOCK_ALERT_PREFS;
        alertsState = { ...alertsState, preferences: parsed };
        return makeJsonResponse({ ok: true, preferences: parsed, alerts: alertsState });
      }
      if (url.startsWith("/api/alerts/") && url.endsWith("/dismiss") && method === "POST") {
        const id = decodeURIComponent(url.replace("/api/alerts/", "").replace("/dismiss", ""));
        alertsState = {
          ...alertsState,
          alerts: alertsState.alerts.filter((a) => a.id !== id),
          unreadCount: Math.max(0, alertsState.alerts.length - 1),
          dismissedCount: alertsState.dismissedCount + 1,
        };
        return makeJsonResponse({ ok: true, alerts: alertsState });
      }
      if (url.startsWith("/api/alerts/") && url.endsWith("/snooze") && method === "POST") {
        const id = decodeURIComponent(url.replace("/api/alerts/", "").replace("/snooze", ""));
        alertsState = {
          ...alertsState,
          alerts: alertsState.alerts.filter((a) => a.id !== id),
          unreadCount: Math.max(0, alertsState.alerts.length - 1),
          snoozedCount: alertsState.snoozedCount + 1,
        };
        return makeJsonResponse({ ok: true, alerts: alertsState });
      }
      if (url === "/api/hindsight/graph") return makeJsonResponse(MOCK_HINDSIGHT);
      if (url === "/api/hindsight/reflect" && method === "POST") {
        return makeJsonResponse({ ok: true, graph: MOCK_HINDSIGHT });
      }
      if (url === "/api/oauth/providers") {
        return makeJsonResponse({ providers: MOCK_OAUTH_PROVIDERS, apps: MOCK_OAUTH_APPS });
      }
      if (url === "/api/oauth/apps" && method === "POST") {
        return makeJsonResponse({ ok: true, apps: MOCK_OAUTH_APPS });
      }
      if (url === "/api/oauth/apps") return makeJsonResponse(MOCK_OAUTH_APPS);
      if (url === "/api/oauth/google_gmail/start" && method === "POST") {
        return makeJsonResponse({
          ok: true,
          provider: "google_gmail",
          state: "state_123",
          authorizeUrl: "https://accounts.google.com/o/oauth2/v2/auth?client_id=test",
          redirectUri: "http://127.0.0.1:47200/api/oauth/google_gmail/callback",
          launchedBrowser: true,
        });
      }
      if (url === "/api/agent/threads") return makeJsonResponse({ threads: [] });
      if (url === "/api/privacy" && method === "POST") {
        return makeJsonResponse({ ok: true, privacy: JSON.parse(String(init?.body)) });
      }
      if (url === "/api/vault/switch") return makeJsonResponse({ ok: true, overview: MOCK_OVERVIEW });
      if (url === "/api/import/noura") {
        return makeJsonResponse({ ok: true, report: { imported_files: 3, scrubbed_secrets: 1 } });
      }
      if (url === "/api/connect/llm") return makeJsonResponse({ ok: true });
      if (url === "/api/privacy") {
        return makeJsonResponse({ storageMode: "this_mac", modelMode: "on_device_only", mcpSafeAppendOnly: true });
      }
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
        return makeJsonResponse({ ok: true, task: { ...MOCK_OVERVIEW.tasks[0], status: "done" } });
      }
      if (url.includes("/checklist/toggle") && method === "POST") {
        return makeJsonResponse({
          ok: true,
          note: { ...MOCK_OVERVIEW.notes[0], body: "# DORA Guardrail\n\n- [x] Protect 42% gross margin on regulated EU deals." },
        });
      }
      if (url === "/api/connect/status") return makeJsonResponse(MOCK_CONNECT);
      if (url === "/api/connect/tools") return makeJsonResponse({ tools: [{ name: "ask_mind", description: "" }] });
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
      if (url === "/api/search?q=dora") {
        return makeJsonResponse({
          query: "dora",
          engine: "hybrid-rrf",
          elapsedMs: 0.42,
          results: [
            {
              kind: "note",
              id: "note-dora",
              path: "Notes/DORA Margin Guardrail.md",
              title: "DORA Margin Guardrail",
              snippet: "Protect 42% gross margin on regulated EU deals.",
              score: 0.032,
              tags: ["dora"],
            },
          ],
        });
      }
      if (url === "/api/capture/link" && method === "POST") {
        return makeJsonResponse({
          ok: true,
          note: { ...MOCK_OVERVIEW.notes[0], id: "note-link-1", title: "Link: rain.ai", folder: "Inbox" },
          page: { read: false, why: "On-device only is on.", ask: "https://rain.ai/docs" },
          message: "Saved, and searchable.",
        });
      }
      if (url === "/api/capture/page" && method === "POST") {
        return makeJsonResponse({ read: false, why: "The website returned HTTP 403." });
      }
      if (url === "/api/firewall/preview" && method === "POST") {
        return makeJsonResponse({
          ok: true,
          firewall: {
            cleanTitle: "Frankfurt Bid Notes",
            cleanText: "Decision: Hold the 485k EUR deal floor.",
            excludedSegments: [{ line: 3, category: "health", excerpt: "Private: pick up the kids after dentist appointment." }],
            redactedSecrets: ["anthropic_key"],
            blockedBySecrets: true,
            promptThreats: [],
          },
        });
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

  it("opens Today and Recall views with quick capture and live weight sliders", async () => {
    open("tasks/today");
    expect(await screen.findByTestId("lb-today-view")).toBeInTheDocument();
    expect(screen.getByLabelText("Quick capture")).toBeInTheDocument();

    open("graph/recall");
    expect(await screen.findByTestId("lb-recall-view")).toBeInTheDocument();
    expect(screen.getByText(/Recall weights/i)).toBeInTheDocument();
  });

  it("narrows Recall before ranking and keeps the selected filters with the question", async () => {
    answer({ "POST /api/views": () => ({ ok: true }) });
    open("graph/recall");
    const root = within(await screen.findByTestId("lb-recall-view"));
    const select = (label: string, value: string) => fireEvent.change(root.getByLabelText(label), { target: { value } });
    select("Source", "apple_notes");
    expect(root.getByText("DORA Margin Guardrail")).toBeInTheDocument();
    expect(root.queryByText("Frankfurt Bank RFP Strategy")).toBeNull();
    select("Folder", "Sales & Bids");
    expect(root.getByText(/No matching unlocked/)).toBeInTheDocument();
    select("Folder", "Notes");
    select("Tag", "dora");
    select("Updated from", "2026-12-13");
    expect(root.getByText(/No matching unlocked/)).toBeInTheDocument();
    select("Updated from", "2026-12-12");
    select("Updated through", "2026-12-12");
    expect(root.getByText("DORA Margin Guardrail")).toBeInTheDocument();
    select("Search Recall", "dora");
    fireEvent.click(root.getByRole("button", { name: "Save live brief" }));
    await waitFor(() => expect(sent("/api/views")[0]).toEqual({
      title: "dora", prompt: "dora", lens: "brief",
      filters: { source: "apple_notes", folder: "Notes", tag: "dora", from: "2026-12-12", to: "2026-12-12" },
    }));
  });

  it("opens the Living brain, lights what a search finds and remembers the motion setting", async () => {
    open("graph/brain");
    expect(await screen.findByTestId("lb-brain-studio")).toBeInTheDocument();
    expect(screen.getByText("Living brain")).toBeInTheDocument();

    fireEvent.change(screen.getByPlaceholderText(/ask/i), { target: { value: "dora" } });
    expect(await screen.findByText(/^\d+ match(es)?$/)).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Motion"), { target: { value: "reduced" } });
    expect(screen.getByLabelText("Motion")).toHaveValue("reduced");
    expect(localStorage.getItem("mercury:motion")).toBe("reduced");
  });

  it("shows where the vault is, switches it and imports a zip", async () => {
    const host = open("notes/vault");
    expect(await screen.findByText(/on\s+Tony's MacBook Pro/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Export the vault" })).toHaveAttribute("href", "/api/export/noura");
    // The server may want a proof of identity first, and a plain link would only fail.
    const downloads: [string | null, boolean][] = [];
    const asked = () => vi.mocked(globalThis.fetch).mock.calls.some(([url]) => url === "/api/identity/check");
    const clicked = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) {
      downloads.push([this.getAttribute("href"), asked()]);
    });
    fireEvent(screen.getByRole("link", { name: "Export the vault" }), new MouseEvent("click", { bubbles: true, cancelable: true }));
    await waitFor(() => expect(downloads).toEqual([["/api/export/noura", true]]));
    clicked.mockRestore();

    fireEvent.change(screen.getByLabelText("Folder"), { target: { value: "/tmp/other" } });
    fireEvent.click(screen.getByRole("button", { name: "Use this folder" }));
    await waitFor(() => expect(host.say).toHaveBeenCalledWith("Using the vault in /Users/rainmaker/Mercury"));
    expect(globalThis.fetch).toHaveBeenCalledWith(
      "/api/vault/switch",
      expect.objectContaining({ body: JSON.stringify({ path: "/tmp/other" }) }),
    );

    const zip = new File(["PK"], "vault.zip");
    zip.arrayBuffer = () => Promise.resolve(new Uint8Array([80, 75]).buffer);
    fireEvent.change(screen.getByLabelText("Import a zip"), { target: { files: [zip] } });
    await waitFor(() => expect(host.say).toHaveBeenCalledWith("Imported 3 files and removed 1 secrets"));
  });

  it("lists alerts with app logos, runs and dismisses them, and saves what to watch", async () => {
    const host = open("automations/alerts");
    expect(await screen.findByTestId("lb-alert-card-task_due")).toBeInTheDocument();
    expect(screen.getByTestId("lb-alert-card-connector")).toBeInTheDocument();
    expect(document.querySelector('[data-brand-logo="google_gmail"]')).not.toBeNull();
    expect(host.alerts).toHaveBeenCalledWith(expect.objectContaining({ unreadCount: 2 }));

    fireEvent.click(screen.getByRole("button", { name: "Complete Now" }));
    await waitFor(() =>
      expect(globalThis.fetch).toHaveBeenCalledWith("/api/tasks/task-1", expect.objectContaining({ method: "PATCH" })),
    );

    fireEvent.click(screen.getByRole("button", { name: /dismiss connect gmail/i }));
    await waitFor(() => expect(screen.queryByTestId("lb-alert-card-connector")).not.toBeInTheDocument());
    expect(screen.getByRole("button", { name: "Restore 1 hidden" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("switch", { name: /^Meetings/ }));
    await waitFor(() => expect(screen.getByRole("switch", { name: /^Meetings/ })).not.toBeChecked());

    fireEvent.click(screen.getByRole("button", { name: /snooze/i }));
    expect(await screen.findByText("Nothing needs you")).toBeInTheDocument();
  });

  it("turns desktop notifications on only when the system allows them", async () => {
    const ask = vi.fn(async () => "denied");
    vi.stubGlobal("Notification", Object.assign(vi.fn(), { permission: "default", requestPermission: ask }));
    const host = open("automations/alerts");
    const notify = await screen.findByRole("switch", { name: /^Desktop notifications/ });
    expect(notify).not.toBeChecked();
    fireEvent.click(notify);
    await waitFor(() => expect(host.say).toHaveBeenCalledWith(expect.stringContaining("system settings")));
    expect(notify).not.toBeChecked();

    ask.mockImplementation(async () => {
      Object.assign(Notification, { permission: "granted" });
      return "granted";
    });
    fireEvent.click(notify);
    await waitFor(() => expect(notify).toBeChecked());
    expect(sent("/api/alerts/preferences")).toEqual([expect.objectContaining({ desktopNotifications: true })]);
    vi.unstubAllGlobals();
  });

  it("opens Connections from an alert about an account", async () => {
    const host = open("automations/alerts");
    fireEvent.click(await screen.findByRole("button", { name: "Connect Apps" }));
    expect(host.go).toHaveBeenCalledWith("connections");
    expect(await screen.findByTestId("lb-oauth-google_gmail")).toBeInTheDocument();
  });

  it("connects online accounts, shows apps on this Mac and tests the MCP tools", async () => {
    open("connections");
    expect(await screen.findByTestId("lb-oauth-google_gmail")).toBeInTheDocument();
    expect(document.querySelector('[data-brand-logo="google_gmail"]')).not.toBeNull();

    fireEvent.click(screen.getByRole("button", { name: /connect gmail/i }));
    await waitFor(() => {
      expect(globalThis.fetch).toHaveBeenCalledWith(
        "/api/oauth/google_gmail/start",
        expect.objectContaining({ method: "POST" }),
      );
    });

    fireEvent.click(screen.getByRole("tab", { name: /on this mac/i }));
    expect(await screen.findByText("Apple Notes")).toBeInTheDocument();
    expect(document.querySelector('[data-brand-logo="apple_notes"]')).not.toBeNull();

    fireEvent.click(screen.getByRole("tab", { name: /ai apps/i }));
    expect(await screen.findByText("Claude Desktop")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Show tools for assistants" }));
    await waitFor(() => {
      expect(screen.getByText(/ask_mind/i)).toBeInTheDocument();
    });
  });

  it("keeps a typed folder while another connector changes, and lets a sign-in be opened again", async () => {
    answer({
      "PATCH /api/connectors/imessage": () => ({ ok: true }),
      "GET /api/oauth/providers": () => ({
        providers: MOCK_OAUTH_PROVIDERS.map((p) => ({ ...p, pendingBrowserAuth: true })),
        apps: MOCK_OAUTH_APPS,
      }),
    });
    const host = open("connections/mac");
    const folder = await screen.findByLabelText("Obsidian Vault path");
    fireEvent.change(folder, { target: { value: "/Users/rainmaker/Second" } });
    fireEvent.click(within(screen.getByTestId("lb-connector-imessage")).getByRole("button", { name: "Pause" }));
    await waitFor(() => expect(host.say).toHaveBeenCalledWith(expect.stringContaining("Paused")));
    expect(folder).toHaveValue("/Users/rainmaker/Second");

    fireEvent.click(screen.getByRole("tab", { name: /online accounts/i }));
    fireEvent.click(within(await screen.findByTestId("lb-oauth-google_gmail")).getByRole("button", { name: "Open the sign-in page again" }));
    await waitFor(() => expect(sent("/api/oauth/google_gmail/start")).toHaveLength(1));
  });

  it("opens the tab of Connections that its address names", async () => {
    open("connections/mcp");
    expect(await screen.findByText("Claude Desktop")).toBeInTheDocument();
  });

  it("lists the tools for assistants without a client key", async () => {
    open("connections/mcp");
    fireEvent.click(await screen.findByRole("button", { name: "Show tools for assistants" }));
    expect(await screen.findByText("ask_mind")).toBeInTheDocument();
    expect(vi.mocked(globalThis.fetch).mock.calls.some(([url]) => url === "/mcp")).toBe(false);
  });

  it("keeps the on-device lock and the model in Connections", async () => {
    const host = open("connections/models");
    const lock = await screen.findByRole("switch", { name: /^On-device only/ });
    expect(lock).toBeChecked();
    fireEvent.click(lock);
    await waitFor(() => expect(lock).not.toBeChecked());
    expect(await screen.findByText("Ollama: running, 1 model")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Runs on"), { target: { value: "ollama" } });
    expect([...document.querySelectorAll("#mind-models option")].map((el) => el.getAttribute("value"))).toEqual(["llama3.2"]);
    fireEvent.change(screen.getByLabelText("Runs on"), { target: { value: "custom" } });
    expect(screen.getByLabelText("Address")).toHaveValue("");
    fireEvent.change(screen.getByLabelText("Runs on"), { target: { value: "ollama" } });
    expect(screen.getByLabelText("Address")).toHaveValue("http://127.0.0.1:11434");
    fireEvent.change(screen.getByLabelText("Model"), { target: { value: "qwen2.5:1.5b" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(host.say).toHaveBeenCalledWith("Model saved"));
    const sent = vi.mocked(globalThis.fetch).mock.calls.find(([url]) => String(url).endsWith("/api/connect/llm"));
    const body = JSON.parse(String(sent?.[1]?.body));
    expect(body).toMatchObject({ provider: "ollama", model: "qwen2.5:1.5b" });
    // What the form was filled with is not sent back as if the person had typed it.
    expect(body).not.toHaveProperty("endpoint");
  });

  it("sends the address of a model only when the person typed it", async () => {
    open("connections/models");
    fireEvent.change(await screen.findByLabelText("Runs on"), { target: { value: "custom" } });
    fireEvent.change(screen.getByLabelText("Address"), { target: { value: "http://127.0.0.1:9/v1" } });
    fireEvent.change(screen.getByLabelText("Model"), { target: { value: "m" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => {
      const sent = vi.mocked(globalThis.fetch).mock.calls.find(([url]) => String(url).endsWith("/api/connect/llm"));
      expect(JSON.parse(String(sent?.[1]?.body))).toMatchObject({ endpoint: "http://127.0.0.1:9/v1" });
    });
  });

  it("saves the sign-in client of a provider", async () => {
    const host = open("connections/sign-in");
    expect(await screen.findByLabelText("Client ID")).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Client ID"), { target: { value: "client-1" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(host.say).toHaveBeenCalledWith("Sign-in setup saved"));
    expect(screen.getByLabelText("Client ID")).toHaveValue("");
  });

  it("captures a link and answers a question with citations", async () => {
    const host = open("graph/ask");
    expect(await screen.findByText("Ask about your work")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("tab", { name: /link/i }));
    fireEvent.change(screen.getByTestId("lb-capture-link-url"), {
      target: { value: "https://rain.ai/docs" },
    });
    fireEvent.click(screen.getByTestId("lb-capture-link-btn"));
    await waitFor(() => {
      expect(globalThis.fetch).toHaveBeenCalledWith(
        "/api/capture/link",
        expect.objectContaining({ method: "POST" }),
      );
    });

    await waitFor(() => expect(host.say).toHaveBeenCalledWith('Saved link "Link: rain.ai" in Inbox. The website returned HTTP 403.'));

    fireEvent.change(screen.getByTestId("lb-mind-ask-input"), {
      target: { value: "What is our DORA floor?" },
    });
    fireEvent.click(screen.getByTestId("lb-mind-ask-submit"));

    expect(await screen.findByText(/Protect 42% gross margin/i)).toBeInTheDocument();
    expect(screen.getByText(/returned 1 match/i)).toBeInTheDocument();
    expect(screen.queryByText(/search_local_mind/i)).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "New chat" }));
    expect(screen.queryByText(/returned 1 match/i)).not.toBeInTheDocument();
    expect(screen.getByTestId("lb-mind-ask-input")).toHaveFocus();
  });

  it("draws the knowledge graph, its entities and ontology, and reflects", async () => {
    open("graph");
    expect(await screen.findByTestId("lb-graph-view")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Mind graph" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("tab", { name: /names and labels/i }));
    expect(await screen.findByText("Labels")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("lb-hindsight-reflect-btn"));
    await waitFor(() => {
      expect(globalThis.fetch).toHaveBeenCalledWith(
        "/api/hindsight/reflect",
        expect.objectContaining({ method: "POST" }),
      );
    });
  });

  it("previews the firewall, connects, pulls skills and asks before sending a note", async () => {
    const host = open("enterprise");
    expect(await screen.findByTestId("lb-enterprise-cloud-card")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Enterprise Brain" })).toBeInTheDocument();
    expect(await screen.findByTestId("lb-local-firewall-sandbox")).toBeInTheDocument();
    expect(await screen.findByText(/Blocked secrets: anthropic_key/i)).toBeInTheDocument();

    // The address already set here; the person can type another.
    const address = screen.getByPlaceholderText("https://your-company-server/bridge");
    expect(address).toHaveValue("https://old.corp.example/bridge");
    fireEvent.change(address, { target: { value: "https://brain.corp.example/bridge" } });
    fireEvent.change(screen.getByLabelText("Access token"), {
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

    act(() => host.go("notes"));
    fireEvent.click(await screen.findByTestId("lb-notes-push-enterprise-btn"));
    expect(await screen.findByTestId("lb-enterprise-push-modal")).toHaveAttribute("open");
    expect(await screen.findByTestId("lb-firewall-preview")).toBeInTheDocument();
    expect(screen.getByText(/knee checkup/i)).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("lb-enterprise-confirm-btn"));
    expect(await screen.findByTestId("lb-enterprise-push-done")).toBeInTheDocument();
    expect(screen.getByText(/Waiting for review/i)).toBeInTheDocument();
  });

  it("ticks a checklist in Notes and puts the open note in the address", async () => {
    const host = open("notes");
    expect(await screen.findByTestId("lb-notes-studio")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("lb-notes-preview-toggle"));
    fireEvent.click(await screen.findByRole("checkbox"));
    await waitFor(() => {
      expect(globalThis.fetch).toHaveBeenCalledWith(
        "/api/notes/note-dora/checklist/toggle",
        expect.objectContaining({ method: "POST" }),
      );
    });

    fireEvent.click(document.querySelector(".note-list-card") as HTMLElement);
    expect(host.open).toHaveBeenCalledWith("note-dora");
  });

  it("shows the risks of the meeting in the address", async () => {
    open("meetings/open:mtg-1");
    expect(await screen.findByTestId("lb-meetings-view")).toBeInTheDocument();
    expect(screen.getByText("German legal review timing")).toBeInTheDocument();
  });

  it("hides a closed dialog, so that closing it returns the focus, and never hides the folders", () => {
    // jsdom has no layout. These are the two rules that a browser check showed to matter.
    expect(styles).toMatch(/\.modal:not\(\[open\]\) \{\s*display: none/);
    expect(styles).toMatch(/\.apple-pane-folders > \* \{\s*flex-shrink: 0/);
    expect(styles).not.toMatch(/\.apple-pane-folders \{[^}]*display: none/);
  });

  it("saves a draft of Ask only when a person says so", async () => {
    const draft = { kind: "note", title: "Gate code", body: "Gate code", state: "open" };
    const reply = { id: "m2", role: "assistant", text: "Draft note: **Gate code**. Not saved yet.", createdAt: "2026-12-20T00:00:00Z", citations: [], toolCalls: [], drafts: [draft] };
    const thread = { id: "chat_d", title: "Gate", updatedAt: "2026-12-20T00:00:00Z", messages: [reply] };
    const path = "/api/agent/threads/chat_d/messages/m2/drafts/0";
    answer({
      "POST /api/agent/ask": () => ({ ok: true, thread, reply }),
      [`POST ${path}`]: () => ({ ok: true, thread: { ...thread, messages: [{ ...reply, drafts: [{ ...draft, state: "saved" }] }] } }),
    });
    open("graph/ask");
    fireEvent.change(await screen.findByTestId("lb-mind-ask-input"), { target: { value: "Remember that the gate code is 4" } });
    fireEvent.click(screen.getByTestId("lb-mind-ask-submit"));
    const card = await screen.findByRole("group", { name: "Draft note: Gate code" });
    expect(within(card).getByRole("button", { name: "Discard" })).toBeInTheDocument();
    expect(sent(path)).toHaveLength(0);
    fireEvent.click(within(card).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(screen.queryByRole("group", { name: "Draft note: Gate code" })).toBeNull());
    expect(sent(path)).toHaveLength(1);
  });

  it("keeps the next question typed while the last one is answered", async () => {
    let finish = () => {};
    const usual = await (await fetch("/api/agent/ask", { method: "POST" })).json();
    vi.mocked(globalThis.fetch).mockClear();
    answer({
      "POST /api/agent/ask": async () => {
        await new Promise<void>((resolve) => {
          finish = resolve;
        });
        return usual;
      },
    });
    const host = open("graph/ask");
    const box = () => screen.getByTestId("lb-mind-ask-input");
    await screen.findByTestId("lb-mind-ask-input");
    fireEvent.change(box(), { target: { value: "What is due?" } });
    fireEvent.click(screen.getByTestId("lb-mind-ask-submit"));
    await waitFor(() => expect(sent("/api/agent/ask")).toHaveLength(1));
    fireEvent.change(box(), { target: { value: "And next week?" } });
    finish();
    await screen.findByText(/Grounded answer/);
    expect(box()).toHaveValue("And next week?");

    // An answer that arrives while another page is open still clears its own question.
    fireEvent.click(screen.getByTestId("lb-mind-ask-submit"));
    await waitFor(() => expect(sent("/api/agent/ask")).toHaveLength(2));
    act(() => host.go("notes"));
    await act(async () => finish());
    act(() => host.go("graph/ask"));
    expect(box()).toHaveValue("");
  });

  it("keeps the new question and the start of its answer in view, and shortens long source names", async () => {
    const long = "Minutes of the long planning meeting about moving every team to the new floor next spring";
    const asked = { id: "q1", role: "user", text: "When do we move?", createdAt: "2026-12-20T00:00:00Z", citations: [], toolCalls: [] };
    const reply = { id: "a1", role: "assistant", text: "We move in spring.", createdAt: "2026-12-20T00:00:00Z", citations: [{ index: 1, kind: "note", id: "n1", title: long, source: "Notes/Move.md", excerpt: "spring" }], toolCalls: [] };
    const thread = { id: "chat_s", title: "Move", updatedAt: "2026-12-20T00:00:00Z", messages: [asked, reply] };
    answer({ "POST /api/agent/ask": () => ({ ok: true, thread, reply }) });
    const scrolled: [string, unknown][] = [];
    const before = Element.prototype.scrollIntoView;
    Element.prototype.scrollIntoView = function (this: Element, how?: boolean | ScrollIntoViewOptions) {
      scrolled.push([this.textContent ?? "", how]);
    };
    try {
      open("graph/ask");
      fireEvent.change(await screen.findByTestId("lb-mind-ask-input"), { target: { value: asked.text } });
      fireEvent.click(screen.getByTestId("lb-mind-ask-submit"));
      await screen.findByText("We move in spring.");
      // The question goes last, so it stays in view when both do not fit. Nothing else is scrolled.
      await waitFor(() => expect(scrolled.length).toBeGreaterThanOrEqual(2));
      const [answered, question] = scrolled.slice(-2);
      expect(answered[0]).toContain("We move in spring.");
      expect(question[0]).toContain(asked.text);
      expect(scrolled.every(([text, how]) => text !== "" && JSON.stringify(how) === '{"block":"nearest"}')).toBe(true);
      expect(screen.getByRole("button", { name: `[1] ${long}` })).toHaveStyle({ maxWidth: "100%", textOverflow: "ellipsis" });
    } finally {
      Element.prototype.scrollIntoView = before;
    }
  });

  it("shows the start of a long conversation title", async () => {
    const title = "When does the harbour lease of the northern quay end this year?";
    answer({ "GET /api/agent/threads": () => ({ threads: [{ id: "chat_1", title, updatedAt: "2026-12-20T00:00:00Z", messages: [] }] }) });
    open("graph/ask");
    // The shell centres the words of a button, which would cut both ends.
    expect(await screen.findByRole("button", { name: title })).toHaveStyle({ display: "block", textOverflow: "ellipsis" });
  });

  it("draws the canvas from the vault", async () => {
    open("graph/canvas");
    expect(await screen.findByText("Mercury Brain Overview")).toBeInTheDocument();
  });

  it("shows tasks and automations", async () => {
    const host = open("tasks");
    expect(await screen.findByText("Verify DORA pricing floor")).toBeInTheDocument();
    act(() => host.go("automations"));
    expect(await screen.findByRole("region", { name: "Run history" })).toBeInTheDocument();
  });

  it("shows the files of an automation as they are now, and closes them with it", async () => {
    let orbs = MOCK_OVERVIEW.orbs;
    answer({
      "GET /api/overview": () => ({ ...MOCK_OVERVIEW, orbs }),
      "PATCH /api/orbs/orb-weaver": () => {
        orbs = [{ ...orbs[0], memory_md: "- Learned something new" }];
        return { ok: true };
      },
      "DELETE /api/orbs/orb-weaver": () => {
        orbs = [];
        return { ok: true };
      },
    });
    open("automations");
    fireEvent.click(await screen.findByRole("button", { name: /Show files/ }));
    const files = screen.getByRole("region", { name: "Automation files" });
    fireEvent.click(screen.getByRole("button", { name: "Pause" }));
    await waitFor(() => expect(files).toHaveTextContent("Learned something new"));
    fireEvent.click(screen.getByRole("button", { name: "Delete Graph Weaver" }));
    await waitFor(() => expect(files).not.toBeInTheDocument());
  });

  it("asks in plain words when an automation runs, and says so on its card", async () => {
    let orbs = MOCK_OVERVIEW.orbs;
    answer({
      "GET /api/overview": () => ({ ...MOCK_OVERVIEW, orbs }),
      "POST /api/orbs": (init) => {
        orbs = [{ ...orbs[0], id: "orb-week", name: "Weekly check", triggers: JSON.parse(String(init?.body)).triggers }];
        return { ok: true, orb: orbs[0] };
      },
    });
    open("automations");
    expect(await screen.findByText("On · every 30 minutes")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "New automation" }));
    expect(screen.queryByText(/not used yet|\* \* \*/)).not.toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Automation name"), { target: { value: "Weekly check" } });
    fireEvent.change(screen.getByLabelText("When it runs"), { target: { value: "4" } });
    fireEvent.change(screen.getByLabelText("Day"), { target: { value: "1" } });
    fireEvent.change(screen.getByLabelText("Time"), { target: { value: "09:30" } });
    fireEvent.click(screen.getByRole("button", { name: "Create automation" }));
    expect(await screen.findByText("On · every Monday at 09:30")).toBeInTheDocument();
    expect(sent("/api/orbs")).toMatchObject([{ name: "Weekly check", triggers: ["schedule 30 9 * * 1"] }]);
  });

  it("lists schedules beside automations and hands one to an agent, which pauses it", async () => {
    let orbs = MOCK_OVERVIEW.orbs;
    answer({
      "GET /api/overview": () => ({ ...MOCK_OVERVIEW, orbs }),
      "PATCH /api/orbs/orb-weaver": () => {
        orbs = [{ ...orbs[0], paused: true }];
        return { ok: true };
      },
    });
    const openSchedule = vi.fn();
    const handOver = vi.fn((_: { name: string; prompt: string; timing: string }, done: (enabled: boolean) => void) => done(true));
    const schedules = () => [{ id: "s1", name: "Morning brief", who: "Scout", state: "Waiting" }];
    const host = { say: vi.fn(), alerts: vi.fn(), speechSetup: vi.fn(), open: vi.fn(), go: vi.fn(), schedules, openSchedule, handOver };
    render(<Section view="automations" sub="" host={host} />);
    const row = await screen.findByRole("article", { name: "Schedule Morning brief" });
    expect(row).toHaveTextContent("Waiting");
    expect(row).toHaveTextContent("A schedule of Scout.");
    fireEvent.click(screen.getByRole("button", { name: "Open Morning brief" }));
    expect(openSchedule).toHaveBeenCalledWith("s1");
    fireEvent.click(screen.getByRole("button", { name: /Give to an agent/ }));
    expect(handOver.mock.calls[0][0]).toMatchObject({ name: "Graph Weaver", prompt: "Surface unlinked note mentions across the vault.", timing: "schedule */30 * * * *" });
    await waitFor(() => expect(sent("/api/orbs/orb-weaver")).toEqual([{ paused: true }]));
    expect(await screen.findByText("Paused · every 30 minutes")).toBeInTheDocument();
  });

  it("keeps an automation running when the schedule is switched off, and keeps event ones", async () => {
    const orb = MOCK_OVERVIEW.orbs[0];
    answer({ "GET /api/overview": () => ({ ...MOCK_OVERVIEW, orbs: [orb, { ...orb, id: "orb-event", name: "On new notes", triggers: ["event note.created"] }] }) });
    const handOver = vi.fn((_: unknown, done: (enabled: boolean) => void) => done(false));
    const host = { say: vi.fn(), alerts: vi.fn(), speechSetup: vi.fn(), open: vi.fn(), go: vi.fn(), schedules: () => [], openSchedule: vi.fn(), handOver };
    render(<Section view="automations" sub="" host={host} />);
    await screen.findByText("On new notes");
    // A schedule runs by the clock, so one that waits for an event is not offered.
    expect(screen.getAllByRole("button", { name: /Give to an agent/ })).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: /Give to an agent/ }));
    expect(host.say).toHaveBeenCalledWith("Graph Weaver keeps running, because the new schedule is switched off.");
    expect(sent("/api/orbs/orb-weaver")).toEqual([]);
  });

  it("says why an automation could not be paused or removed", async () => {
    const host = open("automations");
    const pause = await screen.findByRole("button", { name: "Pause" });
    vi.mocked(globalThis.fetch).mockImplementation(() =>
      Promise.resolve(new Response(JSON.stringify({ error: "The file is read only." }), { status: 500 })),
    );
    fireEvent.click(pause);
    await waitFor(() => expect(host.say).toHaveBeenCalledWith("The file is read only."));
    fireEvent.click(screen.getByRole("button", { name: "Delete Graph Weaver" }));
    await waitFor(() => expect(host.say).toHaveBeenCalledTimes(2));
    expect(host.say).not.toHaveBeenCalledWith("Removed Orb Graph Weaver");
  });

  it("sends the local header, and says why the vault could not be read", async () => {
    vi.mocked(globalThis.fetch).mockImplementation(() =>
      Promise.resolve(new Response(JSON.stringify({ detail: "Sign in first." }), { status: 401 })),
    );
    open("notes");
    expect(await screen.findByRole("alert")).toHaveTextContent("Sign in first.");
    expect(globalThis.fetch).toHaveBeenCalledWith(
      "/api/overview",
      expect.objectContaining({ headers: expect.objectContaining({ "X-Mercury": "local" }) }),
    );
  });

  describe("a note being written", () => {
    const [note, ...others] = MOCK_OVERVIEW.notes;
    const page = () => screen.getByPlaceholderText(/Write here/);
    const write = (body: string) => fireEvent.change(page(), { target: { value: body } });
    let stored = note;

    beforeEach(() => {
      stored = note;
      answer({ "GET /api/overview": () => ({ ...MOCK_OVERVIEW, notes: [stored, ...others] }) });
    });

    it("keeps excluded notes editable while removing them from Recall", async () => {
      answer({
        "POST /api/notes/note-dora/recall": (init) => {
          const { excluded } = JSON.parse(String(init?.body));
          stored = { ...note, properties: { exclude_from_recall: String(excluded) } };
          return { ok: true, note: stored };
        },
      });
      const host = open("notes");
      const toggle = await screen.findByRole("switch", { name: "Exclude from Recall" });
      fireEvent.click(toggle);
      await waitFor(() => expect(toggle).toBeChecked());
      expect(page()).toHaveValue(note.body);
      act(() => host.go("graph/recall"));
      const root = within(await screen.findByTestId("lb-recall-view"));
      expect(root.queryByText(note.title)).toBeNull();
      act(() => host.go("notes"));
      const again = await screen.findByRole("switch", { name: "Exclude from Recall" });
      expect(again).toBeChecked();
      fireEvent.click(again);
      await waitFor(() => expect(again).not.toBeChecked());
      expect(sent("/api/notes/note-dora/recall")).toEqual([{ excluded: true }, { excluded: false }]);
    });

    it("keeps its words when the note changes on disk, and while another page is open", async () => {
      answer({
        "POST /api/notes/note-dora/pin": () => {
          stored = { ...note, pinned: !note.pinned, updated: "2026-12-21T00:00:00Z" };
          return { ok: true, note: stored };
        },
      });
      const host = open("notes");
      await screen.findByTestId("lb-notes-studio");
      write("Half a thought");
      expect(screen.getByText(/Unsaved changes/)).toBeInTheDocument();
      fireEvent.click(screen.getByRole("button", { name: /^(Pin|Unpin) note$/ }));
      await screen.findByRole("button", { name: note.pinned ? "Pin note" : "Unpin note" });
      expect(page()).toHaveValue("Half a thought");

      act(() => host.go("tasks"));
      act(() => host.go("notes"));
      expect(page()).toHaveValue("Half a thought");

      fireEvent.click(screen.getByRole("button", { name: "Discard" }));
      fireEvent.click(screen.getByRole("button", { name: "Yes, discard it" }));
      expect(page()).toHaveValue(note.body);
      expect(screen.queryByText(/Unsaved changes/)).not.toBeInTheDocument();
    });

    it("stays open when another note moves to the top of the list", async () => {
      let notes = [note, ...others];
      answer({
        "GET /api/overview": () => ({ ...MOCK_OVERVIEW, notes }),
        "POST /api/notes/note-dora/pin": () => {
          notes = [...others, { ...note, pinned: false }];
          return { ok: true, note: notes.at(-1) };
        },
      });
      open("notes");
      fireEvent.click(await screen.findByRole("button", { name: "Unpin note" }));
      await screen.findByRole("button", { name: "Pin note" });
      expect(screen.getByPlaceholderText("Note title…")).toHaveValue(note.title);
    });

    it("shows a link to a note that does not exist as text", async () => {
      stored = { ...note, body: "See [[Frankfurt Bank RFP Strategy]] and [[Nowhere]]." };
      open("notes");
      fireEvent.click(await screen.findByTestId("lb-notes-preview-toggle"));
      const shown = within(screen.getByTestId("lb-notes-interactive-preview"));
      expect(shown.getByRole("button", { name: "Frankfurt Bank RFP Strategy" })).toBeInTheDocument();
      expect(shown.getByText("Nowhere").tagName).toBe("SPAN");
    });

    it("says when saving took a key out of the words", async () => {
      answer({ "POST /api/notes": () => ({ ok: true, note: { ...note, body: "Key [REDACTED:API_KEY]" } }) });
      const host = open("notes");
      await screen.findByTestId("lb-notes-studio");
      write("Key sk-something-secret");
      fireEvent.click(screen.getByRole("button", { name: "Save" }));
      await waitFor(() => expect(host.say).toHaveBeenCalledWith(expect.stringContaining("was not kept")));
    });

    it("removes a lock without a file only once the person gives it up", async () => {
      stored = { ...note, locked: true, body: "[Locked Note]" };
      const error = "These files could not be opened: a.txt. The note stays locked.";
      answer({
        "POST /api/notes/note-dora/unlock": (init) =>
          JSON.parse(String(init?.body)).giveUp === error
            ? { ok: true, note: { ...note, locked: false } }
            : new Response(JSON.stringify({ error }), { status: 409, headers: { "Content-Type": "application/json" } }),
      });
      open("notes");
      fireEvent.click(await screen.findByTestId("lb-unlock-note-btn"));
      fireEvent.change(screen.getByPlaceholderText(/Passphrase/), { target: { value: "open sesame now" } });
      expect(screen.queryByRole("checkbox", { name: /give up these files/ })).not.toBeInTheDocument();
      fireEvent.click(screen.getByRole("checkbox", { name: /Remove lock permanently/ }));
      fireEvent.click(screen.getByRole("button", { name: "Unlock" }));
      fireEvent.click(await screen.findByRole("checkbox", { name: /give up these files/ }));
      fireEvent.click(screen.getByRole("button", { name: "Unlock" }));
      await waitFor(() => expect(sent("/api/notes/note-dora/unlock")[1]).toMatchObject({ giveUp: error }));
    });

    it("asks for the tick again after any failure", async () => {
      stored = { ...note, locked: true, body: "[Locked Note]" };
      let error = "These files could not be opened: a.txt. The note stays locked.";
      answer({
        "POST /api/notes/note-dora/unlock": () =>
          new Response(JSON.stringify({ error }), { status: 409, headers: { "Content-Type": "application/json" } }),
      });
      open("notes");
      fireEvent.click(await screen.findByTestId("lb-unlock-note-btn"));
      fireEvent.change(screen.getByPlaceholderText(/Passphrase/), { target: { value: "open sesame now" } });
      fireEvent.click(screen.getByRole("checkbox", { name: /Remove lock permanently/ }));
      fireEvent.click(screen.getByRole("button", { name: "Unlock" }));
      fireEvent.click(await screen.findByRole("checkbox", { name: /give up these files/ }));
      // As a mistyped passphrase, which takes the box away.
      const first = error;
      error = "Incorrect passphrase";
      fireEvent.click(screen.getByRole("button", { name: "Unlock" }));
      await screen.findByText("Incorrect passphrase");
      error = first;
      fireEvent.click(screen.getByRole("button", { name: "Unlock" }));
      expect(await screen.findByRole("checkbox", { name: /give up these files/ })).not.toBeChecked();
      expect(sent("/api/notes/note-dora/unlock").at(-1)).not.toHaveProperty("giveUp");
    });

    it("keeps the window open to name the copies a lock left readable", async () => {
      const warning = "Readable copies remain in the vault, which Mercury does not change: Notes/Plan 2.md.";
      answer({ "POST /api/notes/note-dora/lock": () => ({ ok: true, note: { ...note, locked: true }, warning }) });
      open("notes");
      await screen.findByTestId("lb-notes-studio");
      fireEvent.click(screen.getByRole("button", { name: "Lock note" }));
      const form = within(screen.getByRole("dialog", { name: "Lock note" }));
      for (const box of [/Passphrase/, "Type it again"])
        fireEvent.change(form.getByPlaceholderText(box), { target: { value: "open sesame now" } });
      fireEvent.click(form.getByRole("button", { name: "Lock note" }));
      expect(await form.findByRole("alert")).toHaveTextContent("Notes/Plan 2.md");
    });

    it("starts a new note empty, with no task of its own in it", async () => {
      open("notes");
      await screen.findByTestId("lb-notes-studio");
      fireEvent.click(screen.getByTestId("lb-new-note-btn"));
      expect(page()).toHaveValue("");
    });

    it("keeps the words typed while it is being saved", async () => {
      let finish = () => {};
      answer({
        "POST /api/notes": async (init) => {
          stored = { ...note, body: JSON.parse(String(init?.body)).body, updated: "2026-12-21T00:00:00Z" };
          await new Promise<void>((resolve) => {
            finish = resolve;
          });
          return { ok: true, note: stored };
        },
      });
      const host = open("notes");
      await screen.findByTestId("lb-notes-studio");
      write("First");
      fireEvent.click(screen.getByRole("button", { name: "Save" }));
      await waitFor(() => expect(sent("/api/notes")).toHaveLength(1));
      write("First and second");
      finish();
      await waitFor(() => expect(host.open).toHaveBeenCalledWith("note-dora"));
      expect(page()).toHaveValue("First and second");
      expect(screen.getByText(/Unsaved changes/)).toBeInTheDocument();
      fireEvent.click(screen.getByRole("button", { name: "Discard" }));
      fireEvent.click(screen.getByRole("button", { name: "Yes, discard it" }));
      expect(page()).toHaveValue("First");
    });

    it("leaves the person where they went while it was being saved", async () => {
      let finish = () => {};
      answer({
        "POST /api/notes": async () => {
          await new Promise<void>((resolve) => {
            finish = resolve;
          });
          return { ok: true, note };
        },
      });
      const host = open("notes");
      await screen.findByTestId("lb-notes-studio");
      write("First");
      fireEvent.click(screen.getByRole("button", { name: "Save" }));
      await waitFor(() => expect(sent("/api/notes")).toHaveLength(1));
      act(() => host.go(`notes/open:${others[0].id}`));
      expect(page()).toHaveValue(others[0].body);
      finish();
      await waitFor(() => expect(screen.getByRole("button", { name: "Save" })).toBeEnabled());
      expect(host.open).not.toHaveBeenCalled();
      expect(page()).toHaveValue(others[0].body);
    });

    it("saves with the version the writing began from, and asks before writing over a newer one", async () => {
      stored = { ...note, version: 3 };
      const newer = { ...note, version: 4, body: "Changed somewhere else" };
      answer({
        "POST /api/notes": (init) => {
          const sentNote = JSON.parse(String(init?.body));
          if (sentNote.version !== stored.version) {
            return new Response(JSON.stringify({ detail: "This note changed. Refresh and try again." }), { status: 409 });
          }
          stored = { ...stored, body: sentNote.body, version: (stored.version ?? 0) + 1 };
          return { ok: true, note: stored };
        },
      });
      open("notes");
      await screen.findByTestId("lb-notes-studio");
      write("My words");
      stored = newer;
      fireEvent.click(screen.getByRole("button", { name: "Save" }));
      const mine = await screen.findByRole("button", { name: "Save mine over it" });
      expect(sent("/api/notes")[0].version).toBe(3);
      expect(page()).toHaveValue("My words");
      fireEvent.click(mine);
      await waitFor(() => expect(sent("/api/notes")[1].version).toBe(4));
      await waitFor(() => expect(screen.queryByText(/Unsaved changes/)).not.toBeInTheDocument());
      expect(screen.queryByRole("button", { name: "Save mine over it" })).not.toBeInTheDocument();

      write("Second try");
      stored = { ...newer, version: 9 };
      fireEvent.click(screen.getByRole("button", { name: "Save" }));
      fireEvent.click(await screen.findByRole("button", { name: "Discard mine" }));
      fireEvent.click(screen.getByRole("button", { name: "Yes, discard it" }));
      expect(page()).toHaveValue(newer.body);
    });

    it("shows an attached picture inside the window", async () => {
      stored = { ...note, attachments: [{ ...PICTURE }] };
      open("notes");
      fireEvent.click(await screen.findByRole("button", { name: "plan.png" }));
      const viewer = within(screen.getByRole("dialog", { name: "plan.png" }));
      expect(viewer.getByRole("img", { name: "plan.png" })).toHaveAttribute("src", "/api/notes/note-dora/attachments/a1");
      fireEvent.click(viewer.getByRole("button", { name: "Close" }));
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });

    it("ticks a box in unsaved words without saving them", async () => {
      open("notes");
      await screen.findByTestId("lb-notes-studio");
      write("```\n- [ ] code\n```\n- [ ] one\n- [x] two");
      fireEvent.click(screen.getByTestId("lb-notes-preview-toggle"));
      fireEvent.click(screen.getAllByRole("checkbox")[0]);
      fireEvent.click(screen.getByRole("tab", { name: "Edit" }));
      expect(page()).toHaveValue("```\n- [ ] code\n```\n- [x] one\n- [x] two");
      expect(sent("/api/notes/note-dora/checklist/toggle")).toEqual([]);
      fireEvent.click(screen.getByRole("button", { name: "Discard" }));
      fireEvent.click(screen.getByRole("button", { name: "Yes, discard it" }));
    });

    it("locks only once the new passphrase was typed the same way twice", async () => {
      answer({ "POST /api/notes/note-dora/lock": () => ({ ok: true, note: { ...note, locked: true } }) });
      open("notes");
      await screen.findByTestId("lb-notes-studio");
      fireEvent.click(screen.getByRole("button", { name: "Lock note" }));
      const form = within(screen.getByRole("dialog", { name: "Lock note" }));
      const lock = form.getByRole("button", { name: "Lock note" });
      fireEvent.change(form.getByPlaceholderText(/Passphrase/), { target: { value: "open sesame now" } });
      expect(lock).toBeDisabled();
      fireEvent.change(form.getByPlaceholderText("Type it again"), { target: { value: "open sesami" } });
      expect(form.getByRole("status")).toHaveTextContent("The two passphrases are different.");
      fireEvent.keyDown(form.getByPlaceholderText("Type it again"), { key: "Enter" });
      expect(sent("/api/notes/note-dora/lock")).toEqual([]);
      fireEvent.change(form.getByPlaceholderText("Type it again"), { target: { value: "open sesame now" } });
      fireEvent.click(lock);
      await waitFor(() => expect(sent("/api/notes/note-dora/lock")).toEqual([{ passphrase: "open sesame now" }]));
    });

    it("says in its window which file a lock left readable, and shows the note as locked", async () => {
      const error = "The note is locked, but this is still readable: Attachments/plan.png (another note uses it).";
      answer({
        "POST /api/notes/note-dora/lock": () => {
          stored = { ...note, locked: true, body: "[Locked Note]" };
          return new Response(JSON.stringify({ error }), { status: 409, headers: { "Content-Type": "application/json" } });
        },
      });
      open("notes");
      await screen.findByTestId("lb-notes-studio");
      fireEvent.click(screen.getByRole("button", { name: "Lock note" }));
      const form = within(screen.getByRole("dialog", { name: "Lock note" }));
      for (const box of [/Passphrase/, "Type it again"])
        fireEvent.change(form.getByPlaceholderText(box), { target: { value: "open sesame now" } });
      fireEvent.click(form.getByRole("button", { name: "Lock note" }));
      expect(await form.findByRole("alert")).toHaveTextContent("still readable: Attachments/plan.png");
      fireEvent.click(await form.findByRole("button", { name: "Close" }));
      expect(await screen.findByTestId("lb-unlock-note-btn")).toBeInTheDocument();
      expect(sent("/api/notes/note-dora/lock")).toHaveLength(1);
    });

    it("is not sent or saved unlocked while its lock is on", async () => {
      stored = { ...note, locked: true, body: "[Locked Note]" };
      answer({
        "POST /api/notes/note-dora/unlock": () => ({ ok: true, note: { ...stored, body: "The secret" } }),
      });
      const host = open("notes");
      fireEvent.click(await screen.findByTestId("lb-unlock-note-btn"));
      const passphrase = () => screen.getByPlaceholderText(/Passphrase/);
      fireEvent.change(passphrase(), { target: { value: "not this one" } });
      fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
      fireEvent.click(screen.getByTestId("lb-unlock-note-btn"));
      expect(passphrase()).toHaveValue("");
      fireEvent.change(passphrase(), { target: { value: "open sesame now" } });
      fireEvent.click(screen.getByRole("button", { name: "Unlock" }));

      await waitFor(() => expect(page()).toHaveValue("The secret"));
      expect(sent("/api/notes")).toEqual([]);
      expect(screen.queryByTestId("lb-notes-push-enterprise-btn")).not.toBeInTheDocument();

      fireEvent.click(screen.getByTestId("lb-lock-note-btn"));
      expect(await screen.findByTestId("lb-unlock-note-btn")).toBeInTheDocument();
      expect(host.say).toHaveBeenLastCalledWith(`Locked "${note.title}" again`);
      expect(sent("/api/notes/note-dora/lock")).toEqual([]);
    });

    it("forgets the unsaved words of an opened locked note when the page is left, and says so before", async () => {
      stored = { ...note, locked: true, body: "[Locked Note]" };
      answer({
        "POST /api/notes/note-dora/unlock": () => ({ ok: true, note: { ...stored, body: "The secret" } }),
      });
      const host = open("notes");
      const unlock = async () => {
        fireEvent.click(await screen.findByTestId("lb-unlock-note-btn"));
        fireEvent.change(screen.getByPlaceholderText(/Passphrase/), { target: { value: "open sesame now" } });
        fireEvent.click(screen.getByRole("button", { name: "Unlock" }));
        await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
      };
      await unlock();
      write("The secret, and more");
      expect(screen.getByText(/Unsaved changes are lost if you leave this page/)).toBeInTheDocument();
      const card = (at: number) => fireEvent.click(document.querySelectorAll(".note-list-card")[at] as HTMLElement);
      card(1);
      card(0);
      expect(page()).toHaveValue("The secret, and more");

      act(() => host.go("tasks"));
      act(() => host.go("notes"));
      await unlock();
      expect(page()).toHaveValue("The secret");
    });

    it("keeps words typed before a lock made elsewhere when the page is left while it is opening", async () => {
      let opening: Promise<void> | undefined;
      answer({
        "POST /api/notes/note-dora/unlock": async () => {
          await opening;
          return { ok: true, note: { ...stored, body: "The secret" } };
        },
      });
      const host = open("notes");
      await waitFor(() => expect(page()).toHaveValue(note.body));
      write("Typed before the lock");
      stored = { ...note, locked: true, body: "[Locked Note]" };
      act(() => host.go("tasks"));
      act(() => host.go("notes"));
      const unlock = async () => {
        fireEvent.click(await screen.findByTestId("lb-unlock-note-btn"));
        fireEvent.change(screen.getByPlaceholderText(/Passphrase/), { target: { value: "open sesame now" } });
        fireEvent.click(screen.getByRole("button", { name: "Unlock" }));
      };
      let answered = () => {};
      opening = new Promise<void>((resolve) => (answered = resolve));
      await unlock();
      act(() => host.go("tasks"));
      await act(async () => answered());
      act(() => host.go("notes"));
      await unlock();
      await waitFor(() => expect(page()).toHaveValue("Typed before the lock"));
    });
  });

  it("keeps half-written meetings, questions, captures and tasks while another page is open", async () => {
    const host = open("tasks");
    const drafts: [string, () => HTMLElement][] = [
      ["tasks", () => screen.getByPlaceholderText("What needs doing?")],
      ["graph/ask", () => screen.getByTestId("lb-mind-ask-input")],
      ["graph/ask", () => screen.getByPlaceholderText("Title (optional)")],
      ["graph/ask", () => screen.getByPlaceholderText(/Write a thought/)],
      ["meetings", () => screen.getByTestId("lb-meeting-title-input")],
      ["meetings", () => screen.getByTestId("lb-meeting-transcript-input")],
    ];
    await screen.findByText("Verify DORA pricing floor");
    for (const [route, box] of drafts) {
      act(() => host.go(route));
      if (route === "meetings" && screen.queryByTestId("lb-new-meeting-btn")) fireEvent.click(screen.getByTestId("lb-new-meeting-btn"));
      expect(screen.queryByText("Recording")).not.toBeInTheDocument();
      fireEvent.change(box(), { target: { value: "Half a thought" } });
      act(() => host.go("notes"));
      act(() => host.go(route));
      expect(box()).toHaveValue("Half a thought");
    }
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    act(() => host.go("notes"));
    act(() => host.go("meetings"));
    fireEvent.click(screen.getByTestId("lb-new-meeting-btn"));
    expect(screen.getByTestId("lb-meeting-transcript-input")).toHaveValue("Half a thought");
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  });

  it("keeps what is typed in one vault folder out of the next one", async () => {
    let folder = "/Users/rainmaker/Mercury";
    answer({ "GET /api/overview": () => ({ ...MOCK_OVERVIEW, workspace_path: folder }) });
    const host = open("tasks");
    await screen.findByText("Verify DORA pricing floor");
    const boxes: [string, () => HTMLElement][] = [
      ["tasks", () => screen.getByPlaceholderText("What needs doing?")],
      ["graph/ask", () => screen.getByTestId("lb-mind-ask-input")],
      ["graph/ask", () => screen.getByPlaceholderText("Title (optional)")],
      ["meetings", () => screen.getByTestId("lb-meeting-title-input")],
      ["notes", () => screen.getByPlaceholderText(/Write here/)],
    ];
    const visit = (route: string) => {
      act(() => host.go("notes/vault"));
      act(() => host.go(route));
      if (route === "meetings" && screen.queryByTestId("lb-new-meeting-btn")) fireEvent.click(screen.getByTestId("lb-new-meeting-btn"));
    };
    for (const [route, box] of boxes) {
      visit(route);
      fireEvent.change(box(), { target: { value: `Only for A on ${route}` } });
    }
    visit("notes");
    fireEvent.click(screen.getByTestId("lb-new-note-btn"));
    fireEvent.change(screen.getByRole("textbox", { name: "Note title" }), { target: { value: "New in A" } });

    folder = "/Users/rainmaker/Other";
    for (const [route, box] of boxes) {
      visit(route);
      await waitFor(() => expect((box() as HTMLInputElement).value).not.toContain("Only for A"));
      expect(screen.queryByDisplayValue("New in A")).not.toBeInTheDocument();
    }

    folder = "/Users/rainmaker/Mercury";
    for (const [route, box] of boxes.slice(0, -1)) {
      visit(route);
      await waitFor(() => expect(box()).toHaveValue(`Only for A on ${route}`));
    }
    visit("notes");
    await waitFor(() => expect(screen.getByRole("textbox", { name: "Note title" })).toHaveValue("New in A"));
    // Drafts outlive the page: this one is dropped so that the tests after it start on a saved note.
    fireEvent.click(screen.getByRole("button", { name: "Discard" }));
    fireEvent.click(screen.getByRole("button", { name: "Yes, discard it" }));
  });

  it("keeps a typed link and the owner and date of a new task while another page is open", async () => {
    const host = open("tasks");
    await screen.findByText("Verify DORA pricing floor");
    const away = (route: string) => {
      act(() => host.go("notes"));
      act(() => host.go(route));
    };
    fireEvent.change(screen.getByPlaceholderText("Who does it"), { target: { value: "Sam" } });
    fireEvent.change(screen.getByLabelText("Due date"), { target: { value: "2026-12-30" } });
    away("tasks");
    expect(screen.getByPlaceholderText("Who does it")).toHaveValue("Sam");
    expect(screen.getByLabelText("Due date")).toHaveValue("2026-12-30");

    const linkTab = () => fireEvent.click(screen.getByRole("tab", { name: "Link" }));
    away("graph/ask");
    linkTab();
    fireEvent.change(screen.getByTestId("lb-capture-link-url"), { target: { value: "example.com/a" } });
    fireEvent.change(screen.getByRole("textbox", { name: "Note about the link" }), { target: { value: "Read it" } });
    away("graph/ask");
    linkTab();
    expect(screen.getByTestId("lb-capture-link-url")).toHaveValue("example.com/a");
    expect(screen.getByRole("textbox", { name: "Note about the link" })).toHaveValue("Read it");
  });

  it("puts the chosen meeting in the address, so that a link to another one works again", async () => {
    const [first] = MOCK_OVERVIEW.meetings;
    const second = { ...first, id: "mtg-2", title: "Second Sync", risks: ["Movers are not booked"] };
    answer({ "GET /api/overview": () => ({ ...MOCK_OVERVIEW, meetings: [first, second] }) });
    const host = open("meetings/open:mtg-1");
    host.open.mockImplementation((id: string | null) => host.go(id ? `meetings/open:${id}` : "meetings"));
    fireEvent.click(await screen.findByRole("button", { name: /Second Sync/ }));
    expect(host.open).toHaveBeenLastCalledWith("mtg-2");
    act(() => host.go("meetings/open:mtg-1"));
    expect(screen.getByText("German legal review timing")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("lb-new-meeting-btn"));
    expect(host.open).toHaveBeenLastCalledWith(null);
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(host.open).toHaveBeenLastCalledWith("mtg-1");
  });

  it("asks what becomes of the copies before disconnecting, keeping first, and offers Reconnect", async () => {
    const gmail = { id: "google_gmail", name: "Gmail", description: "Mail", connected: true, syncedCount: 3,
      paused: false, lastSyncAt: null, syncIntervalMins: 60, lastError: "Please sign in again." };
    answer({
      "GET /api/oauth/providers": () => ({ providers: [gmail] }),
      "POST /api/oauth/google_gmail/disconnect": () => ({ providers: [], removedCopies: 0 }),
    });
    render(<ConnectionsView onRefresh={vi.fn()} onOpenSettings={vi.fn()} say={vi.fn()} />);
    const card = await screen.findByTestId("lb-oauth-google_gmail");
    expect(within(card).getByRole("button", { name: "Reconnect" })).toBeInTheDocument();
    fireEvent.click(within(card).getByRole("button", { name: "Disconnect" }));
    expect(within(card).getByRole("button", { name: "Remove the 3 copies" })).toBeInTheDocument();
    fireEvent.click(within(card).getByRole("button", { name: "Keep the 3 copies" }));
    await waitFor(() => {
      const call = vi.mocked(globalThis.fetch).mock.calls.find(([url]) => url === "/api/oauth/google_gmail/disconnect");
      expect(JSON.parse(String(call?.[1]?.body))).toEqual({ purgeCopies: false });
    });
  });

  it("keeps the feed addresses, one on each line, before it reads them", async () => {
    const feeds = { id: "feeds", name: "Feeds", category: "knowledge", description: "Feeds", enabled: false, paused: false,
      syncedCount: 0, detectedOnDisk: false, requiresFda: false, readOnly: true, watchedFolders: ["https://a.example/rss"],
      selectedChats: [], customPath: null, defaultPath: null, effectivePath: null, lastError: null, lastSyncedAt: null };
    answer({
      "GET /api/connectors": () => ({ platform: "macos", connectors: [feeds] }),
      "PATCH /api/connectors/feeds": () => ({ ok: true, connector: feeds }),
      "POST /api/connectors/feeds/sync": () => ({ ok: true, report: { message: "Added 0 items." } }),
    });
    render(<ConnectionsView initialSection="mac" onRefresh={vi.fn()} onOpenSettings={vi.fn()} say={vi.fn()} />);
    const box = await screen.findByRole("textbox", { name: "Feeds addresses" });
    expect(box).toHaveValue("https://a.example/rss");
    fireEvent.change(box, { target: { value: "https://a.example/rss\nhttps://b.example/atom\n" } });
    fireEvent.click(screen.getByRole("button", { name: "Sync now" }));
    await waitFor(() => {
      const calls = vi.mocked(globalThis.fetch).mock.calls;
      const kept = calls.find(([url, init]) => url === "/api/connectors/feeds" && init?.method === "PATCH");
      expect(JSON.parse(String(kept?.[1]?.body))).toEqual({ watchedFolders: ["https://a.example/rss", "https://b.example/atom"] });
      expect(calls.some(([url]) => url === "/api/connectors/feeds/sync")).toBe(true);
    });
  });

  describe("privacy settings", () => {
    const SERVER = { storageMode: "enterprise_connected", modelMode: "cloud_enabled", mcpSafeAppendOnly: true };
    const assistants = () => screen.getByRole("checkbox", { name: /Assistants can add notes and tasks/ });
    const connections = () =>
      render(<ConnectionsView initialSection="mcp" onRefresh={vi.fn()} onOpenSettings={vi.fn()} say={vi.fn()} />);
    let now = SERVER;
    let readable = true;
    const posted = () =>
      vi
        .mocked(globalThis.fetch)
        .mock.calls.filter(([url, init]) => url === "/api/privacy" && init?.method === "POST")
        .map(([, init]) => JSON.parse(String(init?.body)));

    beforeEach(() => {
      now = SERVER;
      readable = true;
      answer({
        "GET /api/privacy": () => (readable ? now : new Response("{}", { status: 500 })),
        "POST /api/privacy": (init) => ({ ok: true, privacy: JSON.parse(String(init?.body)) }),
      });
    });

    it("does not let the assistants switch work before the settings are known", async () => {
      answer({ "GET /api/privacy": () => new Promise(() => {}) });
      connections();
      expect(assistants()).toBeDisabled();
      fireEvent.click(assistants());
      await act(async () => {});
      expect(posted()).toEqual([]);
    });

    it("says that the settings could not be read, and changes nothing", async () => {
      readable = false;
      connections();
      expect(await screen.findByText(/privacy settings could not be read/)).toBeInTheDocument();
      expect(assistants()).toBeDisabled();
      expect(posted()).toEqual([]);
    });

    it("keeps the assistants switch working when something else on the page cannot be read", async () => {
      answer({ "GET /api/connect/status": () => new Response("{}", { status: 500 }) });
      connections();
      await waitFor(() => expect(assistants()).toBeEnabled());
      expect(screen.queryByText(/privacy settings could not be read/)).not.toBeInTheDocument();
    });

    it("changes only the assistants switch, on top of what the server has now", async () => {
      connections();
      await waitFor(() => expect(assistants()).toBeEnabled());
      now = { ...SERVER, storageMode: "this_mac" };
      fireEvent.click(assistants());
      // It does not say where models may run: that would answer the question about cloud models.
      const { modelMode: _, ...rest } = now;
      await waitFor(() => expect(posted()).toStrictEqual([{ ...rest, mcpSafeAppendOnly: false }]));
    });

    it("changes only the model switch, on top of what the server has now", async () => {
      const host = open("connections/models");
      const lock = await screen.findByRole("switch", { name: /^On-device only/ });
      now = { ...SERVER, mcpSafeAppendOnly: false };
      fireEvent.click(lock);
      await waitFor(() => expect(posted()).toEqual([{ ...now, modelMode: "on_device_only" }]));

      readable = false;
      vi.mocked(globalThis.fetch).mockClear();
      fireEvent.click(screen.getByRole("switch", { name: /^On-device only/ }));
      await waitFor(() => expect(host.say).toHaveBeenLastCalledWith(expect.stringMatching(/nothing was changed/)));
      expect(posted()).toEqual([]);
    });
  });

  it("never dictates through the browser, and offers a speech model when none is installed", async () => {
    const start = vi.fn();
    vi.stubGlobal("webkitSpeechRecognition", function Ear() {
      return { start };
    });
    const listening = vi.spyOn(audio, "listen").mockResolvedValue(null);
    const host = open("meetings");
    fireEvent.click(await screen.findByTestId("lb-new-meeting-btn"));
    fireEvent.click(await screen.findByRole("button", { name: "Live Dictate" }));
    await waitFor(() => expect(host.speechSetup).toHaveBeenCalled());
    expect(start).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    listening.mockRestore();
    vi.unstubAllGlobals();
  });

  it("leaves out a meeting length and a health score that are not known", async () => {
    const [meeting] = MOCK_OVERVIEW.meetings;
    const health = { score: null, status: "empty", link_density_pct: null, task_completion_pct: null, orphan_notes: 0, recommendations: [] };
    const block = { id: "h", component: "health_radar", title: "Health", span: "full", data: health };
    const doc = { id: "g", prompt: "", title: "Canvas", summary: "", lens: "overview", generated_at: "", planner: "vault", blocks: [block] };
    answer({
      "GET /api/overview": () => ({ ...MOCK_OVERVIEW, meetings: [{ ...meeting, durationMinutes: null }] }),
      "POST /api/genui": () => doc,
    });
    const host = open("meetings");
    expect(await screen.findByText(/^2026-12-20 · Bid & Pre-sales$/)).toBeInTheDocument();
    act(() => host.go("graph/canvas"));
    expect(await screen.findByLabelText("Brain health unknown")).toHaveTextContent("—");
    expect(screen.queryByText(/^(Links|Tasks) %?$/)).not.toBeInTheDocument();
    expect(screen.queryByText("0%")).not.toBeInTheDocument();
  });

  it("offers the sample transcript only while nothing is written", async () => {
    open("meetings");
    fireEvent.click(await screen.findByTestId("lb-new-meeting-btn"));
    const box = await screen.findByTestId("lb-meeting-transcript-input");
    fireEvent.change(box, { target: { value: "" } });
    expect(screen.getByRole("button", { name: "Use sample" })).toBeInTheDocument();
    fireEvent.change(box, { target: { value: "My own notes" } });
    expect(screen.queryByRole("button", { name: "Use sample" })).not.toBeInTheDocument();
    fireEvent.change(box, { target: { value: "" } });
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  });

  it("adds what is dictated on this computer and stops when asked", async () => {
    let add = (_words: string) => {};
    const stop = vi.fn(async () => add("We agree."));
    const listening = vi.spyOn(audio, "listen").mockImplementation(async (heard) => {
      add = heard;
      return { stop, cancel: vi.fn() };
    });
    open("meetings");
    fireEvent.click(await screen.findByTestId("lb-new-meeting-btn"));
    const box = await screen.findByTestId("lb-meeting-transcript-input");
    fireEvent.change(box, { target: { value: "" } });
    fireEvent.click(screen.getByRole("button", { name: "Live Dictate" }));
    await screen.findByRole("button", { name: /^Stop/ });
    act(() => add("We start."));
    fireEvent.click(screen.getByRole("button", { name: /^Stop/ }));
    await waitFor(() => expect(box).toHaveValue("We start.\nWe agree.\n"));
    expect(stop).toHaveBeenCalledTimes(1);
    fireEvent.change(box, { target: { value: "" } });
    listening.mockRestore();
  });

  it("opens the source of an answer, and shows one without a page as plain text", async () => {
    const cite = (index: number, kind: string, id: string, title: string) => ({ index, kind, id, title, source: kind, excerpt: "" });
    answer({
      "GET /api/agent/threads": () => ({
        threads: [
          {
            id: "chat_1",
            title: "Sources",
            updatedAt: "2026-12-20T00:00:00Z",
            messages: [
              {
                id: "m1",
                role: "assistant",
                text: "From your vault.",
                createdAt: "2026-12-20T00:00:00Z",
                toolCalls: [],
                citations: [
                  cite(1, "note", "note-dora", "Margin"),
                  cite(2, "meeting", "mtg-1", "Bid sync"),
                  cite(3, "orb", "orb-1", "Weaver"),
                  cite(4, "skill", "skill-1", "RFP"),
                ],
              },
            ],
          },
        ],
      }),
    });
    const host = open("graph/ask");
    const press = async (name: string) => fireEvent.click(await screen.findByRole("button", { name }));
    expect((await screen.findByText("[4] RFP")).tagName).toBe("SPAN");
    await press("[2] Bid sync");
    expect(host.go).toHaveBeenLastCalledWith("meetings/open:mtg-1");
    act(() => host.go("graph/ask"));
    await press("[3] Weaver");
    expect(host.go).toHaveBeenLastCalledWith("automations");
    act(() => host.go("graph/ask"));
    await press("[1] Margin");
    expect(host.go).toHaveBeenLastCalledWith("notes/open:note-dora");
  });

  it("offers only the names and sources it can open in the graph", async () => {
    const [entity] = MOCK_HINDSIGHT.entities;
    answer({ "GET /api/hindsight/graph": () => ({ ...MOCK_HINDSIGHT, entities: [{ ...entity, coOccurring: ["Unknown Ltd", "Frankfurt Bank"] }] }) });
    open("graph");
    fireEvent.click(await screen.findByRole("tab", { name: /names and labels/i }));
    expect((await screen.findByText("Unknown Ltd")).tagName).toBe("SPAN");
    expect(screen.getAllByText("Frankfurt Bank").some((el) => el.tagName === "BUTTON")).toBe(true);
  });

  it("opens the main tab when the address names an unknown one", async () => {
    open("graph/nowhere");
    expect(await screen.findByTestId("lb-graph-view")).toBeInTheDocument();
  });

  it("says that the vault was read again, and counts in plain words", async () => {
    const host = open("notes/vault");
    expect(await screen.findByText(/1 meeting and/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Read the folder again" }));
    await waitFor(() => expect(host.say).toHaveBeenCalledWith("Read the folder again"));

    host.say.mockClear();
    vi.mocked(globalThis.fetch).mockImplementation(() =>
      Promise.resolve(new Response(JSON.stringify({ detail: "The folder is gone." }), { status: 500 })),
    );
    fireEvent.click(screen.getByRole("button", { name: "Read the folder again" }));
    await waitFor(() => expect(host.say).toHaveBeenCalledWith("The folder is gone."));
    act(() => host.go("tasks"));
    await waitFor(() => expect(host.say).toHaveBeenCalledTimes(2));
    expect(host.say).not.toHaveBeenCalledWith("Read the folder again");
  });

  it.each([
    ["automations/alerts", "Check now", "Alerts checked"],
    ["connections", "Refresh", "Connections checked"],
  ])("says that %s was checked again, or why it was not", async (route, button, done) => {
    const host = open(route);
    fireEvent.click(await screen.findByRole("button", { name: button }));
    await waitFor(() => expect(host.say).toHaveBeenCalledWith(done));

    host.say.mockClear();
    vi.mocked(globalThis.fetch).mockImplementation(() =>
      Promise.resolve(new Response(JSON.stringify({ detail: "The server is busy." }), { status: 500 })),
    );
    fireEvent.click(screen.getByRole("button", { name: button }));
    await waitFor(() => expect(host.say).toHaveBeenCalledWith("The server is busy."));
    expect(host.say).not.toHaveBeenCalledWith(done);
  });

  describe("with an Enterprise account", () => {
    const targets = [
      { brainId: "c_bid", label: "Bid", type: "team", publication: "review", canDirectPublish: false, restricted: false },
      { brainId: "c_law", label: "Legal", type: "team", publication: "review", canDirectPublish: false, restricted: false },
    ];
    const queued = (itemId: string, itemTitle: string) => ({
      itemKind: "note", itemId, itemTitle, folder: "Notes", targetBrainId: "c_bid", targetLabel: "Bid", matchedRule: "tag", pushMode: "review",
    });
    const preview = (label: string) => ({
      dryRun: true,
      targetBrainId: "c",
      targetLabel: label,
      route: "review_queue",
      willQueueForReview: true,
      createdObjects: [],
      createdLinksCount: 0,
      retainedMemoriesCount: 0,
      firewall: {
        cleanTitle: "", cleanText: `Text for ${label}`, excludedSegments: [], redactedSecrets: [], blockedBySecrets: false,
        contactsMaskedCount: 0, sensitivityFlags: [{ type: "health", label: "Health", excerpt: "" }],
      },
      structured: { records: [], memoryNotes: [], warnings: [] },
    });

    beforeEach(() => {
      answer({
        "GET /api/enterprise/status": () => ({ connected: true, email: "a@corp.example", targets, recentPushes: [] }),
        "GET /api/gateway/suggestions": () => ({ connected: true, rules: [], suggestions: [queued("n1", "One"), queued("n2", "Two")] }),
        "POST /api/enterprise/batch-push": () => ({
          ok: true,
          outcomes: [{ itemId: "n1", targetBrainId: "c_bid", ok: true, result: preview("Bid"), error: null }],
        }),
      });
    });

    it("sends only what was previewed", async () => {
      open("enterprise");
      fireEvent.click(await screen.findByRole("checkbox", { name: /One/ }));
      const send = screen.getByRole("button", { name: /2\. Confirm/ });
      expect(send).toBeDisabled();
      fireEvent.click(screen.getByRole("button", { name: "1. Check items" }));
      await waitFor(() => expect(send).toBeEnabled());
      expect(screen.getByText(/check: Health/)).toBeInTheDocument();
      fireEvent.click(screen.getByRole("checkbox", { name: /Two/ }));
      expect(send).toBeDisabled();
    });

    it("never shows the preview of another department", async () => {
      const late: (() => void)[] = [];
      answer({
        "POST /api/enterprise/push": async (init) => {
          const { targetBrainId } = JSON.parse(String(init?.body));
          if (targetBrainId === "c_bid") await new Promise<void>((resolve) => late.push(resolve));
          return preview(targetBrainId === "c_bid" ? "Bid" : "Legal");
        },
      });
      open("notes");
      const push = await screen.findByTestId("lb-notes-push-enterprise-btn");
      // An empty note cannot be sent, and an earlier test may have left a new one open.
      fireEvent.change(screen.getByPlaceholderText(/Write here/), { target: { value: "Words to send" } });
      const dialog = await waitFor(() => {
        fireEvent.click(push);
        return screen.getByTestId("lb-enterprise-push-modal");
      });
      fireEvent.change(dialog.querySelector("select") as HTMLElement, { target: { value: "c_law" } });
      expect(await screen.findByText(/Text for Legal/)).toBeInTheDocument();
      await act(async () => late.forEach((send) => send()));
      expect(screen.getByText(/Text for Legal/)).toBeInTheDocument();
      expect(screen.queryByText(/Text for Bid/)).not.toBeInTheDocument();
    });
  });

  describe("what a person keeps and finds again", () => {
    const reply = { id: "m2", role: "assistant", text: "The fee is 40 euros [1].", createdAt: "2026-12-20T09:00:00Z", toolCalls: [], citations: [{ index: 1, kind: "note", id: "note-rfp", title: "Frankfurt Bank RFP Strategy", source: "Notes", excerpt: "" }] };
    const thread = { id: "chat_1", title: "What is the fee?", messages: [{ id: "m1", role: "user", text: "What is the fee?", createdAt: reply.createdAt, citations: [], toolCalls: [] }, reply] };

    it("keeps an answer as a note with its sources, or as a live question that runs on every open", async () => {
      let searches = 0;
      answer({
        "GET /api/search?q=What+is+the+fee%3F&brief=true": () => ({
          results: [{ kind: "note", id: "note-rfp", title: "Frankfurt Bank RFP Strategy", snippet: String(++searches) }],
        }),
        "GET /api/agent/threads": () => ({ threads: [thread] }),
        "GET /api/overview": () => ({ ...MOCK_OVERVIEW, saved_views: [{ id: "view-9", slug: "fee", title: "What is the fee?", prompt: "What is the fee?", lens: "brief", created: reply.createdAt, thread: "chat_1" }] }),
        "POST /api/notes": () => ({ ok: true, note: { id: "n9", title: "What is the fee?" } }),
        "POST /api/views": () => ({ ok: true }),
        "POST /api/agent/ask": () => ({ ok: true, thread: { ...thread, id: "chat_2" }, reply }),
        "DELETE /api/agent/threads/chat_1": () => ({ ok: true }),
      });
      open("graph/ask");
      fireEvent.click(await screen.findByRole("button", { name: "Save as note" }));
      await waitFor(() => expect(sent("/api/notes")).toHaveLength(1));
      expect(sent("/api/notes")[0].body).toContain("[[Frankfurt Bank RFP Strategy]]");
      expect(sent("/api/notes")[0].body).toContain("The fee is 40 euros");
      fireEvent.click(screen.getByRole("button", { name: "Keep as brief" }));
      await waitFor(() => expect(sent("/api/views")).toHaveLength(1));
      expect(sent("/api/views")[0]).toEqual({ title: "What is the fee?", lens: "brief", prompt: "What is the fee?", filters: {} });
      const brief = screen.getByRole("article", { name: "What is the fee?" });
      expect(brief).not.toHaveTextContent(reply.text);
      expect(searches).toBe(0);
      for (const count of [1, 2]) {
        fireEvent.click(within(brief).getByRole("button", { name: "Open brief" }));
        expect(await within(brief).findByText(String(count))).toBeInTheDocument();
        fireEvent.click(within(brief).getByRole("button", { name: "Close brief" }));
      }
      expect(searches).toBe(2);
      expect(sent("/api/agent/ask")).toHaveLength(0);
      expect(sent("/api/views")).toHaveLength(1);
      expect(sent("/api/agent/threads/chat_1")).toHaveLength(0);
    });

    it("writes no note for a file that is refused", async () => {
      open("graph/ask");
      fireEvent.click(await screen.findByRole("tab", { name: /File/ }));
      const input = document.querySelector("input[type=file]") as HTMLInputElement;
      fireEvent.change(input, { target: { files: [new File([], "empty.txt")] } });
      await act(async () => {});
      expect(sent("/api/notes")).toHaveLength(0);
    });

    it("shows the same kinds in Orbit as in the other views of the brain", async () => {
      open("graph/brain");
      await screen.findByTestId("lb-brain-studio");
      fireEvent.click(screen.getByRole("tab", { name: /Orbit/ }));
      fireEvent.click(screen.getByRole("button", { name: "Patterns" }));
      const cards = document.querySelectorAll("button.brain-orbit-card");
      expect(cards.length).toBeGreaterThan(0);
      cards.forEach((card) => expect(card.textContent).toContain("Convergence Pattern"));
    });

    it("leads from a task alert to the task", async () => {
      const host = open("automations/alerts");
      fireEvent.click(await screen.findByRole("button", { name: "Open task" }));
      await waitFor(() => expect(host.go).toHaveBeenCalledWith("tasks"));
    });
  });
});
