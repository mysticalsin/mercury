import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  ConnectStatus,
  GenUiDocument,
  HindsightGraphPayload,
  OAuthAppsSummary,
  OAuthProviderView,
  VaultOverview,
} from "../api/client";
import { App } from "../App";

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
      contradictions: [],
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

function openAccordionSection(groupId: "daily" | "knowledge" | "automation") {
  const grp = screen.getByTestId(`lb-acc-${groupId}`);
  const trigger = grp.querySelector<HTMLButtonElement>(".lb-acc-trigger");
  if (!trigger) throw new Error(`Missing trigger for accordion group ${groupId}`);
  fireEvent.click(trigger);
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

describe("Mercury Brain v2 Sovereign Desktop App", () => {
  let mockOnboardingCompleted = true;

  beforeEach(() => {
    vi.restoreAllMocks();
    mockOnboardingCompleted = true;
    vi.spyOn(window, "open").mockImplementation(() => null);
    let enterpriseState: Record<string, unknown> = {
      connected: false,
      targets: [],
      recentPushes: [],
    };
    let alertsState = structuredClone(MOCK_ALERTS);
    vi.spyOn(globalThis, "fetch").mockImplementation((input, init) => {
      const url = typeof input === "string" ? input : input.toString();
      const method = init?.method ?? "GET";

      if (url === "/api/overview") return makeJsonResponse(MOCK_OVERVIEW);
      if (url === "/api/onboarding") {
        return makeJsonResponse({
          completed: mockOnboardingCompleted,
          skipped: false,
          completedAt: mockOnboardingCompleted ? "2026-12-20T00:00:00Z" : null,
          selectedPosture: "on_device_only",
        });
      }
      if (url === "/api/onboarding/complete" && method === "POST") {
        mockOnboardingCompleted = true;
        return makeJsonResponse({
          ok: true,
          onboarding: {
            completed: true,
            skipped: false,
            completedAt: "2026-12-20T00:01:00Z",
            selectedPosture: "on_device_only",
          },
        });
      }
      if (url === "/api/alerts") return makeJsonResponse(alertsState);
      if (url === "/api/alerts/preferences" && method === "GET") {
        return makeJsonResponse({ preferences: alertsState.preferences });
      }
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
          note: { ...MOCK_OVERVIEW.notes[0], id: "note-link-1", title: "Link: rain.ai", folder: "Links" },
        });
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

  it("lands on Today with Mercury Brain branding, logical 3-group exclusive accordion, and Living Brain right under Today", async () => {
    render(<App />);

    expect(await screen.findByTestId("lb-today-view")).toBeInTheDocument();
    expect(screen.getByText("Mercury Brain")).toBeInTheDocument();
    expect(screen.getAllByText("Tony's MacBook Pro").length).toBeGreaterThanOrEqual(1);
    // Daily accordion is open by default while Knowledge is collapsed
    expect(screen.getByTestId("lb-acc-daily")).toHaveClass("open");
    expect(screen.getByTestId("lb-acc-knowledge")).not.toHaveClass("open");
    // Proactive Radar strip surfaces live Rust alerts on Today
    expect(screen.getByTestId("lb-today-proactive-strip")).toBeInTheDocument();

    // Click Living Brain right under Today
    fireEvent.click(screen.getByTestId("lb-nav-brain"));
    expect(await screen.findByTestId("lb-brain-studio")).toBeInTheDocument();
    expect(screen.getByText("Mercury Living Brain")).toBeInTheDocument();

    // Opening Knowledge accordion smoothly closes Daily (exclusive zero-scroll accordion!)
    openAccordionSection("knowledge");
    expect(screen.getByTestId("lb-acc-knowledge")).toHaveClass("open");
    expect(screen.getByTestId("lb-acc-daily")).not.toHaveClass("open");
  });

  it("launches 3-step Plug-and-Play Onboarding on first run with real app brand logos and completes into Today", async () => {
    mockOnboardingCompleted = false;
    render(<App />);

    expect(await screen.findByTestId("lb-onboarding-view")).toBeInTheDocument();
    expect(screen.getByText(/Your private cognitive brain/i)).toBeInTheDocument();

    // Step 1 -> Step 2 (Plug & Play Apps with official brand logos)
    fireEvent.click(screen.getByTestId("lb-onboarding-next-1"));
    expect(await screen.findByTestId("lb-onboard-oauth-google_gmail")).toBeInTheDocument();
    expect(document.querySelector('[data-brand-logo="google_gmail"]')).not.toBeNull();

    // Switch to On This Mac tab in onboarding and verify Apple Notes brand logo
    fireEvent.click(screen.getByRole("tab", { name: /on this mac/i }));
    expect(await screen.findByTestId("lb-onboard-mac-apple_notes")).toBeInTheDocument();
    expect(document.querySelector('[data-brand-logo="apple_notes"]')).not.toBeNull();

    // Step 2 -> Step 3 (Proactive Alerts) -> Finish into Today
    fireEvent.click(screen.getByTestId("lb-onboarding-next-2"));
    expect(await screen.findByText(/Make Mercury proactive with smart alerts/i)).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("lb-onboarding-finish"));

    expect(await screen.findByTestId("lb-today-view")).toBeInTheDocument();
  });

  it("opens Proactive Alerts Center from topbar bell, shows real app logos, and executes/dismisses alerts", async () => {
    render(<App />);
    await screen.findByTestId("lb-today-view");

    fireEvent.click(screen.getByTestId("lb-alerts-bell"));
    expect(await screen.findByTestId("lb-alerts-drawer")).toBeInTheDocument();
    expect(screen.getByTestId("lb-alert-card-task_due")).toBeInTheDocument();
    expect(screen.getByTestId("lb-alert-card-connector")).toBeInTheDocument();

    // Dismiss connector alert
    fireEvent.click(screen.getAllByRole("button", { name: /dismiss connect gmail/i })[0]);
    await waitFor(() => {
      expect(globalThis.fetch).toHaveBeenCalledWith(
        expect.stringContaining("/dismiss"),
        expect.objectContaining({ method: "POST" }),
      );
    });

    // Escape closes the Proactive Alerts Drawer cleanly
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByTestId("lb-alerts-drawer")).not.toBeInTheDocument();
    });

    // Collapsed accordion nav items are removed from keyboard Tab order and skip-link exists
    expect(document.querySelector('a.skip-link[href="#main-content"]')).not.toBeNull();
    const collapsedKnowledgeBtn = screen
      .getByTestId("lb-acc-knowledge")
      .querySelector<HTMLButtonElement>(".lb-nav-btn");
    expect(collapsedKnowledgeBtn).toHaveAttribute("tabindex", "-1");
  });

  it("houses Connections & Apps and Proactive Alerts cleanly inside Settings with real brand logos and 1-click OAuth", async () => {
    render(<App />);
    await screen.findByTestId("lb-today-view");

    fireEvent.click(screen.getByTestId("lb-nav-settings"));
    expect(await screen.findByTestId("lb-settings-view")).toBeInTheDocument();
    expect(screen.getByText(/Mercury Brain Identity/i)).toBeInTheDocument();

    // Connections & Apps tab inside Settings
    fireEvent.click(screen.getByTestId("lb-settings-connections-tab"));
    expect(await screen.findByTestId("lb-oauth-google_gmail")).toBeInTheDocument();
    expect(document.querySelector('[data-brand-logo="google_gmail"]')).not.toBeNull();

    fireEvent.click(screen.getByRole("button", { name: /connect gmail/i }));
    await waitFor(() => {
      expect(globalThis.fetch).toHaveBeenCalledWith(
        "/api/oauth/google_gmail/start",
        expect.objectContaining({ method: "POST" }),
      );
    });

    // Switch to On This Mac tab & verify Apple Notes logo
    fireEvent.click(screen.getByRole("tab", { name: /on this mac/i }));
    expect(await screen.findByText("Apple Notes")).toBeInTheDocument();
    expect(document.querySelector('[data-brand-logo="apple_notes"]')).not.toBeNull();

    // Switch to MCP Clients tab and run 18-tool self-test
    fireEvent.click(screen.getByRole("tab", { name: /mcp clients/i }));
    expect(await screen.findByText("Claude Desktop")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /test 18 live mcp tools/i }));
    await waitFor(() => {
      expect(screen.getByText(/ask_mind/i)).toBeInTheDocument();
    });

    // Proactive Alerts tab inside Settings
    fireEvent.click(screen.getByTestId("lb-settings-alerts-tab"));
    expect(await screen.findByTestId("lb-settings-alerts-panel")).toBeInTheDocument();

    // OAuth & Enterprise tab inside Settings
    fireEvent.click(screen.getByRole("button", { name: /OAuth & Enterprise/i }));
    expect(await screen.findByText(/Plug-and-Play Browser OAuth Setup/i)).toBeInTheDocument();
  });

  it("suggests only models that are installed and applies the chosen one", async () => {
    render(<App />);
    await screen.findByTestId("lb-today-view");
    fireEvent.click(screen.getByTestId("lb-nav-settings"));
    fireEvent.click(await screen.findByRole("button", { name: /AI Engine|Models/i }));

    const model = await screen.findByLabelText(/Model ID/i);
    expect(model).toHaveValue("");
    fireEvent.change(screen.getByLabelText(/Inference engine/i), { target: { value: "ollama" } });
    expect(Array.from(document.querySelectorAll("#known-models option"), (o) => o.getAttribute("value"))).toEqual(["llama3.2"]);
    fireEvent.change(screen.getByLabelText(/Endpoint URL/i), { target: { value: "http://127.0.0.1:9" } });
    fireEvent.change(screen.getByLabelText(/Inference engine/i), { target: { value: "custom" } });
    fireEvent.change(screen.getByLabelText(/Inference engine/i), { target: { value: "ollama" } });
    expect(screen.getByLabelText(/Endpoint URL/i)).toHaveValue("http://127.0.0.1:11434");

    fireEvent.change(model, { target: { value: "llama3.2" } });
    fireEvent.click(screen.getByRole("button", { name: /apply ai engine/i }));
    await waitFor(() => {
      expect(globalThis.fetch).toHaveBeenCalledWith(
        "/api/connect/llm",
        expect.objectContaining({
          body: JSON.stringify({ provider: "ollama", endpoint: "http://127.0.0.1:11434", model: "llama3.2" }),
        }),
      );
    });
  });

  it("renders Mind & Ask, Link Capture, and answers via Personal Agent with citations", async () => {
    render(<App />);
    await screen.findByTestId("lb-today-view");

    fireEvent.click(screen.getByTestId("lb-nav-mind"));
    expect(await screen.findByText("Your Mind, Sovereign on Disk")).toBeInTheDocument();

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

    fireEvent.change(screen.getByTestId("lb-mind-ask-input"), {
      target: { value: "What is our DORA floor?" },
    });
    fireEvent.click(screen.getByTestId("lb-mind-ask-submit"));

    expect(await screen.findByText(/Protect 42% gross margin/i)).toBeInTheDocument();
    expect(screen.getByText(/search_local_mind/i)).toBeInTheDocument();
  });

  it("opens Spotlight Cmd+K command palette with Hybrid RRF latency results", async () => {
    render(<App />);
    await screen.findByTestId("lb-today-view");

    fireEvent.click(screen.getByTestId("lb-spotlight-trigger"));
    expect(await screen.findByTestId("lb-command-palette")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText(/Spotlight search and command input/i), {
      target: { value: "dora" },
    });
    expect(await screen.findByText(/0\.42 ms · RRF/i)).toBeInTheDocument();
    expect(screen.getAllByText("DORA Margin Guardrail").length).toBeGreaterThanOrEqual(2);
  });

  it("renders Hindsight Knowledge Graph with Constellation, Entities & Ontology, and CARA Reflect", async () => {
    render(<App />);
    await screen.findByTestId("lb-today-view");

    openAccordionSection("knowledge");
    fireEvent.click(screen.getByRole("button", { name: /knowledge graph/i }));
    expect(await screen.findByTestId("lb-graph-view")).toBeInTheDocument();
    expect(screen.getByText("Hindsight Knowledge Graph")).toBeInTheDocument();

    // Switch to Entities & Ontology tab
    fireEvent.click(screen.getByRole("tab", { name: /entities & ontology/i }));
    expect(await screen.findByText("Controlled Ontology Vocabulary")).toBeInTheDocument();

    // Trigger Hindsight Reflect
    fireEvent.click(screen.getByTestId("lb-hindsight-reflect-btn"));
    await waitFor(() => {
      expect(globalThis.fetch).toHaveBeenCalledWith(
        "/api/hindsight/reflect",
        expect.objectContaining({ method: "POST" }),
      );
    });
  });

  it("shows Enterprise Brain Firewall preview, connects, pulls skills, and enforces explicit confirmation modal", async () => {
    render(<App />);
    await screen.findByTestId("lb-today-view");

    openAccordionSection("automation");
    fireEvent.click(screen.getByTestId("lb-nav-gateway"));
    expect(await screen.findByTestId("lb-enterprise-cloud-card")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Enterprise Brain" })).toBeInTheDocument();
    expect(await screen.findByTestId("lb-local-firewall-sandbox")).toBeInTheDocument();
    expect(await screen.findByText(/Blocked secrets: anthropic_key/i)).toBeInTheDocument();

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

    // Open Notes Studio -> Push note -> Mandatory Privacy Firewall preview -> Explicit Confirm & Send
    openAccordionSection("knowledge");
    fireEvent.click(screen.getAllByRole("button", { name: /notes studio/i })[0]);
    const pushBtn = await screen.findByTestId("lb-notes-push-enterprise-btn");
    fireEvent.click(pushBtn);

    expect(await screen.findByTestId("lb-enterprise-push-modal")).toBeInTheDocument();
    expect(await screen.findByTestId("lb-firewall-preview")).toBeInTheDocument();
    expect(screen.getByText(/knee checkup/i)).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("lb-enterprise-confirm-btn"));
    expect(await screen.findByTestId("lb-enterprise-push-done")).toBeInTheDocument();
    expect(screen.getByText(/Queued in Waiting/i)).toBeInTheDocument();
  });

  it("renders Notes Studio checklists, Meetings Studio risks, and GenUI Canvas", async () => {
    render(<App />);
    await screen.findByTestId("lb-today-view");

    openAccordionSection("knowledge");
    fireEvent.click(screen.getAllByRole("button", { name: /notes studio/i })[0]);
    expect(await screen.findByTestId("lb-notes-studio")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("lb-notes-preview-toggle"));
    const checkbox = await screen.findByRole("checkbox");
    fireEvent.click(checkbox);
    await waitFor(() => {
      expect(globalThis.fetch).toHaveBeenCalledWith(
        "/api/notes/note-dora/checklist/toggle",
        expect.objectContaining({ method: "POST" }),
      );
    });

    fireEvent.click(screen.getByRole("button", { name: /meetings/i }));
    expect(await screen.findByTestId("lb-meetings-view")).toBeInTheDocument();
    expect(screen.getByText("German legal review timing")).toBeInTheDocument();

    openAccordionSection("automation");
    fireEvent.click(screen.getByRole("button", { name: /genui canvas/i }));
    expect(await screen.findByText("Mercury Brain Overview")).toBeInTheDocument();
  });
});
