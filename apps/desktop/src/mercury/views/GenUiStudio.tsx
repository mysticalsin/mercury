import {
  BookmarkPlus,
  Compass,
  Link2,
  Play,
  RefreshCw,
  Sparkles,
} from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";
import {
  type BrainHealth,
  client,
  type GenUiBlock,
  type GenUiDocument,
  type GraphEdge,
  type GraphNode,
  type MentionRecord,
  type OrbItem,
  type OrbRunItem,
  type SkillItem,
  type TaskItem,
  type VaultOverview,
} from "../api/client";
import { sourceRoute } from "../places";
import { ForceGraphCanvas } from "../components/ForceGraphCanvas";

const QUICK_LENSES = [
  { label: "Executive Brain Canvas", prompt: "Visualize my entire Second Brain" },
  { label: "Graph & Unlinked Bridges", prompt: "Map my knowledge graph and unlinked mentions" },
  { label: "Commitments & Blockers", prompt: "Show urgent tasks and commitments" },
  { label: "Orbs & Rainmaker Skills", prompt: "Visualize my autonomous orbs and rainmaker skills" },
  { label: "DORA RFP Deep Dive", prompt: "DORA Margin Guardrail and Frankfurt RFP" },
];

const NEXT_STATUS: Record<TaskItem["status"], TaskItem["status"]> = {
  todo: "in-progress",
  "in-progress": "done",
  done: "todo",
  cancelled: "todo",
};

interface GenUiStudioProps {
  overview: VaultOverview;
  onRefresh: () => void;
  onOpenNote: (noteId: string) => void;
  go: (route: string) => void;
  say: (msg: string) => void;
}

export function GenUiStudio({
  overview,
  onRefresh,
  onOpenNote,
  go,
  say,
}: GenUiStudioProps) {
  const [prompt, setPrompt] = useState("Visualize my entire Second Brain");
  const [doc, setDoc] = useState<GenUiDocument | null>(null);
  const [compileError, setCompileError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [linkingKey, setLinkingKey] = useState<string | null>(null);
  const [runningOrbId, setRunningOrbId] = useState<string | null>(null);

  const compile = async (nextPrompt: string) => {
    setBusy(true);
    setCompileError(null);
    try {
      const res = await client.genui(nextPrompt);
      setDoc(res);
    } catch (ex) {
      const msg = ex instanceof Error ? ex.message : "Could not generate GenUI canvas";
      setCompileError(msg);
      say(msg);
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    void compile(prompt);
  }, [overview.notes.length, overview.tasks.length, overview.unlinked_mentions.length, overview.runs.length]);

  const onSubmit = (e: FormEvent) => {
    e.preventDefault();
    void compile(prompt);
  };

  const pinCurrentView = async () => {
    if (!doc) return;
    try {
      await client.saveView(doc.title.slice(0, 64), doc.prompt, doc.lens);
      say(`Pinned "${doc.title}" into Views/ on disk`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save GenUI view");
    }
  };

  const linkOneMention = async (m: MentionRecord) => {
    const key = `${m.source_note_id}:${m.target_note_id}`;
    setLinkingKey(key);
    try {
      await client.linkMention(m.target_note_id, m.source_note_id);
      say(`Linked "${m.matched_text}" in ${m.source_title} to [[${m.target_title}]]`);
      onRefresh();
      void compile(prompt);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not link mention");
    } finally {
      setLinkingKey(null);
    }
  };

  const cycleTask = async (task: TaskItem) => {
    const next = NEXT_STATUS[task.status];
    try {
      await client.patchTask(task.id, { status: next });
      say(`Marked "${task.title.slice(0, 40)}" as ${next}`);
      onRefresh();
      void compile(prompt);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not update task");
    }
  };

  const runOrbNow = async (orb: OrbItem, heartbeat: boolean) => {
    setRunningOrbId(orb.id);
    try {
      const res = await client.runOrb(orb.id, { heartbeat, manual: !heartbeat });
      say(
        res.run.quiet
          ? `${orb.name}: HEARTBEAT_OK (quiet, zero noise)`
          : `${orb.name} completed (${res.created_tasks.length} tasks created)`,
      );
      onRefresh();
      void compile(prompt);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not run Orb");
    } finally {
      setRunningOrbId(null);
    }
  };

  const renderBlock = (block: GenUiBlock) => {
    switch (block.component) {
      case "kpi_strip": {
        const items = (block.data.items as {
          label: string;
          value: string | number;
          meta?: string;
          hint?: string;
          tone: string;
        }[]) ?? [];
        return (
          <div className="kpi-strip">
            {items.map((item) => {
              const subtitle = item.meta ?? item.hint ?? "";
              return (
                <div key={item.label} className="kpi-cell">
                  <span className="kpi-label">{item.label}</span>
                  <span className="kpi-value">{item.value}</span>
                  {subtitle ? (
                    <span className="kpi-meta">
                      {item.tone === "pousse" ? (
                        <span className="chip pousse">{subtitle}</span>
                      ) : item.tone === "eclaircie" ? (
                        <span className="chip eclaircie">{subtitle}</span>
                      ) : (
                        subtitle
                      )}
                    </span>
                  ) : null}
                </div>
              );
            })}
          </div>
        );
      }

      case "force_graph": {
        const nodes = (block.data.nodes as GraphNode[]) ?? [];
        const edges = (block.data.edges as GraphEdge[]) ?? [];
        const highlightIds = (block.data.highlightIds as string[]) ?? [];
        return (
          <ForceGraphCanvas
            nodes={nodes}
            edges={edges}
            highlightIds={highlightIds}
            onSelectNode={(n) => {
              const route = sourceRoute(n.kind, n.id.replace(/^[a-z]+:/, ""));
              if (route) go(route);
            }}
          />
        );
      }

      case "health_radar": {
        const h = block.data as unknown as BrainHealth;
        const pct = h.score === null ? null : Math.max(0, Math.min(100, h.score));
        const shown = pct === null ? "—" : `${pct}%`;
        const tone = (pct ?? 0) >= 80;
        const circ = 2 * Math.PI * 38;
        const dash = ((pct ?? 0) / 100) * circ;
        return (
          <div style={{ display: "flex", gap: 18, alignItems: "center", flexWrap: "wrap" }}>
            <svg width="92" height="92" viewBox="0 0 96 96" aria-label={pct === null ? "Brain health unknown" : `Brain health ${shown}`}>
              <circle cx="48" cy="48" r="38" fill="none" stroke="var(--border-strong)" strokeWidth="7" />
              <circle
                cx="48"
                cy="48"
                r="38"
                fill="none"
                stroke={tone ? "#C7DF4E" : "#FF9A62"}
                strokeWidth="7"
                strokeDasharray={`${dash} ${circ}`}
                strokeLinecap="round"
                transform="rotate(-90 48 48)"
              />
              <text
                x="48"
                y="53"
                textAnchor="middle"
                fill="var(--ink)"
                fontFamily="var(--font-display)"
                fontWeight="600"
                fontSize="20"
              >
                {shown}
              </text>
            </svg>
            <div style={{ flex: 1, minWidth: 210, display: "flex", flexDirection: "column", gap: 6 }}>
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                <span className={`chip ${pct === null ? "" : tone ? "pousse" : "eclaircie"}`}>{h.status}</span>
                {h.link_density_pct === null ? null : <span className="chip">Links {h.link_density_pct}%</span>}
                {h.task_completion_pct === null ? null : <span className="chip">Tasks {h.task_completion_pct}%</span>}
                <span className="chip">Orphans {h.orphan_notes}</span>
              </div>
              <ul style={{ margin: "4px 0 0", paddingLeft: 18, fontSize: 12.5, color: "var(--ink-muted)" }}>
                {(h.recommendations ?? []).map((rec) => (
                  <li key={rec}>{rec}</li>
                ))}
              </ul>
            </div>
          </div>
        );
      }

      case "task_board": {
        const tasks = (block.data.tasks as TaskItem[]) ?? [];
        return (
          <ul className="item-list">
            {tasks.slice(0, 6).map((tk) => (
              <li key={tk.id} className="item-row">
                <div style={{ display: "flex", flexDirection: "column", gap: 4, minWidth: 0 }}>
                  <div style={{ fontWeight: 600, fontSize: 13 }}>{tk.title}</div>
                  <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                    <span className={`chip ${tk.priority === "urgent" || tk.priority === "high" ? "eclaircie" : ""}`}>
                      {tk.priority}
                    </span>
                    {tk.due ? <span className="chip">due {tk.due}</span> : null}
                    {tk.assignee ? (
                      <span className="chip">
                        <span className="rainmaker-dot" /> {tk.assignee}
                      </span>
                    ) : null}
                  </div>
                </div>
                <button
                  type="button"
                  className={`btn sm ${tk.status === "done" ? "pousse" : ""}`}
                  onClick={() => void cycleTask(tk)}
                >
                  {tk.status}
                </button>
              </li>
            ))}
          </ul>
        );
      }

      case "mention_actions": {
        const mentions = (block.data.mentions as MentionRecord[]) ?? [];
        if (mentions.length === 0) {
          return (
            <p style={{ margin: 0, fontSize: 13, color: "var(--ink-muted)" }}>
              All prose references across your notes are already connected with [[wikilinks]].
            </p>
          );
        }
        return (
          <ul className="item-list">
            {mentions.slice(0, 5).map((m) => {
              const key = `${m.source_note_id}:${m.target_note_id}`;
              return (
                <li key={key} className="item-row">
                  <div style={{ minWidth: 0 }}>
                    <div style={{ fontWeight: 600, fontSize: 13 }}>
                      {m.source_title} → <code>[[{m.target_title}]]</code>
                    </div>
                    <div style={{ fontSize: 12, color: "var(--ink-muted)", marginTop: 2 }}>
                      {m.excerpt}
                    </div>
                  </div>
                  <button
                    type="button"
                    className="btn pousse sm"
                    disabled={linkingKey === key}
                    onClick={() => void linkOneMention(m)}
                  >
                    <Link2 size={13} aria-hidden />
                    {linkingKey === key ? "Linking…" : "Link"}
                  </button>
                </li>
              );
            })}
          </ul>
        );
      }

      case "orb_stream": {
        const orbs = (block.data.orbs as OrbItem[]) ?? [];
        const runs = (block.data.runs as OrbRunItem[]) ?? [];
        return (
          <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
            <ul className="item-list">
              {orbs.map((o) => (
                <li key={o.id} className="item-row">
                  <div>
                    <div style={{ fontWeight: 600, fontSize: 13, display: "flex", alignItems: "center", gap: 6 }}>
                      <Compass size={14} aria-hidden /> {o.name}
                      <span className="chip">{o.effort}</span>
                    </div>
                    <div style={{ fontSize: 11.5, color: "var(--ink-muted)", marginTop: 2 }}>
                      {o.tools.length} allowlisted tools · {o.triggers[0] ?? "manual"}
                    </div>
                  </div>
                  <div style={{ display: "flex", gap: 6 }}>
                    <button
                      type="button"
                      className="btn sm"
                      disabled={runningOrbId === o.id}
                      onClick={() => void runOrbNow(o, true)}
                    >
                      Heartbeat
                    </button>
                    <button
                      type="button"
                      className="btn primary sm"
                      disabled={runningOrbId === o.id}
                      onClick={() => void runOrbNow(o, false)}
                    >
                      <Play size={12} aria-hidden /> Run
                    </button>
                  </div>
                </li>
              ))}
            </ul>
            {runs.length > 0 ? (
              <div style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                Latest run: <strong>{runs[0]?.orb_name}</strong> ({runs[0]?.status}) · {runs[0]?.summary}
              </div>
            ) : null}
          </div>
        );
      }

      case "skill_cards": {
        const skills = (block.data.skills as SkillItem[]) ?? [];
        return (
          <ul className="item-list">
            {skills.map((sk) => (
              <li key={sk.id} className="item-row">
                <div>
                  <div style={{ fontWeight: 600, fontSize: 13 }}>
                    {sk.name} <span className="chip pousse">v{sk.version}</span>
                  </div>
                  <div style={{ fontSize: 12, color: "var(--ink-muted)", marginTop: 3 }}>
                    {sk.description}
                  </div>
                  <div style={{ display: "flex", gap: 6, marginTop: 6, flexWrap: "wrap" }}>
                    {sk.rainmaker ? (
                      <span className="chip">
                        <span className="rainmaker-dot" /> {sk.rainmaker}
                      </span>
                    ) : null}
                    {sk.department ? <span className="chip">{sk.department}</span> : null}
                  </div>
                </div>
              </li>
            ))}
          </ul>
        );
      }

      case "note_grid": {
        const notes = (block.data.notes as {
          id: string;
          title: string;
          category: string;
          department?: string;
          wordCount: number;
          links: number;
          excerpt: string;
        }[]) ?? [];
        return (
          <ul className="item-list">
            {notes.map((n) => (
              <li key={n.id} className="item-row">
                <div>
                  <button
                    type="button"
                    className="btn ghost sm"
                    style={{ padding: 0, height: "auto", fontWeight: 600, color: "var(--ink)" }}
                    onClick={() => onOpenNote(n.id)}
                  >
                    {n.title}
                  </button>
                  <div style={{ fontSize: 12, color: "var(--ink-muted)", marginTop: 2 }}>
                    {n.excerpt}
                  </div>
                </div>
                <span className="chip">{n.department || n.category}</span>
              </li>
            ))}
          </ul>
        );
      }

      case "callout": {
        const body = String(block.data.body ?? "");
        return <p style={{ margin: 0, fontSize: 13.5, lineHeight: 1.6 }}>{body}</p>;
      }

      case "matrix_table": {
        const cols = (block.data.columns as string[]) ?? [];
        const rows = (block.data.rows as Record<string, string | number>[]) ?? [];
        return (
          <div style={{ overflowX: "auto" }}>
            <table style={{ width: "100%", borderCollapse: "collapse", fontSize: 12.5, fontVariantNumeric: "tabular-nums" }}>
              <thead>
                <tr>
                  {cols.map((c) => (
                    <th
                      key={c}
                      style={{
                        textAlign: "left",
                        padding: "7px 8px",
                        borderBottom: "1px solid var(--border-strong)",
                        fontFamily: "var(--font-mono)",
                        fontSize: 11,
                        fontWeight: 500,
                        color: "var(--ink-muted)",
                      }}
                    >
                      {c}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {rows.map((r, i) => (
                  <tr key={i}>
                    <td style={{ padding: "8px", borderBottom: "1px solid var(--border)", fontWeight: 600 }}>
                      {r.category}
                    </td>
                    <td style={{ padding: "8px", borderBottom: "1px solid var(--border)" }}>{r.notes}</td>
                    <td style={{ padding: "8px", borderBottom: "1px solid var(--border)" }}>{r.links}</td>
                    <td style={{ padding: "8px", borderBottom: "1px solid var(--border)" }}>{r.words}</td>
                    <td style={{ padding: "8px", borderBottom: "1px solid var(--border)" }}>{r.tasks}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        );
      }

      default:
        return <pre className="code-block">{JSON.stringify(block.data, null, 2)}</pre>;
    }
  };

  return (
    <div className="lb-page" aria-label="GenUI Visualization Studio">
      <header className="view-header">
        <div>
          <h1>{doc?.title ?? "GenUI Canvas"}</h1>
          <p className="view-header-sub">
            {doc?.summary ??
              "Synthesize live interactive visual views directly from your local Markdown vault."}
          </p>
        </div>
        <div className="view-header-actions">
          <button
            type="button"
            className="btn sm"
            onClick={() => void pinCurrentView()}
            disabled={!doc}
          >
            <BookmarkPlus size={13} aria-hidden /> Pin View
          </button>
        </div>
      </header>

      <section className="genui-prompt-card">
        <form className="genui-prompt-form" onSubmit={onSubmit}>
          <input
            type="text"
            className="input"
            style={{ flex: 1, minWidth: 240, height: 36 }}
            aria-label="GenUI visualization prompt"
            placeholder="Ask Mercury to visualize anything (e.g. 'DORA RFP risks', 'orphan notes', 'urgent tasks')…"
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
          />
          <button type="submit" className="btn pousse" disabled={busy}>
            <Sparkles size={14} aria-hidden /> {busy ? "Visualizing…" : "Visualize"}
          </button>
        </form>

        <div className="genui-lens-bar" role="group" aria-label="GenUI preset lenses">
          {QUICK_LENSES.map((l) => (
            <button
              key={l.label}
              type="button"
              className={`lens-pill${prompt === l.prompt ? " active" : ""}`}
              onClick={() => {
                setPrompt(l.prompt);
                void compile(l.prompt);
              }}
            >
              {l.label}
            </button>
          ))}
          {overview.saved_views
            .filter((sv) => !QUICK_LENSES.some((q) => q.prompt === sv.prompt))
            .map((sv) => (
              <button
                key={sv.id}
                type="button"
                className={`lens-pill${prompt === sv.prompt ? " active" : ""}`}
                onClick={() => {
                  setPrompt(sv.prompt);
                  void compile(sv.prompt);
                }}
              >
                Pinned: {sv.title}
              </button>
            ))}
        </div>
      </section>

      {compileError && !doc ? (
        <div className="panel-card" style={{ borderColor: "var(--danger-border)" }}>
          <div className="panel-head">
            <strong style={{ color: "var(--danger)" }}>Could not compile GenUI canvas</strong>
            <button type="button" className="btn sm" onClick={() => void compile(prompt)}>
              <RefreshCw size={12} /> Retry
            </button>
          </div>
          <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>{compileError}</p>
        </div>
      ) : busy && !doc ? (
        <div className="panel-card">
          <p style={{ margin: 0, fontSize: 13, color: "var(--ink-muted)" }}>
            Compiling live GenUI view directly from local Markdown files...
          </p>
        </div>
      ) : doc ? (
        <div className="genui-grid">
          {doc.blocks.map((block) => (
            <section
              key={block.id}
              className={`genui-block ${block.span}`}
              aria-label={block.title}
            >
              <header className="genui-block-head">
                <h2>{block.title}</h2>
                {block.subtitle ? <span className="genui-block-sub">{block.subtitle}</span> : null}
              </header>
              {renderBlock(block)}
            </section>
          ))}
        </div>
      ) : null}
    </div>
  );
}
