// Typed client for the vault routes of the local server.

import { allowing, askOnce } from "../ask";
import { prove, refused } from "../../proof";
import { toSignIn } from "../../place";
export interface WorkspaceManifest {
  id: string;
  name: string;
  format_version: number;
  created: string;
  updated: string;
  department?: string | null;
  enabled_plugins: string[];
}

export interface NoteAttachment {
  id: string;
  name: string;
  mime: string;
  path: string;
  size_bytes: number;
}

export interface NoteItem {
  id: string;
  path: string;
  title: string;
  folder: string;
  category: string;
  tags: string[];
  aliases: string[];
  department?: string | null;
  author?: string | null;
  pinned: boolean;
  locked: boolean;
  source_app?: string | null;
  source_ref?: string | null;
  attachments: NoteAttachment[];
  created: string;
  updated: string;
  body: string;
  /** Only the beginning of the text is here, as in a very large folder. `client.note` reads it whole. */
  partial?: boolean;
  raw_markdown: string;
  word_count: number;
  outgoing_links: string[];
  /** Custom frontmatter properties (for example Obsidian YAML properties) on unlocked notes. */
  properties?: Record<string, string>;
  /** Goes up with every change. A save that names an older one is refused with 409. */
  version?: number;
}

export interface SmartFolder {
  id: string;
  name: string;
  icon: string;
  tags: string[];
  sourceApp?: string | null;
  department?: string | null;
  pinnedOnly: boolean;
  hasChecklist: boolean;
  folder?: string | null;
  text?: string | null;
  withinDays?: number | null;
  olderDays?: number | null;
}

export interface TrashItem {
  id: string;
  kind: string;
  title: string;
  path: string;
  deletedAt: string;
  /** Why the record of this item cannot be read. */
  problem?: string;
}

export interface NoteVersion {
  id: string;
  saved: string;
  title: string;
  body?: string;
}

export interface MeetingActionItem {
  text: string;
  owner?: string | null;
  due?: string | null;
  done: boolean;
  /** The day `due` means, while the person has not confirmed it. */
  dueDay?: string | null;
}

/** One thing a model found, with where the transcript says it. */
export interface MinutesPoint {
  text: string;
  at?: string | null;
  quote: string;
  owner?: string | null;
  due?: string | null;
}

export interface MinutesSection {
  title: string;
  points: MinutesPoint[];
}

export type MinutesList = "summary" | "decisions" | "actions" | "questions" | "risks";

export interface MinutesDraft {
  model: string;
  template: string;
  minutes: Record<MinutesList, MinutesPoint[]> & { sections: MinutesSection[] };
  /** Entries left out because the transcript does not say them. */
  dropped: number;
  problem: string;
  cut: boolean;
}

export interface MinutesLook {
  draft: MinutesDraft | null;
  templates: string[];
  template: string;
  /** Empty when no model can be asked. */
  model: string;
  /** The words leave this computer for that model. */
  leaves: boolean;
  unavailable: string;
  /** Being written now. */
  busy: boolean;
}

export interface Upcoming {
  title: string;
  start: number;
  allDay: boolean;
  invited: string[];
  from: string;
}

export interface Coming {
  events: Upcoming[];
  mac: boolean;
  problem: string;
  /** The model that may word a brief. Empty when none is chosen. */
  model: string;
}

export interface BriefLine {
  store: "meeting" | "note" | "knowledge";
  source: string;
  title: string;
  text: string;
  who: string;
}

export interface Brief {
  earlier: { id: string; title: string; date: string; why: "series" | "people" }[];
  mine: BriefLine[];
  theirs: BriefLine[];
  decisions: BriefLine[];
  notes: { id: string; title: string }[];
  /** Counted, never named. */
  leftOut?: { closed: number; locked: number };
}

export interface MeetingPerson {
  name: string;
  page: { id: string; name: string } | null;
  offered: { id: string; name: string }[];
}

export interface SharedPart {
  source: string;
  title: string;
  state: string;
}

export interface MeetingOntologyCandidate {
  typeId: string;
  title: string;
  snippet: string;
}

export interface LockedMeeting {
  id: string;
  lockedAt: string;
}

/** Every place a meeting is in. */
export interface MeetingPlaces {
  transcript: boolean;
  sound: { seconds: number; until: number } | null;
  tasks: { id: string; title: string }[];
  sentTo: string | null;
}

export interface MeetingRecord {
  id: string;
  path: string;
  title: string;
  date: string;
  /** The meetings that repeat with this one, by name. */
  series?: string | null;
  /** Null unless the meeting was recorded or the length was entered. */
  durationMinutes: number | null;
  department?: string | null;
  attendees: string[];
  summary: string;
  decisions: string[];
  actionItems: MeetingActionItem[];
  risks: string[];
  ontologyCandidates: MeetingOntologyCandidate[];
  /** The model that wrote what is on the note. Null when Mercury's own rules or the person did. */
  writtenBy?: string | null;
  /** The sections of its template, as they stand on the note. */
  templateSections?: { title: string; lines: string[] }[];
  transcript: string;
  pushedTo?: string | null;
  created: string;
  updated: string;
  /** Open questions. */
  questions?: string[];
  /** Changes when the note changes. An edit names the one it was made from. */
  version?: string;
}

export interface ProactiveInsight {
  id: string;
  kind: "deadline" | "enterprise_push" | "meeting_followup" | "knowledge_bridge" | "security" | string;
  urgency: "high" | "medium" | "low" | string;
  title: string;
  detail: string;
  actionLabel: string;
  targetTab: string;
  itemId?: string | null;
}

export interface DailyBrief {
  generatedAt: string;
  headline: string;
  dueSoonCount: number;
  unpushedEnterpriseCount: number;
  meetingActionsCount: number;
  unlinkedBridgesCount: number;
  insights: ProactiveInsight[];
}

export interface TaskItem {
  id: string;
  path: string;
  title: string;
  status: "todo" | "in-progress" | "done" | "cancelled";
  priority: "low" | "medium" | "high" | "urgent";
  assignee?: string | null;
  due?: string | null;
  source?: string | null;
  orb?: string | null;
  tags: string[];
  created: string;
  updated: string;
  body: string;
  version?: string;
}

export interface OrbToolCall {
  tool: string;
  summary: string;
  ok: boolean;
}

export interface OrbItem {
  id: string;
  folder: string;
  path: string;
  name: string;
  avatar: string;
  color: string;
  effort: "off" | "low" | "medium" | "high";
  tools: string[];
  reads: string[];
  triggers: string[];
  paused: boolean;
  instructions: string;
  memory_md: string;
  heartbeat_md: string;
  created: string;
  updated: string;
}

export interface OrbRunItem {
  id: string;
  path: string;
  orb_id: string;
  orb_name: string;
  started_by: string;
  trigger: string;
  trigger_key?: string | null;
  status: string;
  quiet: boolean;
  tool_calls: OrbToolCall[];
  summary: string;
  tasks_created: number;
  latency_ms: number;
  created: string;
}

export interface SkillItem {
  id: string;
  slug: string;
  path: string;
  name: string;
  description: string;
  department?: string | null;
  rainmaker?: string | null;
  version: string;
  status: string;
  body: string;
}

export type RecallFilters = Partial<Record<"source" | "folder" | "tag" | "from" | "to", string>>;

export interface SavedView {
  filters?: RecallFilters;
  id: string;
  slug: string;
  title: string;
  prompt: string;
  lens: string;
  created: string;
}

export interface GraphNode {
  id: string;
  kind: "note" | "task" | "orb" | "skill" | string;
  label: string;
  path?: string | null;
  group: string;
  degree: number;
  fx: number;
  fy: number;
  meta: string;
}

export interface GraphEdge {
  from: string;
  to: string;
  kind: "wikilink" | "unlinked_mention" | "task_source" | "orb_owner" | string;
  label?: string | null;
}

export interface KnowledgeGraph {
  nodes: GraphNode[];
  edges: GraphEdge[];
  layout_ms: number;
}

export interface MentionRecord {
  source_note_id: string;
  source_title: string;
  source_path: string;
  target_note_id: string;
  target_title: string;
  matched_text: string;
  excerpt: string;
}

export interface BrainHealth {
  /** Null in an empty vault, and each share is null while there is nothing to count. */
  score: number | null;
  status: "healthy" | "attention" | "critical" | "empty";
  link_density_pct: number | null;
  task_completion_pct: number | null;
  orphan_notes: number;
  unlinked_opportunities: number;
  active_orbs: number;
  recommendations: string[];
}

export interface VaultOverview {
  workspace_path: string;
  device_name?: string;
  manifest: WorkspaceManifest;
  notes: NoteItem[];
  folders: string[];
  smart_folders: SmartFolder[];
  meetings: MeetingRecord[];
  insights: DailyBrief;
  tasks: TaskItem[];
  orbs: OrbItem[];
  runs: OrbRunItem[];
  skills: SkillItem[];
  saved_views: SavedView[];
  graph: KnowledgeGraph;
  unlinked_mentions: MentionRecord[];
  health: BrainHealth;
  /** Files of the folder that could not be read, and why. */
  problems?: { path: string; reason: string }[];
}

export interface GenUiBlock {
  id: string;
  component: string;
  title: string;
  subtitle?: string | null;
  span: "full" | "half";
  data: Record<string, unknown>;
}

export interface GenUiDocument {
  id: string;
  prompt: string;
  title: string;
  summary: string;
  lens: string;
  generated_at: string;
  planner: string;
  blocks: GenUiBlock[];
}

export interface SearchHit {
  kind: string;
  id: string;
  path: string;
  title: string;
  snippet: string;
  score: number;
  tags: string[];
}

export interface NoteMentionsView {
  note_id: string;
  title: string;
  backlinks: { note_id: string; title: string; path: string; excerpt: string }[];
  unlinked: MentionRecord[];
}

export interface ConnectorDescriptor {
  id: string;
  name: string;
  category: string;
  description: string;
  readOnly: boolean;
  requiresFda: boolean;
  defaultPath?: string | null;
  effectivePath?: string | null;
  detectedOnDisk: boolean;
  enabled: boolean;
  paused: boolean;
  watchedFolders: string[];
  selectedChats: string[];
  lastSyncedAt?: string | null;
  syncedCount: number;
  lastError?: string | null;
}

export interface AgentCitation {
  index: number;
  kind: string;
  id: string;
  title: string;
  source: string;
  excerpt: string;
  /** The passage as it stands in the source. */
  passage?: string;
}

export interface AgentToolTrace {
  tool: string;
  summary: string;
  ok: boolean;
}

export interface ChatMessage {
  id: string;
  role: "user" | "assistant" | string;
  text: string;
  createdAt: string;
  planner?: string | null;
  citations: AgentCitation[];
  toolCalls: AgentToolTrace[];
  /** Notes and tasks that Ask proposes. Nothing is saved until a person says so. */
  drafts?: AskDraft[];
}

export interface AskDraft {
  kind: "note" | "task";
  title: string;
  body: string;
  due?: string | null;
  state: "open" | "saved" | "discarded";
}

export interface ChatThread {
  id: string;
  title: string;
  updatedAt: string;
  messages: ChatMessage[];
  /** The one meeting this conversation is about. */
  meeting?: string;
}

export interface PrivacySettings {
  storageMode: "this_mac" | "enterprise_connected" | string;
  modelMode: "on_device_only" | "cloud_enabled" | string;
  mcpSafeAppendOnly: boolean;
  /** The organization holds "on-device only" on. */
  managed?: boolean;
}

/** What the organization set on this Mac. */
export interface ManagedPolicy {
  onDeviceOnly: boolean;
  enterpriseServer: string | null;
}

export interface CustomMcpServer {
  id: string;
  name: string;
  url: string;
  hasToken: boolean;
  tools: { name: string; description: string }[];
  status: string;
  lastProbedAt?: string | null;
}

export interface DepartmentRoutingRule {
  id: string;
  name: string;
  matchField: "folder" | "tag" | "source" | "keyword" | "department" | string;
  matchValue: string;
  targetBrainId: string;
  targetLabel: string;
  pushMode: string;
  enabled: boolean;
  createdAt: string;
}

export interface RoutingSuggestion {
  itemKind: "note" | "meeting" | string;
  itemId: string;
  itemTitle: string;
  folder: string;
  targetBrainId: string;
  targetLabel: string;
  matchedRule: string;
  pushMode: string;
}

/** A key an outside AI tool uses. `reads` counts what it read, by day and kind. */
export interface OutsideKey {
  id: string;
  kind: string;
  name: string;
  access: "read" | "append" | "full";
  notes: boolean;
  brain?: { workspace: string } | null;
  rooms?: { room: string }[];
  /** The only notes it sees. Missing: all of them. */
  only?: string[];
  /** When it stops working. */
  ends?: string | null;
  reads?: Record<string, Record<string, number>>;
  lastUsed?: string | null;
}

export interface OutsideKeys {
  clients: OutsideKey[];
  workspaces: { id: string; name: string; role: string }[];
  rooms?: { id: string; name: string; workspace: string }[];
  url: string;
  max: number;
  /** Said by a server, where each person chooses whether their tools may change what exists. */
  addingOnly?: boolean;
}

export interface ConnectStatus {
  vaultPath: string;
  binaryPath: string;
  mcpHttpUrl: string;
  clients: {
    id: string;
    name: string;
    transport: string;
    config_path?: string | null;
    detected: boolean;
    installed: boolean;
    one_click_supported: boolean;
    cli_command: string;
    snippet_json: string;
  }[];
  localLlms: {
    id: string;
    name: string;
    endpoint: string;
    online: boolean;
    models: string[];
  }[];
  activeLlm: {
    provider: string;
    endpoint?: string | null;
    model?: string | null;
    hasApiKey: boolean;
    /** False for an address that came with the vault and was not entered on this computer. */
    endpointApproved?: boolean;
  };
}

export interface EnterpriseTarget {
  brainId: string;
  label: string;
  type: string;
  publication: string;
  canDirectPublish: boolean;
  restricted: boolean;
}

export interface EnterprisePushReceipt {
  id: string;
  noteId?: string | null;
  noteTitle: string;
  targetBrainId: string;
  targetLabel: string;
  route: string;
  proposalId?: string | null;
  createdObjectsCount: number;
  excludedPrivateCount: number;
  pushedAt: string;
}

export interface EnterpriseStatus {
  connected: boolean;
  serverUrl?: string | null;
  email?: string | null;
  tenantId?: string | null;
  tokenHint?: string | null;
  targets: EnterpriseTarget[];
  recentPushes: EnterprisePushReceipt[];
}

export interface EnterprisePushResult {
  dryRun: boolean;
  targetBrainId: string;
  targetLabel: string;
  route: string;
  willQueueForReview: boolean;
  proposalId?: string | null;
  createdObjects: { id: string; typeId: string; title: string }[];
  createdLinksCount: number;
  retainedMemoriesCount: number;
  firewall: {
    cleanTitle: string;
    cleanText: string;
    excludedSegments: { line: number; category: string; excerpt: string }[];
    redactedSecrets: string[];
    blockedBySecrets: boolean;
    contactsMaskedCount: number;
    sensitivityFlags: { type: string; label: string; excerpt: string }[];
  };
  structured: {
    records: { typeId: string; title: string; props: Record<string, unknown> }[];
    memoryNotes: string[];
    warnings: string[];
  };
}

export interface BatchPushOutcome {
  itemId: string;
  targetBrainId: string;
  ok: boolean;
  result?: EnterprisePushResult | null;
  error?: string | null;
}

/** What a new title did to the links that led to a note. */
export interface Renamed {
  links: number;
  locked: string[];
  failed: string[];
}

export class ApiError extends Error {
  /** The other folder, when two folders carry one identity and the person has to say which is the copy. */
  twin?: string;
  constructor(message: string, readonly status: number) {
    super(message);
  }
}

const ACTIVE_TENANT_STORAGE_KEY = "mercury:active-tenant";

export function getActiveTenantId(): string {
  try {
    return window.sessionStorage.getItem(ACTIVE_TENANT_STORAGE_KEY) || "tnt_local";
  } catch {
    return "tnt_local";
  }
}

export function setActiveTenantId(tenantId: string): void {
  try {
    if (!tenantId || tenantId === "tnt_local") {
      window.sessionStorage.removeItem(ACTIVE_TENANT_STORAGE_KEY);
    } else {
      window.sessionStorage.setItem(ACTIVE_TENANT_STORAGE_KEY, tenantId);
    }
  } catch {
    // Ignore storage unavailability.
  }
  try {
    window.dispatchEvent(new Event("mercury-posture-changed"));
    window.dispatchEvent(new Event("mercury-tenant-switched"));
  } catch {
    // Ignore non-browser environments.
  }
}

export function notifyPostureChanged(): void {
  try {
    window.dispatchEvent(new Event("mercury-posture-changed"));
  } catch {
    // Ignore non-browser environments.
  }
}

async function apiReq<T>(path: string, init: RequestInit = {}, allowed?: string, proved?: boolean): Promise<T> {
  const activeTid = getActiveTenantId();
  const res = await fetch(path, {
    ...init,
    headers: {
      "X-Mercury": "local",
      ...(activeTid && activeTid !== "tnt_local" ? { "X-Tenant-Id": activeTid } : {}),
      ...(init.body && !(init.body instanceof Uint8Array) ? { "Content-Type": "application/json" } : {}),
      ...init.headers,
      ...(allowed ? allowing(allowed) : {}),
    },
  });
  const text = await res.text();
  let data: unknown = null;
  if (text) {
    try {
      data = JSON.parse(text);
    } catch {
      data = { error: text.slice(0, 160) };
    }
  }
  if (!res.ok) {
    const { detail, error, ask, proof, signIn } = (data ?? {}) as { detail?: string; error?: string; ask?: string; proof?: string; signIn?: boolean };
    if (res.status === 401 && signIn) toSignIn();
    if (res.status === 403 && proof && !proved) {
      if (await prove(proof)) return apiReq<T>(path, init, allowed, true);
      throw new ApiError(refused, res.status);
    }
    if (res.status === 403 && ask && !allowed && (await askOnce(detail || ask))) return apiReq<T>(path, init, ask, proved);
    const failed = new ApiError(detail || error || `Mercury could not do that (error ${res.status}). Try again.`, res.status);
    failed.twin = (data as { twin?: string } | null)?.twin;
    throw failed;
  }
  return data as T;
}

export interface LocalFirewallPreview {
  cleanTitle: string;
  cleanText: string;
  excludedSegments: { line: number; category: string; excerpt: string }[];
  redactedSecrets: string[];
  blockedBySecrets: boolean;
  promptThreats: { rule_id: string; severity: string; title: string }[];
}

export interface Reading {
  /** This Mac has a voice to read with. */
  available: boolean;
  reading?: boolean;
  paused?: boolean;
}

/** What agents may read of one note, and who has read it. */
export interface NoteReaders {
  closed: boolean;
  closedFolder: string | null;
  /** Since when the list is kept, in milliseconds. */
  since: number;
  readers: { reader: string; via: "agent" | "tool"; at: number }[];
}

export const client = {
  reading: () => apiReq<Reading>("/api/talk/read"),
  read: (step: "start" | "pause" | "resume" | "stop", text = "") =>
    apiReq<Reading>("/api/talk/read", { method: "POST", body: JSON.stringify({ step, text }) }),
  overview: () => apiReq<VaultOverview>("/api/overview"),
  search: (q: string, filters: RecallFilters = {}, brief = false) =>
    apiReq<{ query: string; engine?: string; elapsedMs?: number; results: SearchHit[] }>(
      `/api/search?${new URLSearchParams({ q, ...filters, ...(brief ? { brief: "true" } : {}) })}`,
    ),
  /** Goes up when another program changed something in the folder. */
  changes: () => apiReq<{ revision: number }>("/api/changes"),
  note: (id: string) => apiReq<{ note: NoteItem }>(`/api/notes/${encodeURIComponent(id)}`),
  related: (id: string) =>
    apiReq<{ related: { kind: string; id: string; title: string; passage: string }[] }>(
      `/api/notes/${encodeURIComponent(id)}/related`,
    ),
  matchingNotes: (words: string, checklist = false) =>
    apiReq<{ ids: string[] }>(`/api/matching-notes?words=${encodeURIComponent(words)}&checklist=${checklist}`),
  switchVault: (path: string, name?: string, copy?: "this" | "other") =>
    apiReq<{ ok: boolean; overview: VaultOverview }>("/api/vault/switch", {
      method: "POST",
      body: JSON.stringify({ path, name, copy }),
    }),
  genui: (prompt: string) =>
    apiReq<GenUiDocument>("/api/genui", {
      method: "POST",
      body: JSON.stringify({ prompt }),
    }),
  deleteView: (id: string) => apiReq<{ ok: boolean }>(`/api/views/${encodeURIComponent(id)}`, { method: "DELETE" }),
  saveView: (title: string, prompt: string, lens: string, filters: RecallFilters = {}) =>
    apiReq<{ ok: boolean; view: SavedView }>("/api/views", {
      method: "POST",
      body: JSON.stringify({ title, prompt, lens, filters }),
    }),
  // Apple Notes Studio API
  upsertNote: (body: {
    id?: string;
    title: string;
    body: string;
    category?: string;
    department?: string;
    tags?: string[];
    folder?: string;
    pinned?: boolean;
    version?: number;
  }) =>
    apiReq<{ ok: boolean; note: NoteItem; renamed?: Renamed | null }>("/api/notes", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  deleteNote: (id: string) =>
    apiReq<{ ok: boolean }>(`/api/notes/${encodeURIComponent(id)}`, { method: "DELETE" }),
  excludeFromRecall: (note: NoteItem, excluded: boolean) =>
    apiReq<{ ok: boolean; note: NoteItem }>(`/api/notes/${encodeURIComponent(note.id)}/recall`, {
      method: "POST",
      body: JSON.stringify({ excluded, version: note.version?.toString() }),
    }),
  pinNote: (id: string, pinned: boolean) =>
    apiReq<{ ok: boolean; note: NoteItem }>(`/api/notes/${encodeURIComponent(id)}/pin`, {
      method: "POST",
      body: JSON.stringify({ pinned }),
    }),
  moveNoteFolder: (id: string, folder: string) =>
    apiReq<{ ok: boolean; note: NoteItem }>(`/api/notes/${encodeURIComponent(id)}/folder`, {
      method: "POST",
      body: JSON.stringify({ folder }),
    }),
  lockNote: (id: string, passphrase: string) =>
    apiReq<{ ok: boolean; note: NoteItem; warning?: string | null }>(`/api/notes/${encodeURIComponent(id)}/lock`, {
      method: "POST",
      body: JSON.stringify({ passphrase }),
    }),
  unlockNote: (id: string, passphrase: string, persistUnlocked = false, giveUp = "") =>
    apiReq<{ ok: boolean; note: NoteItem; warning?: string | null }>(`/api/notes/${encodeURIComponent(id)}/unlock`, {
      method: "POST",
      body: JSON.stringify({ passphrase, persistUnlocked, ...(giveUp && { giveUp }) }),
    }),
  toggleCheckbox: (id: string, index: number) =>
    apiReq<{ ok: boolean; note: NoteItem }>(`/api/notes/${encodeURIComponent(id)}/checklist/toggle`, {
      method: "POST",
      body: JSON.stringify({ index }),
    }),
  addAttachment: (id: string, filename: string, mime: string, contentBase64: string) =>
    apiReq<{ ok: boolean; note: NoteItem; attachment: NoteAttachment; notice?: string | null }>(
      `/api/notes/${encodeURIComponent(id)}/attachments`,
      {
        method: "POST",
        body: JSON.stringify({ filename, mime, contentBase64 }),
      },
    ),
  noteReaders: (id: string) => apiReq<NoteReaders>(`/api/notes/${encodeURIComponent(id)}/readers`),
  closeNote: (id: string, closed: boolean) =>
    apiReq<NoteReaders>(`/api/notes/${encodeURIComponent(id)}/closed`, { method: "POST", body: JSON.stringify({ closed }) }),
  closedFolders: () => apiReq<{ folders: string[] }>("/api/folders/closed"),
  closeFolder: (name: string, closed: boolean) =>
    apiReq<{ folders: string[] }>("/api/folders/closed", { method: "POST", body: JSON.stringify({ name, closed }) }),
  renameFolder: (from: string, to: string) =>
    apiReq<{ ok: boolean; folders: string[] }>("/api/folders", { method: "PATCH", body: JSON.stringify({ from, to }) }),
  deleteFolder: (name: string) =>
    apiReq<{ ok: boolean; trashed: number; folders: string[] }>(`/api/folders?name=${encodeURIComponent(name)}`, { method: "DELETE" }),
  createFolder: (name: string) =>
    apiReq<{ ok: boolean; folders: string[] }>("/api/folders", {
      method: "POST",
      body: JSON.stringify({ name }),
    }),
  saveSmartFolder: (folder: SmartFolder) =>
    apiReq<{ ok: boolean; smartFolders: SmartFolder[] }>("/api/smart-folders", {
      method: "POST",
      body: JSON.stringify(folder),
    }),
  deleteSmartFolder: (id: string) =>
    apiReq<{ ok: boolean }>(`/api/smart-folders/${encodeURIComponent(id)}`, { method: "DELETE" }),
  trash: () => apiReq<{ items: TrashItem[] }>("/api/trash"),
  restoreTrash: (id: string) =>
    apiReq<{ ok: boolean }>(`/api/trash/${encodeURIComponent(id)}/restore`, { method: "POST" }),
  purgeTrash: (id: string) => apiReq<{ ok: boolean }>(`/api/trash/${encodeURIComponent(id)}`, { method: "DELETE" }),
  emptyTrash: () => apiReq<{ ok: boolean }>("/api/trash", { method: "DELETE" }),
  templates: () => apiReq<{ templates: string[] }>("/api/templates"),
  template: (name: string) => apiReq<{ body: string }>(`/api/templates/${encodeURIComponent(name)}`),
  deleteTemplate: (name: string) =>
    apiReq<{ ok: boolean }>(`/api/templates/${encodeURIComponent(name)}`, { method: "DELETE" }),
  saveTemplate: (id: string, name: string) =>
    apiReq<{ ok: boolean }>(`/api/notes/${encodeURIComponent(id)}/template`, {
      method: "POST",
      body: JSON.stringify({ name }),
    }),
  versions: (id: string) => apiReq<{ versions: NoteVersion[] }>(`/api/notes/${encodeURIComponent(id)}/versions`),
  version: (id: string, version: string) =>
    apiReq<{ version: NoteVersion }>(`/api/notes/${encodeURIComponent(id)}/versions/${encodeURIComponent(version)}`),
  restoreVersion: (id: string, version: string, seen?: number) =>
    apiReq<{ ok: boolean; note: NoteItem }>(
      `/api/notes/${encodeURIComponent(id)}/versions/${encodeURIComponent(version)}/restore`,
      { method: "POST", body: JSON.stringify({ version: seen }) },
    ),
  saveLocked: (
    id: string,
    body: { passphrase: string; title: string; body: string; tags: string[]; version?: number },
  ) =>
    apiReq<{ ok: boolean; note: NoteItem }>(`/api/notes/${encodeURIComponent(id)}/locked`, {
      method: "POST",
      body: JSON.stringify(body),
    }),
  noteMentions: (id: string) =>
    apiReq<NoteMentionsView>(`/api/notes/${encodeURIComponent(id)}/mentions`),
  linkMention: (targetNoteId: string, sourceNoteId: string) =>
    apiReq<{ ok: boolean; matched_text: string }>(
      `/api/notes/${encodeURIComponent(targetNoteId)}/link-mention`,
      { method: "POST", body: JSON.stringify({ source_note_id: sourceNoteId }) },
    ),
  // Apps on this Mac
  connectors: () => apiReq<{ platform: string; connectors: ConnectorDescriptor[] }>("/api/connectors"),
  updateConnector: (
    id: string,
    body: {
      enabled?: boolean;
      paused?: boolean;
      customPath?: string;
      watchedFolders?: string[];
      selectedChats?: string[];
    },
  ) =>
    apiReq<{ ok: boolean; connector: ConnectorDescriptor }>(`/api/connectors/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    }),
  syncConnector: (id: string, customPath?: string) =>
    apiReq<{ ok: boolean; report: { syncedNotes: number; skipped: number; removedStale: number; message: string } }>(
      `/api/connectors/${encodeURIComponent(id)}/sync`,
      {
        method: "POST",
        body: JSON.stringify(customPath ? { customPath } : {}),
      },
    ),
  disconnectConnector: (id: string, removeSyncedCopies = false) =>
    apiReq<{ ok: boolean; removedCopies: number }>(
      `/api/connectors/${encodeURIComponent(id)}/disconnect`,
      {
        method: "POST",
        body: JSON.stringify({ removeSyncedCopies }),
      },
    ),
  // Meetings
  meetings: () => apiReq<{ meetings: MeetingRecord[]; locked?: LockedMeeting[] }>("/api/meetings"),
  meetingKeep: () => apiReq<{ soundDays: number; transcriptDays: number }>("/api/meetings/keep"),
  /** Answers `removes`, and saves nothing, when the limit takes transcripts away at once and that is not confirmed. */
  setMeetingKeep: (keep: { soundDays: number; transcriptDays: number; confirmed?: boolean }) =>
    apiReq<{ soundDays?: number; transcriptDays?: number; removes?: number }>("/api/meetings/keep", { method: "PUT", body: JSON.stringify(keep) }),
  lockMeeting: (id: string, passphrase: string) =>
    apiReq<{ ok: boolean }>(`/api/meetings/${encodeURIComponent(id)}/lock`, { method: "POST", body: JSON.stringify({ passphrase }) }),
  unlockMeeting: (id: string, passphrase: string) =>
    apiReq<{ ok: boolean }>(`/api/meetings/${encodeURIComponent(id)}/unlock`, { method: "POST", body: JSON.stringify({ passphrase }) }),
  meetingPlaces: (id: string) => apiReq<MeetingPlaces>(`/api/meetings/${encodeURIComponent(id)}/places`),
  deleteFromPlaces: (id: string, ticked: { note?: boolean; transcript?: boolean; sound?: boolean; tasks?: boolean }) =>
    apiReq<{ ok: boolean }>(`/api/meetings/${encodeURIComponent(id)}/delete`, { method: "POST", body: JSON.stringify(ticked) }),
  /** A stretch of the kept sound. Only what is asked for is opened. */
  meetingSound: async (id: string, from: number, seconds: number) => {
    const res = await fetch(`/api/meetings/${encodeURIComponent(id)}/sound?from=${from}&seconds=${seconds}`, { headers: { "X-Mercury": "local" } });
    if (!res.ok) throw new Error(((await res.json().catch(() => null)) as { error?: string } | null)?.error ?? "This meeting has no kept sound.");
    return res.blob();
  },
  upcoming: () => apiReq<Coming>("/api/meetings/upcoming"),
  /** Keeps one file. A calendar file becomes the events that come up. */
  captureFile: (name: string, contentBase64: string) =>
    apiReq<{ message: string; refused?: string[] }>("/api/capture", {
      method: "POST",
      body: JSON.stringify({ name, contentBase64, folder: "Store" }),
    }),
  briefWords: (title: string, lines: string[]) =>
    apiReq<{ text: string; model: string }>("/api/meetings/brief-words", { method: "POST", body: JSON.stringify({ title, lines }) }),
  exportMeeting: (id: string, format: "md" | "docx" | "pdf", transcript: boolean) =>
    apiReq<{ name: string; data: string }>(`/api/meetings/${encodeURIComponent(id)}/export?format=${format}&transcript=${transcript}`),
  createMeeting: (body: {
    title: string;
    transcript: string;
    attendees?: string[];
    department?: string;
    durationMinutes?: number;
    date?: string;
    recording?: string;
  }) =>
    apiReq<{ ok: boolean; meeting: MeetingRecord }>("/api/meetings", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  updateMeeting: (
    id: string,
    edit: {
      title?: string;
      series?: string;
      date?: string;
      department?: string;
      attendees?: string[];
      summary?: string;
      decisions?: string[];
      actionItems?: { text: string; done: boolean }[];
      risks?: string[];
      questions?: string[];
      stillOpen?: string[];
      transcript?: string;
      version?: string;
    },
  ) =>
    apiReq<{ ok: boolean; meeting: MeetingRecord }>(`/api/meetings/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(edit),
    }),
  minutes: (id: string) => apiReq<MinutesLook>(`/api/meetings/${encodeURIComponent(id)}/minutes`),
  writeMinutes: (id: string, template: string) =>
    apiReq<{ draft: MinutesDraft }>(`/api/meetings/${encodeURIComponent(id)}/minutes`, { method: "POST", body: JSON.stringify({ template }) }),
  skipMinutes: (id: string) => apiReq<{ ok: boolean }>(`/api/meetings/${encodeURIComponent(id)}/minutes`, { method: "DELETE" }),
  acceptMinutes: (id: string, sheet: Record<MinutesList, MinutesPoint[]> & { sections: MinutesSection[]; toTasks: boolean; version?: string }) =>
    apiReq<{ ok: boolean; tasks: number }>(`/api/meetings/${encodeURIComponent(id)}/minutes/accept`, { method: "POST", body: JSON.stringify(sheet) }),
  /** The note the program made of a recording. Null when nothing was said. */
  noteOfRecording: (id: string) =>
    apiReq<{ ok: boolean; meeting: MeetingRecord | null }>(`/api/meetings/from-recording/${encodeURIComponent(id)}`, { method: "POST" }),
  /** The words of a transcript saved as a Word document. */
  wordsOfDocument: (document: Uint8Array<ArrayBuffer>) =>
    apiReq<{ text: string }>("/api/meetings/words", { method: "POST", body: document }),
  deleteMeeting: (id: string) =>
    apiReq<{ ok: boolean }>(`/api/meetings/${encodeURIComponent(id)}`, { method: "DELETE" }),
  meetingActionsToTasks: (id: string) =>
    apiReq<{ ok: boolean; createdCount: number; tasks: TaskItem[] }>(
      `/api/meetings/${encodeURIComponent(id)}/actions-to-tasks`,
      { method: "POST" },
    ),
  // Questions about the vault
  agentThreads: () => apiReq<{ threads: ChatThread[] }>("/api/agent/threads"),
  askMind: (body: { prompt: string; threadId?: string; includeEnterprise?: boolean; meeting?: string }) =>
    apiReq<{ ok: boolean; thread: ChatThread; reply: ChatMessage }>("/api/agent/ask", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  resolveDraft: (thread: string, message: string, index: number, save: boolean) =>
    apiReq<{ ok: boolean; thread: ChatThread }>(
      `/api/agent/threads/${encodeURIComponent(thread)}/messages/${encodeURIComponent(message)}/drafts/${index}`,
      { method: "POST", body: JSON.stringify({ save }) },
    ),
  deleteThread: (id: string) =>
    apiReq<{ ok: boolean }>(`/api/agent/threads/${encodeURIComponent(id)}`, { method: "DELETE" }),
  // Privacy & Custom Remote MCP
  policy: () => apiReq<ManagedPolicy>("/api/policy"),
  privacy: () => apiReq<PrivacySettings>("/api/privacy"),
  setPrivacy: (body: Partial<PrivacySettings>) =>
    apiReq<{ ok: boolean; privacy: PrivacySettings }>("/api/privacy", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  customMcpList: () => apiReq<{ servers: CustomMcpServer[] }>("/api/custom-mcp"),
  moveCustomMcp: (id: string) =>
    apiReq<{ connection?: { id: string }; signIn?: { url: string } }>(`/api/custom-mcp/${encodeURIComponent(id)}/move`, { method: "POST" }),
  deleteCustomMcp: (id: string) =>
    apiReq<{ ok: boolean }>(`/api/custom-mcp/${encodeURIComponent(id)}`, { method: "DELETE" }),
  oauthRetry: (provider: string, reference: string) =>
    apiReq<{ ok: boolean; report: { message: string } }>(`/api/oauth/${encodeURIComponent(provider)}/retry`, {
      method: "POST",
      body: JSON.stringify({ reference }),
    }),
  copyCounts: () => apiReq<{ counts: Record<string, number> }>("/api/copies"),
  copies: (source: string) => apiReq<{ copies: KeptCopy[] }>(`/api/copies/${encodeURIComponent(source)}`),
  trashCopies: (source: string, ids: string[]) =>
    apiReq<{ ok: boolean; removedCopies: number }>(`/api/copies/${encodeURIComponent(source)}/trash`, {
      method: "POST",
      body: JSON.stringify({ ids }),
    }),
  // Tasks & Orbs
  createTask: (body: {
    title: string;
    body?: string;
    status?: string;
    priority?: string;
    assignee?: string;
    due?: string;
    source?: string;
    tags?: string[];
  }) =>
    apiReq<{ ok: boolean; task: TaskItem }>("/api/tasks", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  patchTask: (id: string, body: Partial<Pick<TaskItem, "title" | "body" | "status" | "priority" | "assignee" | "due">>) =>
    apiReq<{ ok: boolean; task: TaskItem }>(`/api/tasks/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    }),
  deleteTask: (id: string) =>
    apiReq<{ ok: boolean }>(`/api/tasks/${encodeURIComponent(id)}`, { method: "DELETE" }),
  orbsCatalog: () =>
    apiReq<{ orbs: OrbItem[]; runs: OrbRunItem[]; toolCatalog: { id: string; description: string }[] }>("/api/orbs"),
  createOrb: (body: {
    name: string;
    instructions: string;
    heartbeat?: string;
    tools: string[];
    triggers: string[];
    avatar?: string;
    color?: string;
  }) =>
    apiReq<{ ok: boolean; orb: OrbItem }>("/api/orbs", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  setOrbPaused: (id: string, paused: boolean) =>
    apiReq<{ ok: boolean; orb: OrbItem }>(`/api/orbs/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify({ paused }),
    }),
  deleteOrb: (id: string) =>
    apiReq<{ ok: boolean }>(`/api/orbs/${encodeURIComponent(id)}`, { method: "DELETE" }),
  runOrb: (
    id: string,
    body: { prompt?: string; heartbeat?: boolean; trigger_key?: string; manual?: boolean } = {},
  ) =>
    apiReq<{ ok: boolean; deduplicated: boolean; run: OrbRunItem; created_tasks: TaskItem[] }>(
      `/api/orbs/${encodeURIComponent(id)}/run`,
      { method: "POST", body: JSON.stringify(body) },
    ),
  connectStatus: () => apiReq<ConnectStatus>("/api/connect/status"),
  // A server answers only this much about the model for questions.
  llmChoice: () => apiReq<ConnectStatus>("/api/connect/llm"),
  installClient: (clientId: string) =>
    apiReq<{ ok: boolean; message: string; config_path: string }>("/api/connect/install", {
      method: "POST",
      body: JSON.stringify({ client_id: clientId }),
    }),
  setLlmConfig: (cfg: { provider: string; endpoint?: string; model?: string; api_key?: string; confirm_address?: string }) =>
    apiReq<{ ok: boolean }>("/api/connect/llm", {
      method: "POST",
      body: JSON.stringify(cfg),
    }),
  // `/mcp` itself only answers assistants that have their own key.
  outsideKeys: () => apiReq<OutsideKeys>("/api/connect/clients"),
  setAddingOnly: (on: boolean) =>
    apiReq<{ addingOnly: boolean }>("/api/connect/adding-only", { method: "POST", body: JSON.stringify({ on }) }),
  addOutsideKey: (body: { name: string; program: string; access: string; notes: boolean; brain: string; rooms: string[]; only?: string[]; ends?: string }) =>
    apiReq<{ client: OutsideKey; token: string; stdio: string }>("/api/connect/clients", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  changeOutsideKey: (id: string, body: { access: string; notes: boolean; brain: string; rooms: string[]; only: string[]; ends?: string }) =>
    apiReq<{ ok: boolean }>(`/api/connect/clients/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    }),
  removeOutsideKey: (id: string) =>
    apiReq<{ ok: boolean }>(`/api/connect/clients/${encodeURIComponent(id)}`, { method: "DELETE" }),
  mcpTools: () => apiReq<{ tools: { name: string; description: string }[] }>("/api/connect/tools"),
  /** Changes nothing. Asked before a download, so that a proof of identity comes first. */
  checkIdentity: () => apiReq<unknown>("/api/identity/check", { method: "POST", body: "{}" }),
  importNouraZip: (bytes: Uint8Array) =>
    apiReq<{ ok: boolean; report: { imported_files: number; scrubbed_secrets: number } }>(
      "/api/import/noura",
      { method: "POST", headers: { "Content-Type": "application/zip" }, body: bytes as BodyInit },
    ),
  // Enterprise Department Brain Gateway
  enterpriseStatus: () => apiReq<EnterpriseStatus>("/api/enterprise/status"),
  enterpriseConnect: (serverUrl: string, token: string) =>
    apiReq<EnterpriseStatus>("/api/enterprise/connect", {
      method: "POST",
      body: JSON.stringify({ serverUrl, token }),
    }),
  enterpriseDisconnect: () =>
    apiReq<{ ok: boolean }>("/api/enterprise/disconnect", { method: "POST" }),
  enterprisePush: (body: {
    noteId?: string;
    title?: string;
    content?: string;
    targetBrainId: string;
    dryRun?: boolean;
    acknowledgedFlags?: boolean;
    includePage?: boolean;
    includeStructured?: boolean;
  }) =>
    apiReq<EnterprisePushResult>("/api/enterprise/push", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  enterpriseBatchPush: (body: {
    items: { noteId?: string; meetingId?: string; targetBrainId: string; acknowledgedFlags?: boolean }[];
    dryRun?: boolean;
  }) =>
    apiReq<{ ok: boolean; outcomes: BatchPushOutcome[] }>("/api/enterprise/batch-push", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  enterprisePullSkills: () =>
    apiReq<{ ok: boolean; report: { pulledCount: number; departments: string[]; skills: string[] } }>(
      "/api/enterprise/pull-skills",
      { method: "POST" },
    ),
  enterpriseOntologies: () =>
    apiReq<{ brains?: { brainId: string; label: string; objectCount?: number; typeCount?: number }[] }>(
      "/api/enterprise/ontologies",
    ),
  enterprisePosture: (tenantId?: string) =>
    apiReq<EnterprisePosture>("/api/enterprise/posture", {
      headers: tenantId ? { "X-Tenant-Id": tenantId } : undefined,
    }),
  enterpriseAudit: (params: { tenantId?: string; action?: string; decision?: string; limit?: number } = {}) => {
    const qs = new URLSearchParams();
    if (params.tenantId) qs.set("tenantId", params.tenantId);
    if (params.action) qs.set("action", params.action);
    if (params.decision) qs.set("decision", params.decision);
    if (params.limit) qs.set("limit", String(params.limit));
    const suffix = qs.toString() ? `?${qs.toString()}` : "";
    return apiReq<{ ok: boolean; tenantId: string; events: EnterpriseAuditEvent[]; chain: AuditChainVerification }>(
      `/api/enterprise/audit${suffix}`,
    );
  },
  enterpriseVerifyAudit: (tenantId?: string) => {
    const qs = tenantId ? `?tenantId=${encodeURIComponent(tenantId)}` : "";
    return apiReq<{ ok: boolean; verification: AuditChainVerification }>(`/api/enterprise/audit/verify${qs}`);
  },
  enterpriseAuditExportUrl: (format: "jsonl" | "csv", tenantId?: string) => {
    const qs = new URLSearchParams({ format });
    if (tenantId) qs.set("tenantId", tenantId);
    return `/api/enterprise/audit/export?${qs.toString()}`;
  },
  enterpriseLegalHolds: (tenantId: string) =>
    apiReq<{ ok: boolean; legalHolds: EnterpriseLegalHold[] }>(
      `/api/enterprise/tenants/${encodeURIComponent(tenantId)}/legal-holds`,
    ),
  placeLegalHold: (tenantId: string, reason: string, workspaceId?: string) =>
    apiReq<{ ok: boolean; legalHold: EnterpriseLegalHold }>(
      `/api/enterprise/tenants/${encodeURIComponent(tenantId)}/legal-holds`,
      { method: "POST", body: JSON.stringify({ reason, workspaceId }) },
    ),
  releaseLegalHold: (tenantId: string, holdId: string) =>
    apiReq<{ ok: boolean; legalHold: EnterpriseLegalHold }>(
      `/api/enterprise/tenants/${encodeURIComponent(tenantId)}/legal-holds/${encodeURIComponent(holdId)}/release`,
      { method: "POST", body: JSON.stringify({}) },
    ),
  enterpriseTenants: () =>
    apiReq<{ ok: boolean; tenants: EnterpriseTenantRecord[] }>("/api/enterprise/tenants"),
  onboardTenant: (input: {
    id?: string;
    slug: string;
    name: string;
    ownerAddress: string;
    ownerName?: string;
    isolationMode?: "pooled" | "bridged" | "silo";
    dataResidency?: string;
    initialWorkspaceName?: string;
    onboardingKey?: string;
  }) =>
    apiReq<OnboardTenantResponse>("/api/enterprise/tenants", {
      method: "POST",
      body: JSON.stringify(input),
    }),
  updateTenantConfig: (tenantId: string, config: EnterpriseTenantConfig) =>
    apiReq<{ ok: boolean; tenant: EnterpriseTenantRecord }>(
      `/api/enterprise/tenants/${encodeURIComponent(tenantId)}/config`,
      { method: "PATCH", body: JSON.stringify(config) },
    ),
  getTenantQuotas: (tenantId: string) =>
    apiReq<{ ok: boolean; quotas: EnterpriseTenantQuotas }>(
      `/api/enterprise/tenants/${encodeURIComponent(tenantId)}/quotas`,
    ),
  updateTenantQuotas: (tenantId: string, quotas: EnterpriseTenantQuotas) =>
    apiReq<{ ok: boolean; quotas: EnterpriseTenantQuotas }>(
      `/api/enterprise/tenants/${encodeURIComponent(tenantId)}/quotas`,
      { method: "PUT", body: JSON.stringify(quotas) },
    ),
  tenantMembers: (tenantId: string) =>
    apiReq<{ ok: boolean; members: EnterpriseTenantMember[] }>(
      `/api/enterprise/tenants/${encodeURIComponent(tenantId)}/members`,
    ),
  setTenantMember: (tenantId: string, address: string, role: EnterpriseTenantRole) =>
    apiReq<{ ok: boolean; member: EnterpriseTenantMember }>(
      `/api/enterprise/tenants/${encodeURIComponent(tenantId)}/members`,
      { method: "POST", body: JSON.stringify({ address, role }) },
    ),
  tenantTokens: (tenantId: string) =>
    apiReq<{ ok: boolean; tokens: EnterprisePrincipalToken[] }>(
      `/api/enterprise/tenants/${encodeURIComponent(tenantId)}/tokens`,
    ),
  createTenantToken: (tenantId: string, actor: string, label: string, expiresInSecs?: number) =>
    apiReq<{ ok: boolean; created: CreatedPrincipalTokenResponse }>(
      `/api/enterprise/tenants/${encodeURIComponent(tenantId)}/tokens`,
      { method: "POST", body: JSON.stringify({ actor, label, expiresInSecs }) },
    ),
  revokeTenantToken: (tenantId: string, tokenId: string) =>
    apiReq<{ ok: boolean; revoked: string }>(
      `/api/enterprise/tenants/${encodeURIComponent(tenantId)}/tokens/${encodeURIComponent(tokenId)}`,
      { method: "DELETE" },
    ),
  backupTenant: (tenantId: string) =>
    apiReq<{ ok: boolean; snapshot: EnterpriseTenantSnapshot }>(
      `/api/enterprise/tenants/${encodeURIComponent(tenantId)}/backup`,
      { method: "POST", body: JSON.stringify({}) },
    ),
  restoreTenant: (tenantId: string, snapshot: EnterpriseTenantSnapshot) =>
    apiReq<{ ok: boolean; restoredEntries: number }>(
      `/api/enterprise/tenants/${encodeURIComponent(tenantId)}/restore`,
      { method: "POST", body: JSON.stringify(snapshot) },
    ),
  suspendTenant: (tenantId: string, reason: string) =>
    apiReq<{ ok: boolean; tenant: EnterpriseTenantRecord }>(
      `/api/enterprise/tenants/${encodeURIComponent(tenantId)}/suspend`,
      { method: "POST", body: JSON.stringify({ reason }) },
    ),
  offboardTenant: (tenantId: string, reason: string) =>
    apiReq<{ ok: boolean; tenant: EnterpriseTenantRecord; purgedBridgedStore?: boolean }>(
      `/api/enterprise/tenants/${encodeURIComponent(tenantId)}/offboard`,
      { method: "POST", body: JSON.stringify({ reason }) },
    ),
  rotateTenantKey: (tenantId: string, rewrapExisting = true) =>
    apiReq<{ ok: boolean; rotation: EnterpriseKeyRotationReport }>(
      `/api/enterprise/tenants/${encodeURIComponent(tenantId)}/rotate-key`,
      { method: "POST", body: JSON.stringify({ rewrapExisting }) },
    ),
  tenantUsage: (tenantId: string) =>
    apiReq<{ ok: boolean; usage: EnterpriseUsageSummary }>(
      `/api/enterprise/tenants/${encodeURIComponent(tenantId)}/usage`,
    ),
  gatewayRules: () => apiReq<{ rules: DepartmentRoutingRule[] }>("/api/gateway/rules"),
  createGatewayRule: (body: {
    name: string;
    matchField: string;
    matchValue: string;
    targetBrainId: string;
    targetLabel: string;
    pushMode?: string;
  }) =>
    apiReq<{ ok: boolean; rule: DepartmentRoutingRule }>("/api/gateway/rules", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  deleteGatewayRule: (id: string) =>
    apiReq<{ ok: boolean }>(`/api/gateway/rules/${encodeURIComponent(id)}`, { method: "DELETE" }),
  gatewaySuggestions: () =>
    apiReq<{ connected: boolean; rules: DepartmentRoutingRule[]; suggestions: RoutingSuggestion[] }>(
      "/api/gateway/suggestions",
    ),
  captureLink: (body: { url: string; title?: string; note?: string; tags?: string[] }) =>
    apiReq<{ ok: boolean; note: NoteItem; page?: { read: boolean; why: string; ask?: string } }>("/api/capture/link", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  /** Reads the page of a link that is kept. Under On-device only it asks first. */
  capturePage: (id: string) =>
    apiReq<{ read: boolean; why: string }>("/api/capture/page", { method: "POST", body: JSON.stringify({ id }) }),
  localFirewallPreview: (title: string, content: string) =>
    apiReq<{ ok: boolean; firewall: LocalFirewallPreview }>("/api/firewall/preview", {
      method: "POST",
      body: JSON.stringify({ title, content }),
    }),
  attachmentUrl: (noteId: string, attId: string) =>
    `/api/notes/${encodeURIComponent(noteId)}/attachments/${encodeURIComponent(attId)}`,
  /** A picture of the folder that a note shows by its name. */
  pictureUrl: (noteId: string, name: string) =>
    `/api/notes/${encodeURIComponent(noteId)}/picture?name=${encodeURIComponent(name)}`,
  // Hindsight Cognitive Ontology & Knowledge Graph
  hindsightGraph: () => apiReq<HindsightGraphPayload>("/api/hindsight/graph"),
  hindsightReflect: () =>
    apiReq<{ ok: boolean; graph: HindsightGraphPayload }>("/api/hindsight/reflect", {
      method: "POST",
    }),
  hindsightLabels: () => apiReq<OntologyLabelsConfig>("/api/hindsight/labels"),
  saveHindsightLabels: (cfg: OntologyLabelsConfig) =>
    apiReq<{ ok: boolean; labels: OntologyLabelsConfig }>("/api/hindsight/labels", {
      method: "POST",
      body: JSON.stringify(cfg),
    }),
  // RFC 8252 Browser OAuth 2.0 + PKCE Cloud Connectors
  oauthProviders: () =>
    apiReq<{ providers: OAuthProviderView[]; apps: OAuthAppsSummary }>("/api/oauth/providers"),
  oauthApps: () => apiReq<OAuthAppsSummary>("/api/oauth/apps"),
  saveOAuthApp: (body: {
    family: string;
    clientId?: string;
    clientSecret?: string;
    brokerUrl?: string;
  }) =>
    apiReq<{ ok: boolean; apps: OAuthAppsSummary }>("/api/oauth/apps", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  oauthStart: (provider: string, openBrowser = true) =>
    apiReq<StartOAuthResponse>(`/api/oauth/${encodeURIComponent(provider)}/start`, {
      method: "POST",
      body: JSON.stringify({ openBrowser }),
    }),
  oauthSync: (provider: string) =>
    apiReq<{ ok: boolean; report: CloudSyncReport }>(
      `/api/oauth/${encodeURIComponent(provider)}/sync`,
      { method: "POST" },
    ),
  oauthUpdate: (provider: string, body: { paused?: boolean; syncIntervalMins?: number }) =>
    apiReq<{ ok: boolean; providers: OAuthProviderView[] }>(
      `/api/oauth/${encodeURIComponent(provider)}`,
      {
        method: "PATCH",
        body: JSON.stringify(body),
      },
    ),
  oauthDisconnect: (provider: string, purgeCopies = false) =>
    apiReq<{ ok: boolean; removedCopies: number; providers: OAuthProviderView[] }>(
      `/api/oauth/${encodeURIComponent(provider)}/disconnect`,
      {
        method: "POST",
        body: JSON.stringify({ purgeCopies }),
      },
    ),
  enterpriseBrowserStart: (serverUrl: string, openBrowser = true) =>
    apiReq<{ ok: boolean; pairingUrl: string; launchedBrowser: boolean }>(
      "/api/enterprise/browser-connect/start",
      {
        method: "POST",
        body: JSON.stringify({ serverUrl, openBrowser }),
      },
    ),
  // Alerts
  alerts: () => apiReq<ProactiveAlertsPayload>("/api/alerts"),
  dismissAlert: (id: string) =>
    apiReq<{ ok: boolean; alerts: ProactiveAlertsPayload }>(
      `/api/alerts/${encodeURIComponent(id)}/dismiss`,
      { method: "POST" },
    ),
  snoozeAlert: (id: string, minutes = 240) =>
    apiReq<{ ok: boolean; alerts: ProactiveAlertsPayload }>(
      `/api/alerts/${encodeURIComponent(id)}/snooze`,
      {
        method: "POST",
        body: JSON.stringify({ minutes }),
      },
    ),
  restoreAlerts: () =>
    apiReq<{ ok: boolean; alerts: ProactiveAlertsPayload }>("/api/alerts/restore", {
      method: "POST",
    }),
  saveAlertPreferences: (prefs: AlertPreferences) =>
    apiReq<{ ok: boolean; preferences: AlertPreferences; alerts?: ProactiveAlertsPayload }>(
      "/api/alerts/preferences",
      {
        method: "POST",
        body: JSON.stringify(prefs),
      },
    ),
  // Writing Style Profile (G-Style)
  styleProfile: (noteIds?: string[]) =>
    noteIds && noteIds.length > 0
      ? apiReq<{ ok: boolean; profile: WritingStyleProfile }>("/api/style/profile", {
          method: "POST",
          body: JSON.stringify({ noteIds }),
        })
      : apiReq<{ ok: boolean; profile: WritingStyleProfile }>("/api/style/profile"),
  styleAdapt: (draft: string, noteIds?: string[]) =>
    apiReq<{ ok: boolean; profile: WritingStyleProfile; result: AdaptedDraft }>("/api/style/adapt", {
      method: "POST",
      body: JSON.stringify({ draft, noteIds: noteIds ?? [] }),
    }),
  // Temporary Scoped Note Sharing (G-Share)
  shareGrants: () =>
    apiReq<{ ok: boolean; grants: PublicShareGrant[]; maxNotes: number; maxMinutes: number }>(
      "/api/share/grants",
    ),
  createShareGrant: (body: { clientName: string; noteIds: string[]; ttlMinutes: number }) =>
    apiReq<CreateShareGrantResponse>("/api/share/grants", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  revokeShareGrant: (id: string) =>
    apiReq<{ ok: boolean; grant: PublicShareGrant }>(`/api/share/grants/${encodeURIComponent(id)}`, {
      method: "DELETE",
    }),
};

/**
 * Changes only what the person changed, on top of the settings the server has at this moment.
 * `modelMode` is left out unless it is what changes: the value shown may not be the one the folder
 * holds, and sending it would answer that question.
 */
export async function changePrivacy(patch: Partial<PrivacySettings>) {
  const now = await client.privacy().catch((error: Error) => {
    throw new Error(`The privacy settings could not be read, so nothing was changed. ${error.message}`);
  });
  return client.setPrivacy({ ...now, modelMode: undefined, ...patch });
}

export interface OntologyLabelValue {
  value: string;
  description: string;
}

export interface OntologyLabelGroup {
  key: string;
  description: string;
  kind: string;
  values: OntologyLabelValue[];
}

export interface OntologyLabelsConfig {
  attributes: OntologyLabelGroup[];
  updatedAt: string;
}

export interface HindsightEvidenceRef {
  sourceId: string;
  sourceKind: string;
  title: string;
  factType: string;
  excerpt: string;
  occurredAt: string;
}

export interface HindsightEntity {
  id: string;
  canonicalName: string;
  entityType: string;
  aliases: string[];
  mentionCount: number;
  coOccurring: string[];
  tags: string[];
  firstSeen: string;
  lastSeen: string;
  summary: string;
  memories: HindsightEvidenceRef[];
}

export interface HindsightObservation {
  id: string;
  title: string;
  text: string;
  clusterKey: string;
  entities: string[];
  tags: string[];
  proofCount: number;
  confidence: number;
  basedOn: HindsightEvidenceRef[];
  updatedAt: string;
}

export interface HindsightMentalModel {
  id: string;
  name: string;
  domain: string;
  summary: string;
  confidence: number;
  status: string;
  entities: string[];
  openRisks: string[];
  basedOn: HindsightEvidenceRef[];
  refreshedAt: string;
}

export interface HindsightGraphNode {
  id: string;
  sourceId: string;
  sourceKind: string;
  factType: "world" | "experience" | "observation" | "mental_model" | string;
  entityType?: string | null;
  label: string;
  snippet: string;
  path?: string | null;
  clusterKey: string;
  clusterLabel: string;
  entities: string[];
  tags: string[];
  degree: number;
  proofCount: number;
  confidence: number;
  connectivityHeat: number;
  recencyHeat: number;
  occurredAt: string;
  mentionedAt: string;
  fx: number;
  fy: number;
}

export interface HindsightGraphEdge {
  from: string;
  to: string;
  linkType: "entity" | "semantic" | "temporal" | "causal" | string;
  weight: number;
  entityName?: string | null;
  label?: string | null;
}

export interface HindsightStats {
  worldCount: number;
  experienceCount: number;
  observationCount: number;
  mentalModelCount: number;
  entityCount: number;
  edgeCounts: Record<string, number>;
  lockedNotesExcluded: number;
  layoutMs: number;
  lastReflectedAt?: string | null;
}

export interface HindsightGraphPayload {
  nodes: HindsightGraphNode[];
  edges: HindsightGraphEdge[];
  entities: HindsightEntity[];
  observations: HindsightObservation[];
  mentalModels: HindsightMentalModel[];
  labels: OntologyLabelsConfig;
  stats: HindsightStats;
}

export interface OAuthAppFamilyStatus {
  family: string;
  label: string;
  configured: boolean;
  source: string;
  clientIdHint?: string | null;
  hasClientSecret: boolean;
  envVarHint: string;
}

export interface OAuthAppsSummary {
  brokerUrl?: string | null;
  /** A broker the vault names that was not entered on this computer. It is not used. */
  unapprovedBrokerUrl?: string | null;
  families: OAuthAppFamilyStatus[];
}

export interface OAuthProviderView {
  id: string;
  name: string;
  category: string;
  family: string;
  description: string;
  scopes: string[];
  redirectUri: string;
  readyForOneClick: boolean;
  clientSource: string;
  connected: boolean;
  pendingBrowserAuth: boolean;
  accountEmail?: string | null;
  accountName?: string | null;
  syncedCount: number;
  lastSyncAt?: string | null;
  lastError?: string | null;
  watermark?: string | null;
  paused: boolean;
  syncIntervalMins: number;
  failed?: { reference: string; name: string; why: string }[];
  restarted?: boolean;
}

export interface KeptCopy {
  id: string;
  title: string;
  updated: string;
}

export interface StartOAuthResponse {
  ok: boolean;
  provider: string;
  state: string;
  authorizeUrl: string;
  redirectUri: string;
  launchedBrowser: boolean;
}

export interface CloudSyncReport {
  provider: string;
  syncedNew: number;
  updatedExisting: number;
  quarantined: number;
  watermark?: string | null;
  message: string;
}

export interface AlertPreferences {
  enabled: boolean;
  desktopNotifications: boolean;
  overdueTaskAlerts: boolean;
  meetingPrepAlerts: boolean;
  ontologyDriftAlerts: boolean;
  connectorNudges: boolean;
  securityAlerts: boolean;
  knowledgeBridgeAlerts: boolean;
  quietHoursEnabled: boolean;
}

export interface ProactiveAlert {
  id: string;
  severity: "critical" | "attention" | "info" | string;
  category:
    | "task_due"
    | "meeting_risk"
    | "ontology_drift"
    | "security"
    | "connector"
    | "knowledge_bridge"
    | string;
  sourceApp: string;
  title: string;
  detail: string;
  actionLabel: string;
  actionKind:
    | "complete_task"
    | "open_task"
    | "prep_meeting"
    | "open_graph"
    | "open_connections"
    | "link_mention"
    | "open_note"
    | string;
  targetId?: string | null;
  secondaryId?: string | null;
  createdAt: string;
}

export interface ProactiveAlertsPayload {
  alerts: ProactiveAlert[];
  unreadCount: number;
  criticalCount: number;
  attentionCount: number;
  dismissedCount: number;
  snoozedCount: number;
  preferences: AlertPreferences;
  evaluatedAt: string;
}

export interface AuditChainVerification {
  tenantId: string;
  valid: boolean;
  totalEvents: number;
  headSeq: number;
  headHash: string;
  firstBrokenSeq?: number | null;
  failureReason?: string | null;
}

export interface EnterpriseAuditEvent {
  tenantId: string;
  seq: number;
  tsMs: number;
  traceId: string;
  workspaceId: string;
  callerId: string;
  subjectId: string;
  authMethod: string;
  action: string;
  resourceKind: string;
  resourceId: string;
  decision: string;
  payloadSha256: string;
  detail: unknown;
  prevHash: string;
  entryHash: string;
}

export interface EnterpriseLegalHold {
  id: string;
  tenantId: string;
  workspaceId: string;
  reason: string;
  placedBy: string;
  placedAt: number;
  releasedAt: number;
  releasedBy: string;
}

export interface EnterpriseTenantConfig {
  dataResidency: string;
  airGapped: boolean;
  requireReviewBeforePush: boolean;
  retentionDays: number;
  enforceFinancialDlp: boolean;
  enterpriseBridgeUrl?: string | null;
  oidcIssuer?: string | null;
}

export interface EnterpriseTenantRecord {
  id: string;
  slug: string;
  name: string;
  isolationMode: string;
  status: string;
  dataResidency: string;
  config: EnterpriseTenantConfig;
  keyVersion: number;
  created: number;
  updated: number;
}

export type EnterpriseTenantRole = "owner" | "admin" | "compliance_auditor" | "member" | "viewer";

export interface EnterpriseTenantQuotas {
  maxWorkspaces: number;
  maxConcurrentJobs: number;
  maxRequestsPerSec: number;
  maxBurstRequests: number;
  maxStorageBytes: number;
  maxTokensPerDay: number;
}

export interface EnterpriseTenantMember {
  tenantId: string;
  address: string;
  role: EnterpriseTenantRole;
  status: string;
  created: number;
  updated: number;
}

export interface EnterprisePrincipalToken {
  id: string;
  tenantId: string;
  actor: string;
  label: string;
  scopes: string[];
  expiresAt: number;
  revokedAt: number;
  createdBy: string;
  createdAt: number;
  lastUsedAt: number;
}

export interface CreatedPrincipalTokenResponse {
  record: EnterprisePrincipalToken;
  token: string;
}

export interface EnterpriseTenantSnapshot {
  version: number;
  exportedAt: number;
  tenant: EnterpriseTenantRecord;
  quotas: EnterpriseTenantQuotas;
  memberships: EnterpriseTenantMember[];
  workspaces: { id: string; name: string; created: number; entries: unknown[] }[];
  checksumSha256: string;
}

export interface OnboardTenantResponse {
  ok: boolean;
  result: {
    tenant: EnterpriseTenantRecord;
    initialWorkspaceId: string;
    idempotentReplay: boolean;
  };
  initialOwnerToken?: string | null;
}

export interface EnterpriseKeyRotationReport {
  tenantId: string;
  previousVersion: number;
  newVersion: number;
  rewrappedBlobs: number;
}

export interface EnterpriseUsageSummary {
  tenantId: string;
  totalsByMetric: Record<string, number>;
  eventCount: number;
}

export interface EnterprisePosture {
  ok: boolean;
  deploymentMode: "local" | "on-prem" | "saas" | string;
  isolationModel: "pooled" | "bridged" | "silo" | string;
  tenant: EnterpriseTenantRecord;
  quotas?: EnterpriseTenantQuotas;
  actor: string;
  authMethod?: string;
  role: string;
  tenantsCount: number;
  activeLegalHoldsCount: number;
  auditChain: AuditChainVerification;
  uptimeSeconds: number;
}

export interface WritingStyleProfile {
  sampleCount: number;
  maxSamples: number;
  sourceNoteIds: string[];
  sourceNoteTitles: string[];
  avgWordsPerSentence: number;
  avgSentencesPerParagraph: number;
  tone: string;
  usesBullets: boolean;
  usesHeadings: boolean;
  usesContractions: boolean;
  usesFirstPerson: boolean;
  signatureWords: string[];
  guidance: string[];
}

export interface AdaptedDraft {
  original: string;
  adapted: string;
  changes: string[];
  sampleCount: number;
  tone: string;
}

export interface ShareAuditEntry {
  at: string;
  noteIds: string[];
}

export interface PublicShareGrant {
  id: string;
  clientName: string;
  noteIds: string[];
  noteTitles: string[];
  createdAt: string;
  expiresAt: string;
  remainingSeconds: number;
  active: boolean;
  revoked: boolean;
  readCount: number;
  lastReadAt?: string | null;
  audit: ShareAuditEntry[];
}

export interface CreateShareGrantResponse {
  ok: boolean;
  grant: PublicShareGrant;
  token: string;
  readUrl: string;
}
