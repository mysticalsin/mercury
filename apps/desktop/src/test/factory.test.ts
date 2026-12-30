/// <reference types="vite/client" />
// The Software Factory section: telemetry, waffle matrix, 5-layer stack, 3-column Kanban,
// inline Done/Reopen/Run actions, 4-Bot + Coordination Room setup, Cryptographic Proof modal,
// timeline replay scrubber, and Slide Showcase mode.
import { fireEvent, waitFor } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

class Stream extends EventTarget {
  static CLOSED = 2;
  readyState = 0;
  onopen = () => {};
  onerror = () => {};
  close() {}
}

const workspace = structuredClone(fixture.workspace) as any;
const sent: [string, any][] = [];
const factoryPayload = {
  workspace: { id: "studio", name: "Studio", actor: "you@example.invalid", role: "owner", admin: true, members: 2 },
  summary: {
    completed: 42, verifying: 3, todo: 2, reverted: 1, waitingApprovals: 1,
    contributors: 6, activeAgents: 4, rules: 19, skills: 7, schedules: 4,
    folders: 2, sources: 3, artifacts: 9, knowledge: 14, rooms: 1, sites: 1,
    auditTotal: 38, revertRatePct: 2.3,
  },
  governance: {
    deploymentMode: "local",
    tenantId: "tnt_local",
    tenantSlug: "local",
    isolationModel: "pooled",
    activeLegalHolds: 0,
    onDeviceOnly: true,
    wormAuditValid: true,
    wormAuditEvents: 14,
    wormHeadHash: "a1b2c3d4e5f6",
    actionRecordValid: true,
    actionRecordKeychainVerified: true,
    actionRecordEntries: 38,
    actionRecordProblems: [],
  },
  vault: { available: true, unlockedNotes: 12, lockedNotes: 2, meetings: 4, openTasks: 3, doneTasks: 8, automations: 1 },
  daily: [
    { day: "2026-12-25", completed: 12, verifying: 1, failed: 0 },
    { day: "2026-12-26", completed: 14, verifying: 1, failed: 1 },
    { day: "2026-12-27", completed: 16, verifying: 1, failed: 0 },
  ],
  waffle: [
    { id: "j1", shortId: "RUN-1001", kind: "job", title: "Ban stale workarounds", status: "merged", category: "Rule", agentName: "Gardener", at: 1766620800000, cmd: "job", cmdKey: "j1" },
    { id: "j2", shortId: "RUN-1002", kind: "job", title: "Verify enterprise isolation", status: "verifying", category: "Proof", agentName: "Verifier", at: 1766707200000, cmd: "job", cmdKey: "j2" },
    { id: "j3", shortId: "RUN-1003", kind: "job", title: "Cut cold launch by 100 ms", status: "merged", category: "Perf", agentName: "Builder", at: 1766793600000, cmd: "job", cmdKey: "j3" },
  ],
  board: {
    todo: [{ id: "t1", version: 3, isMine: true, shortId: "TSK-2001", kind: "todo", title: "Audit keyboard focus rings", category: "Proof", stage: "queued", statusLabel: "Open", agentId: "", agentName: "Mercury", agentFace: "orbit", steps: 0, at: 1766793600000, cmd: "task-chat", cmdKey: "t1" }],
    inProgress: [{ id: "j2", version: 2, isMine: true, shortId: "RUN-1002", kind: "job", title: "Verify enterprise isolation", category: "Proof", stage: "needs-you", statusLabel: "Needs you", agentId: "a1", agentName: "Verifier", agentFace: "shield", steps: 4, at: 1766707200000, cmd: "job", cmdKey: "j2" }],
    merged: [
      { id: "j3", version: 2, isMine: true, shortId: "RUN-1003", kind: "job", title: "Cut cold launch by 100 ms", category: "Perf", stage: "verified", statusLabel: "Done", agentId: "a2", agentName: "Builder", agentFace: "badge", steps: 6, at: 1766793600000, cmd: "job", cmdKey: "j3" },
      { id: "t2", version: 5, isMine: true, shortId: "TSK-2002", kind: "todo", title: "Ship WORM chain export", category: "Proof", stage: "verified", statusLabel: "Done", agentId: "", agentName: "Mercury", agentFace: "orbit", steps: 0, at: 1766793500000, cmd: "task-chat", cmdKey: "t2" },
    ],
  },
  layers: [
    { id: "l1", layer: "Intent", name: "Brain · Playbooks", job: "Approved organizational context", signal: "14 notes", status: "Ready", cmd: "go", cmdKey: "brain" },
    { id: "l2", layer: "Agents", name: "Mercury", job: "Chief of staff", signal: "12 runs", status: "Ready", cmd: "agent", cmdKey: "lead" },
    { id: "l3", layer: "Codebase", name: "Mercury Second Brain Vault", job: "Local markdown notes, backlinks & FTS5 search", signal: "12 notes · 2 locked", status: "Ready", cmd: "go", cmdKey: "mind/notes" },
    { id: "l4", layer: "Proof", name: "Tamper-evident Action Record", job: "Hash-chained approvals & file edits", signal: "38 receipts", status: "Active", cmd: "factory-proof", cmdKey: "" },
    { id: "l5", layer: "Rules", name: "Mercury Policy & Privacy Firewall", job: "Approval gates & tenant isolation", signal: "19 rules", status: "Active", cmd: "go", cmdKey: "mind/enterprise" },
  ],
  factoryRoles: [
    { role: "lead", title: "Lead Planner", job: "Splits goals into scoped tickets", installed: true, agentId: "lead", agentName: "Mercury", runs: 12, status: "Ready" },
    { role: "builder", title: "Builder", job: "Implements one scoped change per run", installed: false, agentId: "", agentName: "", runs: 0, status: "Not hired" },
    { role: "verifier", title: "Verifier", job: "Runs the real app and records proof", installed: false, agentId: "", agentName: "", runs: 0, status: "Not hired" },
    { role: "gardener", title: "Gardener", job: "Turns repeated mistakes into rules", installed: false, agentId: "", agentName: "", runs: 0, status: "Not hired" },
  ],
  factoryRoom: { exists: false, roomId: "", roomName: "", agentCount: 0, hasRules: false },
  pipeline: {
    stages: [
      { id: "intent", label: "Intent & Brain", count: 18, conversionPct: 100.0 },
      { id: "queued", label: "Queued", count: 2, conversionPct: 95.8 },
      { id: "building", label: "Building", count: 1, conversionPct: 97.8 },
      { id: "verifying", label: "Waiting", count: 2, conversionPct: 93.3 },
      { id: "shipped", label: "Shipped", count: 42, conversionPct: 97.7 },
    ],
    medianCycleMins: 14.5,
    activeSlots: 1,
    maxSlots: 3,
    bottleneckStage: "verifying",
  },
  contextEngine: {
    available: true,
    engine: "hindsight-4way-mmr",
    indexedDocs: 48,
    entityCount: 19,
    observationCount: 11,
    mentalModelCount: 4,
    edgeCount: 62,
    lastRecallMs: 2.1,
    p50RecallMs: 2.4,
    p95RecallMs: 4.1,
    cacheHits: 14,
    cacheMisses: 2,
    totalRecalls: 16,
    recentMs: [3.2, 2.8, 2.4, 2.1, 4.1, 2.3],
  },
  knowledgeImpact: {
    mostCited: [
      { id: "k-adr-42", title: "ADR-042 Pure-Rust Hindsight Recall", area: "Playbooks", citations: 9 },
      { id: "k-sec-12", title: "Fail-Closed Tenant Isolation", area: "Learnings", citations: 5 },
    ],
    reviewQueueCount: 3,
    staleCount: 1,
    approvedCount: 14,
  },
  repos: [
    { name: "mercury", repoName: "mercury", path: "/tmp/mercury", branch: "tony/join-next", headSha: "a8b77b6", dirtyCount: 0, symbolsCount: 142, docsCount: 12, scannedFiles: 88 },
  ],
  recentReceipts: [
    { seq: 38, at: 1766793600000, kind: "approval", agent: "Builder", destination: "local", decision: "approved", outcome: "ok", chainPrefix: "9f8e7d6c5b4a" },
  ],
};

function answer(path: string): unknown {
  if (path === "session") return fixture.session;
  if (path === "w/studio") return workspace;
  if (path === "w/studio/factory") return factoryPayload;
  if (path === "w/studio/revision") {
    return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 };
  }
  if (path === "actions/verify") return { ok: true, entries: 38, problems: [], notes: [], gaps: [], confirm: [], unchecked: false };
  if (path === "enterprise/audit/verify") {
    return { ok: true, verification: { valid: true, totalEvents: 14, headHash: "a1b2c3d4e5f67890" } };
  }
  if (path === "w/studio/action/todo.create") return { id: "t-new", version: 1, state: "open" };
  if (path === "w/studio/action/todo.decide") return { id: "t1", version: 4, state: "done" };
  if (path === "w/studio/action/agent.hire") return { id: "a-new-" + sent.length, name: "Specialist" };
  if (path === "w/studio/action/room.save") return { id: "r-factory", name: "Software Factory" };
  if (path === "w/studio/action/brain.distill") {
    return { jobId: "j3", ids: ["k-distilled-1"], created: ["k-distilled-1"], existing: [], deduplicated: false, count: 1, candidates: [] };
  }
  if (path === "w/studio/context/pack") {
    return {
      query: "auth migration strategy",
      engine: "hindsight-4way-mmr",
      elapsedMs: 2.3,
      format: "markdown",
      tokenBudget: 4000,
      estimatedTokens: 320,
      confidence: "high",
      confidenceScore: 0.91,
      channelsUsed: ["bm25", "vector", "graph", "temporal"],
      entities: [{ id: "e1", canonicalName: "Auth Gateway", entityType: "service", mentionCount: 6, summary: "Handles scoped tokens", lastSeen: "2026-12-28", coOccurring: ["SQLite"] }],
      mentalModels: [{ id: "m1", name: "Engineering", domain: "engineering", summary: "Pure Rust zero-sidecar core.", status: "active", openRisks: [], refreshedAt: "2026-12-28" }],
      evidence: [
        {
          citation: 1,
          id: "n-adr-42",
          kind: "note",
          factType: "decision",
          title: "ADR-042 Pure-Rust Hindsight Recall",
          path: "ADR-042.md",
          excerpt: "Use 4-way RRF + MMR rerank in Rust with zero locked-note leakage.",
          occurredAt: "2026-12-27",
          updatedAt: "2026-12-28",
          score: 0.94,
          channels: ["bm25", "vector", "graph"],
          hop: 0,
          quarantined: false,
          secretsRedacted: 0,
          estimatedTokens: 110,
        },
      ],
      contradictions: [
        {
          entity: "Auth Gateway",
          olderId: "n-adr-19",
          olderTitle: "ADR-019 Legacy Cookie Auth",
          olderDate: "2025-11-01",
          newerId: "n-adr-42",
          newerTitle: "ADR-042 Pure-Rust Hindsight Recall",
          newerDate: "2026-12-27",
          reason: "ADR-042 explicitly supersedes ADR-019",
        },
      ],
      missingEntities: ["ZeroTrustProxy"],
      quarantinedCount: 0,
      secretsRedacted: 0,
      formattedPrompt: "<mercury_context>\n[1] ADR-042 Pure-Rust Hindsight Recall\n</mercury_context>",
    };
  }
  if (path === "w/studio/context/reflect") {
    return {
      topic: "auth migration strategy",
      engine: "hindsight-4way-mmr",
      elapsedMs: 3.1,
      confidence: "high",
      confidenceScore: 0.89,
      summary: "Auth Gateway moved to pure-Rust scoped session tokens per ADR-042.",
      worldFacts: ["Auth Gateway validates every loopback and server-door request."],
      experiences: ["Completed enterprise isolation verification run."],
      observations: ["Cache hit rate exceeded 87% across warm recalls."],
      decisions: ["ADR-042 supersedes ADR-019 for authentication."],
      openRisks: ["ZeroTrustProxy documentation is not yet indexed."],
      entities: [],
      mentalModels: [],
      contradictions: [
        {
          entity: "Auth Gateway",
          olderId: "n-adr-19",
          olderTitle: "ADR-019 Legacy Cookie Auth",
          olderDate: "2025-11-01",
          newerId: "n-adr-42",
          newerTitle: "ADR-042 Pure-Rust Hindsight Recall",
          newerDate: "2026-12-27",
          reason: "ADR-042 explicitly supersedes ADR-019",
        },
      ],
      missingEntities: ["ZeroTrustProxy"],
      citations: [
        {
          citation: 1,
          id: "n-adr-42",
          kind: "note",
          factType: "decision",
          title: "ADR-042 Pure-Rust Hindsight Recall",
          path: "ADR-042.md",
          excerpt: "Use 4-way RRF + MMR rerank in Rust.",
          occurredAt: "2026-12-27",
          updatedAt: "2026-12-28",
          score: 0.94,
          channels: ["bm25", "graph"],
          hop: 1,
          via: "Auth Gateway",
          quarantined: false,
          secretsRedacted: 0,
          estimatedTokens: 90,
        },
      ],
      formattedPrompt: "<mercury_reflect>\nSummary: Auth Gateway moved to ADR-042.\n</mercury_reflect>",
    };
  }
  return {};
}

const q = (selector: string) => document.querySelector<HTMLElement>(selector)!;
const qa = (selector: string) => [...document.querySelectorAll<HTMLElement>(selector)];

beforeAll(async () => {
  document.body.innerHTML = new DOMParser().parseFromString(page, "text/html").body.innerHTML;
  vi.stubGlobal("EventSource", Stream);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.stubGlobal("fetch", vi.fn(async (input: string, init?: RequestInit) => {
    const path = input.replace("/api/", "");
    if (init?.method === "POST") sent.push([path, typeof init.body === "string" ? JSON.parse(init.body) : init.body]);
    return new Response(JSON.stringify(answer(path)), { headers: { "Content-Type": "application/json" } });
  }));
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  location.hash = "#factory";
  await import("../shell/main.js" as string);
  await waitFor(() => expect(q(".fac-title-row h1")?.textContent).toContain("Software Factory"));
});

it("renders server-hydrated telemetry, governance proof strip, vault stats, waffle matrix, 5-layer stack, and 3-column Kanban", async () => {
  await waitFor(() => expect(q(".fac-kpi-num").textContent).toBe("42"));
  expect(q('.nav-rail [aria-label="Factory"]')).toHaveAttribute("aria-current", "page");
  expect(q(".fac-gov-strip").textContent).toContain("WORM Proof ✓");
  expect(q(".fac-gov-strip").textContent).toContain("12 notes (2 locked)");
  expect(qa("button.fac-cell")).toHaveLength(3);
  expect(qa(".fac-col")).toHaveLength(3);
  expect(q(".fac-kanban").textContent).toContain("Audit keyboard focus rings");
  expect(q(".fac-kanban").textContent).toContain("Verify enterprise isolation");
  expect(q(".fac-kanban").textContent).toContain("Cut cold launch by 100 ms");
  expect(qa("tr.fac-row")).toHaveLength(5);
  // Nothing checks finished work, so nothing on the page says that it was.
  const said = qa("#page [title], #page [aria-label]").map((el) => `${el.title} ${el.getAttribute("aria-label")}`).join("\n");
  expect(q("#page").textContent + said).not.toMatch(/verif(ied|ying)/i);
});

it("filters the stack table by layer pill and search query", async () => {
  fireEvent.click(q('[data-cmd="factory-layer"][data-key="Proof"]'));
  await waitFor(() => expect(qa("tr.fac-row")).toHaveLength(1));
  expect(q("tr.fac-row").textContent).toContain("Tamper-evident Action Record");

  fireEvent.click(q('[data-cmd="factory-layer"][data-key="All"]'));
  await waitFor(() => expect(qa("tr.fac-row")).toHaveLength(5));

  fireEvent.input(q("[data-factory-search]"), { target: { value: "firewall" } });
  await waitFor(() => expect(qa("tr.fac-row")).toHaveLength(1));
  expect(q("tr.fac-row").textContent).toContain("Mercury Policy & Privacy Firewall");
  fireEvent.input(q("[data-factory-search]"), { target: { value: "" } });
  await waitFor(() => expect(qa("tr.fac-row")).toHaveLength(5));
});

it("scrubs the timeline in Replay mode and returns to Live", async () => {
  fireEvent.click(q('[data-cmd="factory-step"][data-key="-1"]'));
  await waitFor(() => expect(q(".fac-live-pill").textContent).toContain("Replay"));
  expect(qa("button.fac-cell")).toHaveLength(2);
  fireEvent.click(q('[data-cmd="factory-live"]'));
  await waitFor(() => expect(q(".fac-live-pill").textContent).toContain("Live"));
  expect(qa("button.fac-cell")).toHaveLength(3);
});

it("toggles Slide Showcase presentation mode and exits on Escape", async () => {
  const slideBtn = q('[data-cmd="factory-slide"]');
  fireEvent.click(slideBtn);
  await waitFor(() => expect(q("#app").classList.contains("factory-slide")).toBe(true));
  expect(q('[data-cmd="factory-slide"]').getAttribute("aria-pressed")).toBe("true");
  fireEvent.keyDown(document.body, { key: "Escape" });
  await waitFor(() => expect(q("#app").classList.contains("factory-slide")).toBe(false));
});

it("executes inline Done and Reopen ticket lifecycle actions and opens live Cryptographic Proof verification", async () => {
  fireEvent.click(q('[data-cmd="factory-done"][data-key="t1"]'));
  await waitFor(() => expect(sent.some(([p, b]) => p === "w/studio/action/todo.decide" && b.id === "t1" && b.version === 3 && b.choice === "done")).toBe(true));

  fireEvent.click(q('[data-cmd="factory-reopen"][data-key="t2"]'));
  await waitFor(() => expect(sent.some(([p, b]) => p === "w/studio/action/todo.decide" && b.id === "t2" && b.version === 5 && b.choice === "restore")).toBe(true));

  fireEvent.click(q('[data-cmd="factory-proof"]'));
  await waitFor(() => expect(q("dialog").textContent).toContain("Verified intact ✓"));
  expect(q("dialog").textContent).toContain("14 events");
  expect(q("dialog").textContent).toContain("a1b2c3d4e5f6");
  expect(q("dialog").textContent).toContain("Hash chain intact ✓");
  expect(q("dialog").textContent).toContain("9f8e7d6c5b4a");
  expect(q('dialog a[href="/api/actions/export"]')).not.toBeNull();
  fireEvent.click(q('dialog [data-cmd="dismiss"]'));
});

it("dispatches a real scoped ticket and hires missing 4-Bot Factory specialists + creates Factory Room on explicit confirmation", async () => {
  fireEvent.click(q('[data-cmd="factory-dispatch"]'));
  const titleInput = await waitFor(() => {
    const el = q("dialog").querySelector<HTMLInputElement>('input[name="title"]');
    expect(el).not.toBeNull();
    return el!;
  });
  fireEvent.input(titleInput, { target: { value: "Add deterministic waffle snapshot test" } });
  fireEvent.submit(q("dialog form"));
  await waitFor(() => expect(sent.some(([p, b]) => p === "w/studio/action/todo.create" && b.title === "Add deterministic waffle snapshot test")).toBe(true));

  fireEvent.click(q('[data-cmd="factory-setup"]'));
  await waitFor(() => expect(q("dialog").textContent).toContain("Create 3 roles & Factory Room"));
  fireEvent.submit(q("dialog form"));
  await waitFor(() => expect(sent.filter(([p]) => p === "w/studio/action/agent.hire")).toHaveLength(3));
  for (const [, payload] of sent.filter(([p]) => p === "w/studio/action/agent.hire")) {
    expect(payload.permission).toBe("Ask me first");
    expect(payload.tools).toEqual(["Brain", "Attachments", "Artifacts", "Drafts", "Memory", "Delegation"]);
  }
  await waitFor(() => expect(sent.some(([p, b]) => p === "w/studio/action/room.save" && b.name === "Software Factory")).toBe(true));
});

it("renders 5-stage delivery pipeline with conversion rates, replay sync, knowledge impact, and stage filtering", async () => {
  const stages = qa(".fac-stage-node");
  expect(stages).toHaveLength(5);
  expect(q(".fac-pipeline").textContent).toContain("Intent & Brain");
  expect(q('[data-cmd="factory-stage"][data-key="verifying"] .fac-stage-name').textContent).toBe("Waiting");
  expect(q(".fac-pipeline").textContent).toContain("1/3");
  expect(q(".fac-pipeline").textContent).toContain("14.5m");
  expect(q('[data-cmd="factory-stage"][data-key="verifying"]').classList.contains("bottleneck")).toBe(true);

  // Hindsight Context Engine & Knowledge Impact telemetry
  expect(q(".fac-intel-grid").textContent).toContain("2.4 ms");
  expect(q(".fac-intel-grid").textContent).toContain("19 entities");
  expect(q(".fac-intel-grid").textContent).toContain("ADR-042 Pure-Rust Hindsight Recall");
  expect(q(".fac-intel-grid").textContent).toContain("3 in review");
  expect(q(".fac-intel-grid").textContent).toContain("tony/join-next");

  // Stage filtering narrows Kanban to matching stage and resets cleanly
  fireEvent.click(q('[data-cmd="factory-stage"][data-key="verifying"]'));
  await waitFor(() => expect(q('[data-cmd="factory-stage"][data-key="verifying"]').getAttribute("aria-pressed")).toBe("true"));
  expect(q(".fac-kanban").textContent).toContain("Verify enterprise isolation");
  expect(q(".fac-kanban").textContent).not.toContain("Cut cold launch by 100 ms");

  fireEvent.click(q('[data-cmd="factory-stage"][data-key="verifying"]'));
  await waitFor(() => expect(q(".fac-kanban").textContent).toContain("Cut cold launch by 100 ms"));

  // Replay synchronizes pipeline shipped count cleanly
  fireEvent.click(q('[data-cmd="factory-step"][data-key="-1"]'));
  await waitFor(() => expect(q('[data-cmd="factory-stage"][data-key="shipped"] .fac-stage-count').textContent).toBe("1"));
  fireEvent.click(q('[data-cmd="factory-live"]'));
  await waitFor(() => expect(q('[data-cmd="factory-stage"][data-key="shipped"] .fac-stage-count').textContent).toBe("42"));
});

it("runs embedded Hindsight Recall & Reflect inspector, shows contradiction alerts, dispatches cited Builder ticket, and distills a completed run", async () => {
  const writeText = vi.fn(async () => {});
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });

  fireEvent.click(q('[data-cmd="factory-inspector"]'));
  const recallInput = await waitFor(() => {
    const el = q("[data-factory-recall-input]") as HTMLInputElement | null;
    expect(el).not.toBeNull();
    return el!;
  });
  fireEvent.input(recallInput, { target: { value: "auth migration strategy" } });
  fireEvent.click(q('[data-cmd="factory-recall"]'));

  await waitFor(() => expect(q(".fac-inspector-out").textContent).toContain("ADR-042 Pure-Rust Hindsight Recall"));
  expect(q(".fac-inspector-out").textContent).toContain("ADR-019 Legacy Cookie Auth");
  expect(q(".fac-inspector-out").textContent).toContain("ZeroTrustProxy");
  expect(q(".fac-inspector-out").textContent).toContain("high");
  expect(sent.some(([p, b]) => p === "w/studio/context/pack" && b.query === "auth migration strategy")).toBe(true);

  // Copy for external LLMs (Claude / Codex / Cursor)
  fireEvent.click(q('[data-cmd="factory-copy-context"]'));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith(expect.stringContaining("<mercury_context>")));

  // Dispatch cited ticket to Builder queue
  fireEvent.click(q('[data-cmd="factory-dispatch-cited"]'));
  await waitFor(() => expect(sent.some(([p, b]) => p === "w/studio/action/todo.create" && String(b.title).includes("auth migration strategy") && String(b.text).includes("ADR-042"))).toBe(true));

  // Switch to Reflect synthesis
  fireEvent.click(q('[data-cmd="factory-reflect"]'));
  await waitFor(() => expect(q(".fac-inspector-out").textContent).toContain("Auth Gateway moved to pure-Rust scoped session tokens"));
  expect(sent.some(([p, b]) => p === "w/studio/context/reflect" && b.topic === "auth migration strategy")).toBe(true);

  // Distill a completed run into the Brain review queue
  fireEvent.click(q('[data-cmd="factory-distill"][data-key="j3"]'));
  await waitFor(() => expect(sent.some(([p, b]) => p === "w/studio/action/brain.distill" && b.jobId === "j3")).toBe(true));

  // Close inspector cleanly
  fireEvent.click(q('[data-cmd="factory-inspector"]'));
  await waitFor(() => expect(document.querySelector(".fac-inspector")).toBeNull());
});
