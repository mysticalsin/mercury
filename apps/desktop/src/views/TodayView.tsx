import {
  ArrowRight,
  ArrowUpRight,
  BellRing,
  Brain,
  CalendarDays,
  Check,
  FileText,
  Inbox,
  Lightbulb,
  Link as LinkIcon,
  ListChecks,
  Mail,
  Mic,
  Paperclip,
  Plus,
  Sparkles,
  X,
} from "lucide-react";
import { type ChangeEvent, type DragEvent, useEffect, useMemo, useState } from "react";
import {
  client,
  type EnterpriseStatus,
  type HindsightEntity,
  type NoteItem,
  type ProactiveAlert,
  type ProactiveAlertsPayload,
  type TaskItem,
  type VaultOverview,
} from "../api/client";
import { AppBrandTile } from "../components/BrandIcons";
import { NeuralBrainCanvas } from "../components/NeuralBrainCanvas";
import type { AppTabId } from "./MindHomeView";
import type { BrainMotionMode } from "./SettingsView";

type TodayPreset = "my_day" | "urgent" | "meetings" | "inbox";
type InlineCaptureKind = null | "note" | "link";

interface TodayViewProps {
  overview: VaultOverview;
  enterprise: EnterpriseStatus | null;
  motionMode: BrainMotionMode;
  alertsPayload?: ProactiveAlertsPayload | null;
  onExecuteAlert?: (alert: ProactiveAlert) => void;
  onDismissAlert?: (alert: ProactiveAlert) => void;
  onOpenAlertsCenter?: () => void;
  onRefresh: () => void;
  onOpenNote: (noteId: string) => void;
  onNavigate: (tab: AppTabId) => void;
  onAskMind: (prompt: string) => void;
  say: (msg: string) => void;
}

function greetingForHour(hour: number): string {
  if (hour < 12) return "Good morning";
  if (hour < 18) return "Good afternoon";
  return "Good evening";
}

function relativeTime(raw: string): string {
  const d = new Date(raw);
  const age = Date.now() - d.getTime();
  if (!Number.isFinite(age) || age < 0) return "Scheduled";
  if (age < 60_000) return "Just now";
  if (age < 3_600_000) return `${Math.floor(age / 60_000)}m ago`;
  if (age < 86_400_000) return `${Math.floor(age / 3_600_000)}h ago`;
  return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

export function TodayView({
  overview,
  enterprise,
  motionMode,
  alertsPayload,
  onExecuteAlert,
  onDismissAlert,
  onOpenAlertsCenter,
  onRefresh,
  onOpenNote,
  onNavigate,
  onAskMind,
  say,
}: TodayViewProps) {
  const [preset, setPreset] = useState<TodayPreset>("my_day");
  const [query, setQuery] = useState("");
  const [focusEntity, setFocusEntity] = useState<string | null>(null);
  const [entities, setEntities] = useState<HindsightEntity[]>([]);
  const [newTaskTitle, setNewTaskTitle] = useState("");
  const [busyTask, setBusyTask] = useState(false);
  const [showCompleted, setShowCompleted] = useState(false);

  // Inline quick capture
  const [captureKind, setCaptureKind] = useState<InlineCaptureKind>(null);
  const [captureTitle, setCaptureTitle] = useState("");
  const [captureBody, setCaptureBody] = useState("");
  const [linkUrl, setLinkUrl] = useState("");
  const [capturing, setCapturing] = useState(false);
  const [orbDragOver, setOrbDragOver] = useState(false);

  useEffect(() => {
    void client
      .hindsightGraph()
      .then((g) => setEntities(g.entities))
      .catch(() => {});
  }, [overview.notes.length, overview.meetings.length, overview.tasks.length]);

  const now = new Date();
  const dateLabel = now.toLocaleDateString(undefined, {
    weekday: "long",
    month: "long",
    day: "numeric",
  });
  const todayIso = now.toISOString().slice(0, 10);
  const deviceLabel = overview.device_name || "This Mac";

  const unlockedNotes = useMemo(
    () => overview.notes.filter((n) => !n.locked),
    [overview.notes],
  );

  const activeFocusNeedle = focusEntity?.toLowerCase() ?? null;
  const activeEntityObj = useMemo(() => {
    if (!activeFocusNeedle) return null;
    return (
      entities.find(
        (e) =>
          e.canonicalName.toLowerCase() === activeFocusNeedle ||
          e.aliases.some((a) => a.toLowerCase() === activeFocusNeedle),
      ) ?? null
    );
  }, [entities, activeFocusNeedle]);

  const focusMatchers = useMemo(() => {
    if (!activeFocusNeedle) return null;
    const noteIds = new Set<string>();
    const meetingIds = new Set<string>();
    const taskIds = new Set<string>();
    for (const m of activeEntityObj?.memories ?? []) {
      if (m.sourceKind === "note") noteIds.add(m.sourceId);
      else if (m.sourceKind === "meeting") meetingIds.add(m.sourceId);
      else if (m.sourceKind === "task") taskIds.add(m.sourceId);
    }
    const stop = new Set(["compliance", "privacy", "governance", "guardrail", "project", "account", "operating", "model"]);
    const tokens = activeFocusNeedle
      .split(/[^a-z0-9]+/)
      .filter((w) => w.length >= 3 && !stop.has(w));
    const aliasNeedles = (activeEntityObj?.aliases ?? []).map((a) => a.toLowerCase());
    const matchesText = (text: string) => {
      const low = text.toLowerCase();
      if (low.includes(activeFocusNeedle)) return true;
      if (aliasNeedles.some((a) => a.length >= 3 && low.includes(a))) return true;
      return tokens.length > 0 && tokens.some((tok) => low.includes(tok));
    };
    return { noteIds, meetingIds, taskIds, matchesText };
  }, [activeFocusNeedle, activeEntityObj]);

  const filteredTasks = useMemo(() => {
    let list = overview.tasks.filter((t) => t.status !== "cancelled");
    if (focusMatchers) {
      list = list.filter(
        (t) =>
          focusMatchers.taskIds.has(t.id) ||
          focusMatchers.matchesText(
            `${t.title} ${t.body} ${t.assignee ?? ""} ${t.tags.join(" ")}`,
          ),
      );
    }
    if (preset === "urgent") {
      list = list.filter((t) => t.priority === "urgent" || t.priority === "high" || (t.due && t.due < todayIso));
    }
    return list;
  }, [overview.tasks, focusMatchers, preset, todayIso]);

  const openTasks = filteredTasks.filter((t) => t.status !== "done");
  const doneTasks = filteredTasks.filter((t) => t.status === "done");
  const completionPct = filteredTasks.length
    ? Math.round((doneTasks.length / filteredTasks.length) * 100)
    : 0;

  // Schedule combines synced Calendar notes + local Meetings
  const scheduleItems = useMemo(() => {
    const calNotes = unlockedNotes
      .filter((n) => n.category === "calendar" || n.folder.toLowerCase().includes("calendar"))
      .map((n) => ({
        id: `note:${n.id}`,
        noteId: n.id,
        rawId: n.id,
        title: n.title,
        timeLabel: n.updated.slice(11, 16) || "All day",
        meta: n.folder,
        searchable: `${n.title} ${n.body} ${n.folder}`,
        kind: "calendar" as const,
      }));
    const mtgs = overview.meetings.map((m) => ({
      id: `meeting:${m.id}`,
      noteId: null as string | null,
      rawId: m.id,
      title: m.title,
      timeLabel: m.date.slice(0, 10),
      meta: `${m.attendees.length || 1} attendees · ${m.decisions.length} decisions`,
      searchable: `${m.title} ${m.summary} ${m.attendees.join(" ")} ${m.decisions.join(" ")}`,
      kind: "meeting" as const,
    }));
    const merged = [...calNotes, ...mtgs];
    if (!focusMatchers) return merged.slice(0, 6);
    return merged.filter(
      (item) =>
        (item.kind === "calendar" && focusMatchers.noteIds.has(item.rawId)) ||
        (item.kind === "meeting" && focusMatchers.meetingIds.has(item.rawId)) ||
        focusMatchers.matchesText(item.searchable),
    );
  }, [unlockedNotes, overview.meetings, focusMatchers]);

  const recentSignals = useMemo(() => {
    const base =
      preset === "inbox"
        ? unlockedNotes.filter((n) =>
            ["email", "messages", "capture", "link"].includes(n.category.toLowerCase()),
          )
        : unlockedNotes;
    const list = base.length > 0 ? base : unlockedNotes;
    const matched = focusMatchers
      ? list.filter(
          (n) =>
            focusMatchers.noteIds.has(n.id) ||
            focusMatchers.matchesText(`${n.title} ${n.body} ${n.tags.join(" ")}`),
        )
      : list;
    return matched.slice(0, 5);
  }, [unlockedNotes, preset, focusMatchers]);

  const activeInsights = useMemo(() => {
    const ins = overview.insights.insights;
    if (!focusMatchers) return ins.slice(0, 4);
    const matching = ins.filter((i) => focusMatchers.matchesText(`${i.title} ${i.detail}`));
    return (matching.length > 0 ? matching : ins).slice(0, 4);
  }, [overview.insights.insights, focusMatchers]);

  const handleHeroSubmit = () => {
    const text = query.trim();
    if (!text) return;
    const low = text.toLowerCase();
    // If query mentions a known ontology entity (e.g. "Show notes about Frankfurt Bank"), morph Today!
    const matchedEntity = entities.find(
      (e) =>
        low.includes(e.canonicalName.toLowerCase()) ||
        (low.length >= 4 && e.canonicalName.toLowerCase().includes(low)) ||
        e.aliases.some((a) => a.length >= 3 && low.includes(a.toLowerCase())),
    );
    if (matchedEntity) {
      setFocusEntity(matchedEntity.canonicalName);
      setQuery("");
      say(`Focused Today on "${matchedEntity.canonicalName}"`);
      return;
    }
    if (low.startsWith("show ") || low.startsWith("focus ")) {
      const target = text.replace(/^(show notes about|show|focus on|focus)\s+/i, "").trim();
      if (target.length >= 2) {
        setFocusEntity(target);
        setQuery("");
        say(`Filtered Today around "${target}"`);
        return;
      }
    }
    onAskMind(text);
    setQuery("");
  };

  const toggleTask = async (t: TaskItem) => {
    if (busyTask) return;
    setBusyTask(true);
    try {
      const next = t.status === "done" ? "todo" : "done";
      await client.patchTask(t.id, { status: next });
      say(next === "done" ? `Completed "${t.title}"` : `Reopened "${t.title}"`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not update task");
    } finally {
      setBusyTask(false);
    }
  };

  const addQuickTask = async () => {
    const title = newTaskTitle.trim();
    if (!title || busyTask) return;
    setBusyTask(true);
    try {
      await client.createTask({
        title,
        priority: "medium",
        due: todayIso,
        tags: focusEntity ? [focusEntity.toLowerCase().replace(/\s+/g, "-")] : ["today"],
      });
      setNewTaskTitle("");
      say(`Added "${title}" to Today`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not add task");
    } finally {
      setBusyTask(false);
    }
  };

  const saveInlineNote = async () => {
    if ((!captureTitle.trim() && !captureBody.trim()) || capturing) return;
    setCapturing(true);
    try {
      const title = captureTitle.trim() || captureBody.trim().slice(0, 54);
      await client.upsertNote({
        title,
        body: captureBody.trim() || title,
        folder: "Quick Notes",
        category: "capture",
        tags: ["today", "quick-capture"],
      });
      setCaptureTitle("");
      setCaptureBody("");
      setCaptureKind(null);
      say(`Saved "${title}" locally in Mercury Brain`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save note");
    } finally {
      setCapturing(false);
    }
  };

  const saveInlineLink = async () => {
    const raw = linkUrl.trim();
    if (!raw || capturing) return;
    setCapturing(true);
    try {
      const normalized = raw.startsWith("http://") || raw.startsWith("https://") ? raw : `https://${raw}`;
      await client.captureLink({
        url: normalized,
        title: captureTitle.trim() || undefined,
        tags: ["link", "today"],
      });
      setLinkUrl("");
      setCaptureTitle("");
      setCaptureKind(null);
      say("Saved link locally in Mercury Brain");
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save link");
    } finally {
      setCapturing(false);
    }
  };

  const ingestFile = async (file: File) => {
    if (capturing) return;
    setCapturing(true);
    try {
      const created = await client.upsertNote({
        title: file.name,
        body: `Captured via Mercury Neural Orb on ${deviceLabel}.\n\n- File: \`${file.name}\`\n- Type: \`${file.type || "application/octet-stream"}\`\n- Size: ${Math.max(1, Math.round(file.size / 1024))} KB\n`,
        folder: "Store",
        category: file.type.startsWith("image/") ? "photo" : "file",
        tags: ["store", "orb-drop"],
      });
      const buf = new Uint8Array(await file.arrayBuffer());
      let bin = "";
      for (const b of buf) bin += String.fromCharCode(b);
      await client.addAttachment(created.note.id, file.name, file.type || "application/octet-stream", btoa(bin));
      say(`Ingested "${file.name}" into local Mercury Brain`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "File ingest failed");
    } finally {
      setCapturing(false);
    }
  };

  const onOrbDrop = (e: DragEvent<HTMLButtonElement>) => {
    e.preventDefault();
    setOrbDragOver(false);
    const f = e.dataTransfer.files?.[0];
    if (f) void ingestFile(f);
  };

  const onFilePick = (e: ChangeEvent<HTMLInputElement>) => {
    const f = e.target.files?.[0];
    if (f) void ingestFile(f);
    e.target.value = "";
  };

  const topEntitySample = entities[0]?.canonicalName ?? "Frankfurt Bank";

  return (
    <div className="today-page" data-testid="lb-today-view">
      {/* Atmospheric Hero with Reactive Focus & Living Neural Orb */}
      <section className="today-hero">
        <div className="today-hero-left">
          <div className="today-eyebrow">
            <span className="today-eyebrow-dot" />
            <span>{dateLabel}</span>
            <span>·</span>
            <span>{deviceLabel}</span>
            <span>·</span>
            <span style={{ color: "var(--pousse)" }}>Mercury Brain Local</span>
          </div>

          {focusEntity ? (
            <div>
              <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
                <h1 className="today-title">
                  {focusEntity}
                  <em>.</em>
                </h1>
                <button
                  type="button"
                  className="btn sm"
                  style={{
                    background: "rgba(233, 238, 234, 0.1)",
                    color: "#f0f5f2",
                    borderColor: "rgba(233, 238, 234, 0.2)",
                  }}
                  onClick={() => setFocusEntity(null)}
                >
                  <X size={12} /> Reset to Today
                </button>
              </div>
              <p className="today-subtitle">
                Focused view: {recentSignals.length} related memor{recentSignals.length === 1 ? "y" : "ies"} ·{" "}
                {openTasks.length} open task{openTasks.length === 1 ? "" : "s"} · {scheduleItems.length} schedule item
                {scheduleItems.length === 1 ? "" : "s"}.
              </p>
            </div>
          ) : (
            <div>
              <h1 className="today-title">
                {greetingForHour(now.getHours())}
                <em>.</em>
              </h1>
              <p className="today-subtitle">
                You have {openTasks.length} open task{openTasks.length === 1 ? "" : "s"}
                {openTasks[0] ? ` · First up: ${openTasks[0].title}` : " · All clear on disk."}
              </p>
            </div>
          )}

          <form
            className="today-ask-form"
            onSubmit={(e) => {
              e.preventDefault();
              handleHeroSubmit();
            }}
          >
            <Sparkles size={15} style={{ color: "var(--pousse)", flexShrink: 0 }} />
            <input
              type="text"
              placeholder={`Try "Show notes about ${topEntitySample}" or ask Mercury anything…`}
              aria-label="Focus Today or ask Mercury Brain"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              data-testid="lb-today-ask-input"
            />
            <button
              type="submit"
              className="today-ask-submit"
              disabled={!query.trim()}
              aria-label="Submit"
            >
              <ArrowRight size={15} />
            </button>
          </form>

          <div className="today-capture-strip">
            <button
              type="button"
              className={`today-capture-link ${captureKind === "note" ? "active" : ""}`}
              onClick={() => setCaptureKind((k) => (k === "note" ? null : "note"))}
            >
              <FileText size={13} /> Note
            </button>
            <button
              type="button"
              className={`today-capture-link ${captureKind === "link" ? "active" : ""}`}
              onClick={() => setCaptureKind((k) => (k === "link" ? null : "link"))}
            >
              <LinkIcon size={13} /> Link
            </button>
            <label className="today-capture-link" style={{ cursor: "pointer" }}>
              <Paperclip size={13} /> File / Photo
              <input type="file" hidden onChange={onFilePick} />
            </label>
            <button
              type="button"
              className="today-capture-link"
              onClick={() => onNavigate("meetings")}
            >
              <Mic size={13} /> Meeting Notes
            </button>
            <button
              type="button"
              className="today-capture-link"
              style={{ color: "var(--pousse)" }}
              onClick={() => onNavigate("brain")}
              data-testid="lb-open-living-brain-btn"
            >
              <Brain size={13} /> Open Living Brain →
            </button>
          </div>

          {captureKind === "note" ? (
            <div
              style={{
                display: "grid",
                gridTemplateColumns: "150px minmax(0, 1fr) auto",
                gap: 8,
                maxWidth: 580,
                padding: 10,
                borderRadius: 12,
                background: "rgba(9, 16, 20, 0.72)",
                border: "1px solid rgba(199, 223, 78, 0.28)",
              }}
            >
              <input
                type="text"
                className="input"
                placeholder="Title"
                value={captureTitle}
                onChange={(e) => setCaptureTitle(e.target.value)}
              />
              <input
                type="text"
                className="input"
                placeholder="Write a quick note to save on disk…"
                value={captureBody}
                onChange={(e) => setCaptureBody(e.target.value)}
                onKeyDown={(e) => e.key === "Enter" && void saveInlineNote()}
              />
              <button
                type="button"
                className="btn pousse sm"
                disabled={capturing || (!captureTitle.trim() && !captureBody.trim())}
                onClick={() => void saveInlineNote()}
              >
                Save
              </button>
            </div>
          ) : null}

          {captureKind === "link" ? (
            <div
              style={{
                display: "grid",
                gridTemplateColumns: "1fr 140px auto",
                gap: 8,
                maxWidth: 580,
                padding: 10,
                borderRadius: 12,
                background: "rgba(9, 16, 20, 0.72)",
                border: "1px solid rgba(199, 223, 78, 0.28)",
              }}
            >
              <input
                type="url"
                className="input"
                spellCheck={false}
                placeholder="https://…"
                value={linkUrl}
                onChange={(e) => setLinkUrl(e.target.value)}
                onKeyDown={(e) => e.key === "Enter" && void saveInlineLink()}
              />
              <input
                type="text"
                className="input"
                placeholder="Label (optional)"
                value={captureTitle}
                onChange={(e) => setCaptureTitle(e.target.value)}
              />
              <button
                type="button"
                className="btn pousse sm"
                disabled={capturing || !linkUrl.trim()}
                onClick={() => void saveInlineLink()}
              >
                Save Link
              </button>
            </div>
          ) : null}
        </div>

        {/* Interactive Living Neural Orb (Drop file or click to open Living Brain) */}
        <div className="today-orb-stage">
          <button
            type="button"
            className={`today-orb-btn ${orbDragOver ? "drag-over" : ""}`}
            onClick={() => onNavigate("brain")}
            onDragOver={(e) => {
              e.preventDefault();
              setOrbDragOver(true);
            }}
            onDragLeave={() => setOrbDragOver(false)}
            onDrop={onOrbDrop}
            title="Click to enter 3D Living Brain, or drop a file here to store locally"
            aria-label="Open 3D Living Brain or drop file"
          >
            <NeuralBrainCanvas
              variant="orb"
              active={Boolean(query) || orbDragOver || capturing}
              motionMode={motionMode}
            />
          </button>
          <span className="today-orb-caption">
            {orbDragOver ? "Release to store locally" : "Click to enter Living Brain · Drop file to add"}
          </span>
        </div>
      </section>

      {/* Live Proactive Alerts Strip (Real Rust Evaluation) */}
      {alertsPayload && alertsPayload.alerts.length > 0 ? (
        <section
          className="today-proactive-strip"
          aria-label="Proactive Alerts"
          data-testid="lb-today-proactive-strip"
        >
          <div className="today-proactive-head">
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <span className="proactive-pulse-dot" />
              <BellRing size={14} style={{ color: "var(--pousse)" }} />
              <strong style={{ fontSize: 13 }}>
                Proactive Radar ({alertsPayload.unreadCount})
              </strong>
              {alertsPayload.criticalCount > 0 ? (
                <span className="chip danger" style={{ fontSize: 10.5 }}>
                  {alertsPayload.criticalCount} critical
                </span>
              ) : null}
            </div>
            {onOpenAlertsCenter ? (
              <button type="button" className="btn ghost sm" onClick={onOpenAlertsCenter}>
                View all alerts <ArrowUpRight size={13} />
              </button>
            ) : null}
          </div>

          <div className="today-proactive-grid">
            {alertsPayload.alerts.slice(0, 2).map((alert) => (
              <div
                key={alert.id}
                className={`today-alert-pill severity-${alert.severity}`}
              >
                <AppBrandTile id={alert.sourceApp} size={34} />
                <div style={{ flex: 1, minWidth: 0 }}>
                  <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                    <strong style={{ fontSize: 13, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                      {alert.title}
                    </strong>
                  </div>
                  <div style={{ fontSize: 11.5, color: "var(--ink-muted)", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                    {alert.detail}
                  </div>
                </div>
                <div style={{ display: "flex", alignItems: "center", gap: 4, flexShrink: 0 }}>
                  {onExecuteAlert ? (
                    <button
                      type="button"
                      className="btn pousse sm"
                      onClick={() => onExecuteAlert(alert)}
                    >
                      {alert.actionLabel}
                    </button>
                  ) : null}
                  {onDismissAlert ? (
                    <button
                      type="button"
                      className="btn ghost sm icon-only"
                      onClick={() => onDismissAlert(alert)}
                      aria-label={`Dismiss ${alert.title}`}
                      title="Dismiss"
                    >
                      <X size={12} />
                    </button>
                  ) : null}
                </div>
              </div>
            ))}
          </div>
        </section>
      ) : null}

      {/* Adaptive Mode Bar + In Focus Entity Ribbon */}
      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 12, flexWrap: "wrap" }}>
        <div className="seg-tabs" role="tablist" aria-label="Today focus presets">
          {(
            [
              ["my_day", "My day"],
              ["urgent", "Urgent tasks"],
              ["meetings", "Meetings first"],
              ["inbox", "Inbox & follow-ups"],
            ] as [TodayPreset, string][]
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={preset === id}
              className={`seg-tab ${preset === id ? "active" : ""}`}
              onClick={() => setPreset(id)}
            >
              {label}
            </button>
          ))}
        </div>

        <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <button type="button" className="btn sm" onClick={() => onNavigate("graph")}>
            <Sparkles size={13} /> Hindsight Ontology
          </button>
          <button type="button" className="btn sm" onClick={() => onNavigate("genui")}>
            GenUI Canvas
          </button>
        </div>
      </div>

      {entities.length > 0 ? (
        <div
          className="today-focus-ribbon"
          aria-label="In Focus ontology entities"
          style={{ flexWrap: "nowrap", alignItems: "center" }}
        >
          <div style={{ display: "flex", alignItems: "center", gap: 7, flexWrap: "wrap", flex: 1, minWidth: 0 }}>
            <span style={{ fontSize: 11.5, fontWeight: 600, color: "var(--ink-muted)", textTransform: "uppercase", letterSpacing: "0.05em", whiteSpace: "nowrap" }}>
              In focus
            </span>
            {entities.slice(0, 5).map((ent) => {
              const active = focusEntity === ent.canonicalName;
              return (
                <button
                  key={ent.id}
                  type="button"
                  className={`chip clickable ${active ? "pousse" : ""}`}
                  onClick={() => setFocusEntity(active ? null : ent.canonicalName)}
                  title={`${ent.entityType} · ${ent.mentionCount} memories`}
                >
                  {ent.canonicalName}
                  <span style={{ opacity: 0.65 }}>{ent.mentionCount}</span>
                </button>
              );
            })}
          </div>
          <button
            type="button"
            className="btn ghost sm"
            style={{ flexShrink: 0, whiteSpace: "nowrap" }}
            onClick={() => onNavigate("brain")}
          >
            View in Living Brain <ArrowUpRight size={13} />
          </button>
        </div>
      ) : null}

      {/* Two-Column Daily Command Grid */}
      <div className="today-grid">
        {/* Card 1: Your Tasks */}
        <section className="panel-card" style={{ order: preset === "meetings" ? 2 : 1 }}>
          <div className="panel-head">
            <h2 className="panel-title">
              <ListChecks size={15} /> Your tasks{" "}
              <span style={{ fontSize: 12, fontWeight: 400, color: "var(--ink-muted)" }}>
                {doneTasks.length} of {filteredTasks.length} done
              </span>
            </h2>
            <button type="button" className="btn ghost sm" onClick={() => onNavigate("tasks")}>
              Board <ArrowUpRight size={12} />
            </button>
          </div>
          <div className="today-meter">
            <div style={{ width: `${completionPct}%` }} />
          </div>

          {openTasks.length === 0 ? (
            <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
              No matching open tasks. Capture one below.
            </p>
          ) : (
            <ul className="item-list">
              {openTasks.slice(0, 5).map((t) => {
                const overdue = Boolean(t.due && t.due.slice(0, 10) < todayIso);
                return (
                  <li key={t.id} className="item-row" style={{ padding: "8px 10px" }}>
                    <label style={{ display: "flex", alignItems: "center", gap: 10, cursor: "pointer", minWidth: 0, flex: 1 }}>
                      <input
                        type="checkbox"
                        checked={false}
                        disabled={busyTask}
                        onChange={() => void toggleTask(t)}
                        aria-label={`Complete ${t.title}`}
                      />
                      <div style={{ minWidth: 0 }}>
                        <div style={{ fontSize: 13, fontWeight: 500, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                          {t.title}
                        </div>
                        {t.assignee || t.due ? (
                          <div style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>
                            {[t.assignee, t.due ? `Due ${t.due.slice(0, 10)}` : null].filter(Boolean).join(" · ")}
                          </div>
                        ) : null}
                      </div>
                    </label>
                    <span className={`chip ${overdue || t.priority === "urgent" || t.priority === "high" ? "eclaircie" : ""}`}>
                      {overdue ? "Overdue" : t.priority}
                    </span>
                  </li>
                );
              })}
            </ul>
          )}

          <form
            style={{ display: "flex", gap: 8 }}
            onSubmit={(e) => {
              e.preventDefault();
              void addQuickTask();
            }}
          >
            <input
              type="text"
              className="input"
              placeholder="Add a task for today…"
              value={newTaskTitle}
              onChange={(e) => setNewTaskTitle(e.target.value)}
            />
            <button type="submit" className="btn sm pousse" disabled={busyTask || !newTaskTitle.trim()}>
              <Plus size={13} /> Add
            </button>
          </form>

          {doneTasks.length > 0 ? (
            <div>
              <button
                type="button"
                className="btn ghost sm"
                onClick={() => setShowCompleted((v) => !v)}
              >
                <Check size={12} /> Completed · {doneTasks.length}
              </button>
              {showCompleted ? (
                <ul className="item-list" style={{ marginTop: 6 }}>
                  {doneTasks.slice(0, 4).map((t) => (
                    <li key={t.id} className="item-row" style={{ opacity: 0.65, padding: "6px 10px" }}>
                      <label style={{ display: "flex", alignItems: "center", gap: 8, cursor: "pointer" }}>
                        <input type="checkbox" checked onChange={() => void toggleTask(t)} />
                        <span style={{ textDecoration: "line-through", fontSize: 12.5 }}>{t.title}</span>
                      </label>
                    </li>
                  ))}
                </ul>
              ) : null}
            </div>
          ) : null}
        </section>

        {/* Card 2: Schedule & Meetings */}
        <section className="panel-card" style={{ order: preset === "meetings" ? 1 : 2 }}>
          <div className="panel-head">
            <h2 className="panel-title">
              <CalendarDays size={15} /> Schedule &amp; Meetings
            </h2>
            <button type="button" className="btn ghost sm" onClick={() => onNavigate("meetings")}>
              Meetings <ArrowUpRight size={12} />
            </button>
          </div>
          {scheduleItems.length === 0 ? (
            <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
              Connect Google Calendar or Outlook in Connections to stream live events here, or record
              meeting notes locally.
            </p>
          ) : (
            <ul className="item-list">
              {scheduleItems.map((item) => (
                <li key={item.id} className="item-row" style={{ padding: "8px 10px" }}>
                  <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
                    <span
                      style={{
                        fontFamily: "var(--font-mono)",
                        fontSize: 11.5,
                        color: "var(--pousse-muted)",
                        flexShrink: 0,
                      }}
                    >
                      {item.timeLabel}
                    </span>
                    <div style={{ minWidth: 0 }}>
                      <div style={{ fontSize: 13, fontWeight: 500, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                        {item.title}
                      </div>
                      <div style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>{item.meta}</div>
                    </div>
                  </div>
                  <button
                    type="button"
                    className="btn ghost sm icon-only"
                    onClick={() => (item.noteId ? onOpenNote(item.noteId) : onNavigate("meetings"))}
                    aria-label={`Open ${item.title}`}
                  >
                    <ArrowUpRight size={13} />
                  </button>
                </li>
              ))}
            </ul>
          )}
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <button type="button" className="btn sm" onClick={() => onNavigate("meetings")}>
              <Mic size={12} /> Start meeting notes
            </button>
            <button type="button" className="btn ghost sm" onClick={() => onNavigate("connections")}>
              Connect Google Calendar
            </button>
          </div>
        </section>

        {/* Card 3: Suggested Actions (Rust Insights) */}
        <section className="panel-card" style={{ order: 3 }}>
          <div className="panel-head">
            <h2 className="panel-title">
              <Lightbulb size={15} /> Suggested actions
            </h2>
            <span className="chip pousse">{activeInsights.length} live</span>
          </div>
          <ul className="item-list">
            {activeInsights.map((ins) => (
              <li key={ins.id} className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 6 }}>
                <div style={{ display: "flex", justifyContent: "space-between", width: "100%", gap: 8 }}>
                  <strong style={{ fontSize: 13 }}>{ins.title}</strong>
                  <span className={`chip ${ins.urgency === "high" ? "eclaircie" : ""}`}>
                    {ins.kind.replace(/_/g, " ")}
                  </span>
                </div>
                <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>{ins.detail}</span>
                <button
                  type="button"
                  className="btn sm"
                  onClick={() => {
                    if (ins.targetTab === "notes" && ins.itemId) onOpenNote(ins.itemId);
                    else onNavigate(ins.targetTab as AppTabId);
                  }}
                >
                  {ins.actionLabel} <ArrowRight size={12} />
                </button>
              </li>
            ))}
          </ul>
        </section>

        {/* Card 4: Recent Memories & Inbox Signals */}
        <section className="panel-card" style={{ order: 4 }}>
          <div className="panel-head">
            <h2 className="panel-title">
              <Inbox size={15} /> {preset === "inbox" ? "Inbox & Gmail signals" : "Recent memories"}
            </h2>
            <button type="button" className="btn ghost sm" onClick={() => onNavigate("notes")}>
              Notes Studio <ArrowUpRight size={12} />
            </button>
          </div>
          <ul className="item-list">
            {recentSignals.map((n: NoteItem) => (
              <li key={n.id} className="item-row" style={{ padding: "8px 10px" }}>
                <div style={{ display: "flex", alignItems: "center", gap: 9, minWidth: 0 }}>
                  {n.category === "email" ? (
                    <Mail size={14} style={{ color: "var(--eclaircie)", flexShrink: 0 }} />
                  ) : (
                    <FileText size={14} style={{ color: "var(--ink-muted)", flexShrink: 0 }} />
                  )}
                  <div style={{ minWidth: 0 }}>
                    <div style={{ fontSize: 13, fontWeight: 500, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                      {n.title}
                    </div>
                    <div style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>
                      {n.folder} · {relativeTime(n.updated)}
                    </div>
                  </div>
                </div>
                <button
                  type="button"
                  className="btn ghost sm icon-only"
                  onClick={() => onOpenNote(n.id)}
                  aria-label={`Open ${n.title}`}
                >
                  <ArrowUpRight size={13} />
                </button>
              </li>
            ))}
          </ul>
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", fontSize: 11.5, color: "var(--ink-muted)" }}>
            <span>
              {enterprise?.connected
                ? `Enterprise Brain paired (${enterprise.targets.length} dept)`
                : "Local Mac only — explicit confirm before Enterprise Brain"}
            </span>
            <button type="button" className="btn ghost sm" onClick={() => onNavigate("gateway")}>
              Enterprise Brain
            </button>
          </div>
        </section>
      </div>
    </div>
  );
}
