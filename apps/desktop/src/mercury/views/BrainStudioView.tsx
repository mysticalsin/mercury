import {
  ArrowRight,
  Bot,
  Brain,
  Building2,
  ChevronLeft,
  ChevronRight,
  FileText,
  Globe2,
  LayoutGrid,
  Network,
  Search,
  Sparkles,
  X,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import {
  client,
  type EnterpriseStatus,
  type HindsightGraphPayload,
  type VaultOverview,
} from "../api/client";
import { tabKeys } from "../tabs";
import {
  NeuralBrainCanvas,
  type NeuralLink,
  type NeuralNode,
} from "../components/NeuralBrainCanvas";
import { type BrainMotionMode, type Place, sourceRoute } from "../places";
import { count, linkName, plain } from "../words";
import { EnterprisePushModal } from "./EnterprisePushModal";
import { hasDepartmentServer } from "../department";
import { SendToCompany } from "../components/SendToCompany";

type BrainViewMode = "neural" | "orbit" | "matrix";
type KindFilter = "all" | "note" | "meeting" | "task" | "observation" | "mental_model" | "skill";

interface BrainStudioViewProps {
  overview: VaultOverview;
  enterprise: EnterpriseStatus | null;
  motionMode: BrainMotionMode;
  onChangeMotion: (mode: BrainMotionMode) => void;
  onOpenNote: (noteId: string) => void;
  onNavigate: (place: Place) => void;
  go: (route: string) => void;
  onAskMind: (prompt: string) => void;
  onRefresh: () => void;
  say: (msg: string) => void;
}

function cleanMarkdownPreview(raw: string, maxLen = 120): string {
  const plain = raw
    .replace(/^#{1,6}\s+/gm, "")
    .replace(/\[\[([^\]|]+)(?:\|([^\]]+))?\]\]/g, (_, target, alias) => alias || target)
    .replace(/(\*\*|__|\*|`|~~)/g, "")
    .replace(/^\s*[-*+]\s+/gm, "• ")
    .replace(/\s+/g, " ")
    .trim();
  if (plain.length <= maxLen) return plain;
  const slice = plain.slice(0, maxLen);
  const lastSpace = slice.lastIndexOf(" ");
  const cut = lastSpace > maxLen * 0.6 ? slice.slice(0, lastSpace) : slice;
  return `${cut.replace(/[,:;.\-–—\s]+$/, "")}…`;
}

export function BrainStudioView({
  overview,
  enterprise,
  motionMode,
  onChangeMotion,
  onOpenNote,
  onNavigate,
  go,
  onAskMind,
  onRefresh,
  say,
}: BrainStudioViewProps) {
  const [mode, setMode] = useState<BrainViewMode>("neural");
  const [filter, setFilter] = useState<KindFilter>("all");
  const [hindsight, setHindsight] = useState<HindsightGraphPayload | null>(null);
  const [selected, setSelected] = useState<NeuralNode | null>(null);
  const [dockQuery, setDockQuery] = useState("");
  const [highlightIds, setHighlightIds] = useState<string[]>([]);
  const [orbitPage, setOrbitPage] = useState(0);
  const [pushModalNote, setPushModalNote] = useState<{ id: string; title: string; body: string } | null>(null);

  useEffect(() => {
    let alive = true;
    void client
      .hindsightGraph()
      .then((g) => {
        if (alive) setHindsight(g);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [overview.notes.length, overview.meetings.length, overview.tasks.length]);

  const { allNodes, allLinks } = useMemo(() => {
    if (hindsight && hindsight.nodes.length > 0) {
      const nList: NeuralNode[] = hindsight.nodes.map((n) => ({
        id: n.id,
        sourceId: n.sourceId,
        kind: n.sourceKind,
        label: n.label,
        subtitle: n.snippet || n.clusterLabel,
        cluster: n.clusterLabel,
        degree: n.degree,
        factType: n.factType,
      }));
      const lList: NeuralLink[] = hindsight.edges.map((e) => ({
        from: e.from,
        to: e.to,
        kind: e.linkType,
        weight: e.weight,
      }));
      return { allNodes: nList, allLinks: lList };
    }
    const fallbackNodes: NeuralNode[] = overview.graph.nodes.map((n) => ({
      id: n.id,
      sourceId: n.id.replace(/^[a-z]+:/, ""),
      kind: n.kind,
      label: n.label,
      subtitle: n.meta,
      cluster: n.group,
      degree: n.degree,
    }));
    const fallbackLinks: NeuralLink[] = overview.graph.edges.map((e) => ({
      from: e.from,
      to: e.to,
      kind: e.kind,
    }));
    return { allNodes: fallbackNodes, allLinks: fallbackLinks };
  }, [hindsight, overview.graph]);

  const filtered = useMemo(() => {
    const nodes =
      filter === "all" ? allNodes : allNodes.filter((n) => n.kind === filter);
    const idSet = new Set(nodes.map((n) => n.id));
    const links = allLinks.filter((l) => idSet.has(l.from) && idSet.has(l.to));
    return { nodes, links };
  }, [allNodes, allLinks, filter]);

  // Light up what the search finds while the person types.
  useEffect(() => {
    const q = dockQuery.trim();
    if (!q) {
      setHighlightIds([]);
      return;
    }
    let cancelled = false;
    const timer = window.setTimeout(async () => {
      try {
        const res = await client.search(q);
        if (cancelled) return;
        const matched = new Set<string>();
        for (const hit of res.results) {
          matched.add(`${hit.kind}:${hit.id}`);
        }
        // Also match node labels directly (e.g. observations & mental models)
        const low = q.toLowerCase();
        for (const n of allNodes) {
          if (n.label.toLowerCase().includes(low) || n.subtitle.toLowerCase().includes(low)) {
            matched.add(n.id);
          }
        }
        setHighlightIds(Array.from(matched));
      } catch {
        if (!cancelled) setHighlightIds([]);
      }
    }, 110);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [dockQuery, allNodes]);

  // Connected 1-hop neighbors for the Obsidian Peek Drawer
  const selectedNeighbors = useMemo(() => {
    if (!selected) return [];
    const byId = new Map(allNodes.map((n) => [n.id, n]));
    const seen = new Set<string>();
    const out: { node: NeuralNode; edgeKind: string }[] = [];
    for (const l of allLinks) {
      const otherId = l.from === selected.id ? l.to : l.to === selected.id ? l.from : null;
      if (otherId && !seen.has(otherId)) {
        const target = byId.get(otherId);
        if (target) {
          seen.add(otherId);
          out.push({ node: target, edgeKind: l.kind });
        }
      }
    }
    return out;
  }, [selected, allNodes, allLinks]);

  const selectedFullNote = useMemo(() => {
    if (!selected || selected.kind !== "note") return null;
    return overview.notes.find((n) => n.id === selected.sourceId) ?? null;
  }, [selected, overview.notes]);

  const orbitTotalPages = Math.max(1, Math.ceil(filtered.nodes.length / 4));
  const safeOrbitPage = orbitPage % orbitTotalPages;
  const orbitSlice = filtered.nodes.slice(safeOrbitPage * 4, safeOrbitPage * 4 + 4);
  const orbitCard = (at: number) => {
    const node = orbitSlice[at];
    if (!node) return <div />;
    const note = node.kind === "note" ? overview.notes.find((n) => n.id === node.sourceId) : undefined;
    return (
      <button
        type="button"
        className="brain-orbit-card"
        style={{ gridColumn: at % 2 ? 3 : 1, gridRow: at < 2 ? 1 : 2 }}
        onClick={() => {
          if (note) onOpenNote(note.id);
          else {
            setSelected(node);
            setMode("neural");
          }
        }}
      >
        <span className={`chip ${at === 0 || at === 3 ? "pousse" : ""}`} style={{ alignSelf: "flex-start" }}>{note ? note.folder : plain(node.kind)}</span>
        <strong style={{ fontSize: 14 }}>{node.label}</strong>
        <span style={{ fontSize: 12, color: "#9bb0b7", lineHeight: 1.45 }}>
          {cleanMarkdownPreview(note && !note.locked ? note.body : node.subtitle, 118)}
        </span>
      </button>
    );
  };

  return (
    <div className="brain-studio" data-testid="lb-brain-studio">
      {/* Top Floating HUD */}
      <header className="brain-hud-top">
        <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
          <Brain size={18} style={{ color: "var(--pousse)", flexShrink: 0 }} />
          <div>
            <div style={{ fontFamily: "var(--font-display)", fontSize: 16, fontWeight: 600, color: "#ffffff", lineHeight: 1.15 }}>
              Living brain
            </div>
            <div style={{ fontFamily: "var(--font-mono)", fontSize: 11, color: "#90a4ac" }}>
              {count(filtered.nodes.length, "item")} · {count(filtered.links.length, "link")} ·{" "}
              {count(hindsight?.stats.entityCount ?? 0, "name")} · drag to turn
            </div>
          </div>
        </div>

        <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
          <div className="seg-tabs" role="tablist" onKeyDown={tabKeys} aria-label="Brain view" style={{ background: "rgba(233, 238, 234, 0.06)", borderColor: "rgba(233, 238, 234, 0.1)" }}>
            <button
              type="button"
              role="tab"
              aria-selected={mode === "neural"}
              tabIndex={mode === "neural" ? 0 : -1}
              className={`seg-tab ${mode === "neural" ? "active" : ""}`}
              onClick={() => setMode("neural")}
            >
              <Brain size={13} /> 3D map
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mode === "orbit"}
              tabIndex={mode === "orbit" ? 0 : -1}
              className={`seg-tab ${mode === "orbit" ? "active" : ""}`}
              onClick={() => setMode("orbit")}
            >
              <Globe2 size={13} /> Orbit
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mode === "matrix"}
              tabIndex={mode === "matrix" ? 0 : -1}
              className={`seg-tab ${mode === "matrix" ? "active" : ""}`}
              onClick={() => setMode("matrix")}
            >
              <LayoutGrid size={13} /> Grid
            </button>
          </div>

          <div style={{ display: "flex", gap: 4, flexWrap: "wrap" }}>
              {(
                [
                  ["all", "All"],
                  ["note", "Notes"],
                  ["meeting", "Meetings"],
                  ["task", "Tasks"],
                  ["observation", "Patterns"],
                  ["mental_model", "Summaries"],
                ] as [KindFilter, string][]
              ).map(([k, label]) => (
                <button
                  key={k}
                  type="button"
                  className={`chip clickable ${filter === k ? "pousse" : ""}`}
                  aria-pressed={filter === k}
                  style={{
                    background: filter === k ? "rgba(199, 223, 78, 0.2)" : "rgba(233, 238, 234, 0.06)",
                    color: filter === k ? "#C7DF4E" : "#c5d3d8",
                    borderColor: filter === k ? "rgba(199, 223, 78, 0.45)" : "rgba(233, 238, 234, 0.12)",
                  }}
                  onClick={() => setFilter(k)}
                >
                  {label}
                </button>
              ))}
          </div>

          <label className="motion-field">
            Motion
            <select
              className="select"
              value={motionMode}
              onChange={(event) => onChangeMotion(event.target.value as BrainMotionMode)}
            >
              <option value="balanced">Balanced</option>
              <option value="high">High</option>
              <option value="reduced">Reduced</option>
            </select>
          </label>

          <button
            type="button"
            className="btn sm"
            style={{ background: "rgba(233, 238, 234, 0.08)", color: "#edf2ef", borderColor: "rgba(233, 238, 234, 0.14)" }}
            onClick={() => onNavigate("graph")}
          >
            <Network size={13} /> Open mind graph
          </button>
        </div>
      </header>

      {/* Main Stage Body */}
      {mode === "neural" ? (
        <div className={`brain-stage-body${selected ? " with-drawer" : ""}`}>
          <div className="brain-canvas-wrap">
            <NeuralBrainCanvas
              variant="studio"
              nodes={filtered.nodes}
              links={filtered.links}
              highlightIds={highlightIds}
              selectedId={selected?.id ?? null}
              active={Boolean(dockQuery.trim())}
              motionMode={motionMode}
              onSelectNode={setSelected}
            />

            {/* Floating Search-and-Fire Glass Dock */}
            <form
              className="brain-dock"
              onSubmit={(e) => {
                e.preventDefault();
                if (dockQuery.trim()) onAskMind(dockQuery.trim());
              }}
            >
              <Search size={15} style={{ color: "var(--pousse)", flexShrink: 0 }} />
              <input
                type="text"
                placeholder="Type to light up matches, or press Enter to ask Mercury…"
                value={dockQuery}
                onChange={(e) => setDockQuery(e.target.value)}
                aria-label="Search or ask"
              />
              {highlightIds.length > 0 ? (
                <span className="chip pousse" style={{ flexShrink: 0 }}>
                  {count(highlightIds.length, "match", "matches")}
                </span>
              ) : null}
              {dockQuery ? (
                <button
                  type="button"
                  className="btn ghost sm icon-only"
                  style={{ color: "#9eb1b8" }}
                  onClick={() => setDockQuery("")}
                  aria-label="Clear search"
                >
                  <X size={13} />
                </button>
              ) : null}
              <button
                type="submit"
                className="btn pousse sm"
                disabled={!dockQuery.trim()}
                title="Ask Mercury. The answer lists its sources."
              >
                Ask <ArrowRight size={12} />
              </button>
            </form>
          </div>

          {/* Right-hand Obsidian Peek Drawer */}
          {selected ? (
            <aside className="brain-drawer" aria-label="Selected item">
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-start", gap: 8 }}>
                <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                  <span className="chip pousse">{plain(selected.kind)}</span>
                  {selected.factType && selected.factType !== selected.kind ? (
                    <span className="chip">{plain(selected.factType)}</span>
                  ) : null}
                </div>
                <button
                  type="button"
                  className="btn ghost sm icon-only"
                  style={{ color: "#b6c7cc" }}
                  onClick={() => setSelected(null)}
                  aria-label="Close details"
                >
                  <X size={14} />
                </button>
              </div>

              <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 18, color: "#ffffff", lineHeight: 1.25 }}>
                {selected.label}
              </h2>
              <div style={{ fontSize: 11.5, fontFamily: "var(--font-mono)", color: "#8ba0a7" }}>
                Group: {selected.cluster} · {count(selected.degree, "link")}
              </div>

              <div
                style={{
                  padding: 12,
                  borderRadius: 11,
                  background: "rgba(233, 238, 234, 0.04)",
                  border: "1px solid rgba(233, 238, 234, 0.09)",
                  fontSize: 12.5,
                  lineHeight: 1.55,
                  color: "#d4e0e3",
                  maxHeight: 200,
                  flexShrink: 0,
                  overflowY: "auto",
                  whiteSpace: "pre-wrap",
                }}
              >
                {selectedFullNote ? cleanMarkdownPreview(selectedFullNote.body, 720) : cleanMarkdownPreview(selected.subtitle, 420)}
              </div>

              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                {selected.kind === "note" ? (
                  <button
                    type="button"
                    className="btn pousse sm"
                    onClick={() => onOpenNote(selected.sourceId)}
                  >
                    <FileText size={12} /> Open note
                  </button>
                ) : selected.kind === "meeting" ? (
                  <button type="button" className="btn pousse sm" onClick={() => go(sourceRoute("meeting", selected.sourceId) as string)}>
                    Open meeting
                  </button>
                ) : selected.kind === "task" ? (
                  <button type="button" className="btn pousse sm" onClick={() => onNavigate("tasks")}>
                    Open tasks
                  </button>
                ) : null}

                <button
                  type="button"
                  className="btn sm"
                  style={{ background: "rgba(233, 238, 234, 0.08)", color: "#edf2ef", borderColor: "rgba(233, 238, 234, 0.14)" }}
                  onClick={() => onAskMind(`Tell me everything connected to ${selected.label}`)}
                >
                  <Bot size={12} /> Ask about this
                </button>

                {selectedFullNote && !selectedFullNote.locked ? (
                  <SendToCompany
                    kind="note"
                    id={selectedFullNote.id}
                    old={
                      hasDepartmentServer(enterprise) ? (
                      <button
                        type="button"
                        className="btn sm"
                        style={{ background: "rgba(255, 154, 98, 0.14)", color: "#ffb083", borderColor: "rgba(255, 154, 98, 0.34)" }}
                        onClick={() => {
                          if (enterprise?.connected) {
                            // What is sent is the whole text, also where only its beginning is here.
                            const whole = selectedFullNote.partial
                              ? client.note(selectedFullNote.id).then(({ note }) => note)
                              : Promise.resolve(selectedFullNote);
                            void whole
                              .then(({ id, title, body }) => setPushModalNote({ id, title, body }))
                              .catch((ex) => say(ex instanceof Error ? ex.message : "Could not read the note"));
                          } else {
                            say("Connect Enterprise Brain first. Nothing is sent until you confirm.");
                            onNavigate("gateway");
                          }
                        }}
                        title="You check what will be sent and confirm before anything leaves this computer"
                      >
                        <Building2 size={12} /> Send to a department
                      </button>
                                          ) : null
                    }
                  />
                ) : null}
              </div>

              <hr style={{ width: "100%", border: 0, borderTop: "1px solid rgba(233, 238, 234, 0.1)" }} />

              <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                <span style={{ fontSize: 11.5, fontWeight: 600, color: "#9eb1b8", textTransform: "uppercase", letterSpacing: "0.05em" }}>
                  Linked items ({selectedNeighbors.length})
                </span>
                {selectedNeighbors.length === 0 ? (
                  <span style={{ fontSize: 12, color: "#7f949b" }}>
                    No links yet. To link a note, type its title between double square brackets.
                  </span>
                ) : (
                  selectedNeighbors.map(({ node, edgeKind }) => (
                    <button
                      key={node.id}
                      type="button"
                      className="brain-orbit-card"
                      style={{ padding: "8px 10px" }}
                      onClick={() => setSelected(node)}
                    >
                      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 6 }}>
                        <strong style={{ fontSize: 12.5 }}>{node.label}</strong>
                        <span className="chip" style={{ fontSize: 10 }}>{linkName(edgeKind)}</span>
                      </div>
                    </button>
                  ))
                )}
              </div>
            </aside>
          ) : null}
        </div>
      ) : mode === "orbit" ? (
        /* Orbit: the sphere with four cards around it */
        <div className="brain-orbit-stage">
          <div className="brain-orbit-grid">
            {orbitCard(0)}
            {orbitCard(1)}

            <div className="brain-orbit-center">
              <div style={{ width: 250, height: 250, borderRadius: "50%", overflow: "hidden" }}>
                <NeuralBrainCanvas variant="orb" active motionMode={motionMode} />
              </div>
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <button
                  type="button"
                  className="btn sm"
                  style={{ background: "rgba(233,238,234,0.08)", color: "#edf2ef", borderColor: "rgba(233,238,234,0.14)" }}
                  onClick={() => setOrbitPage((p) => (p - 1 + orbitTotalPages) % orbitTotalPages)}
                  aria-label="Previous items"
                >
                  <ChevronLeft size={14} />
                </button>
                <span style={{ fontSize: 12, fontFamily: "var(--font-mono)", color: "#9bb0b7" }}>
                  {safeOrbitPage + 1} / {orbitTotalPages}
                </span>
                <button
                  type="button"
                  className="btn sm"
                  style={{ background: "rgba(233,238,234,0.08)", color: "#edf2ef", borderColor: "rgba(233,238,234,0.14)" }}
                  onClick={() => setOrbitPage((p) => (p + 1) % orbitTotalPages)}
                  aria-label="Next items"
                >
                  <ChevronRight size={14} />
                </button>
              </div>
            </div>

            {orbitCard(2)}
            {orbitCard(3)}
          </div>
        </div>
      ) : (
        /* Matrix Overview Mode */
        <div style={{ padding: 20, overflowY: "auto", flex: 1 }}>
          <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(min(260px, 100%), 1fr))", gap: 12 }}>
            {filtered.nodes.map((n) => (
              <button
                key={n.id}
                type="button"
                className="brain-orbit-card"
                onClick={() => {
                  setSelected(n);
                  setMode("neural");
                }}
              >
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 6 }}>
                  <span className="chip pousse">{plain(n.kind)}</span>
                  <span style={{ fontSize: 11, fontFamily: "var(--font-mono)", color: "#8ba0a7" }}>
                    <Sparkles size={10} style={{ verticalAlign: "-1px", marginRight: 3 }} />
                    {count(n.degree, "link")}
                  </span>
                </div>
                <strong style={{ fontSize: 14 }}>{n.label}</strong>
                <span style={{ fontSize: 12, color: "#9bb0b7", lineHeight: 1.45 }}>
                  {cleanMarkdownPreview(n.subtitle, 130)}
                </span>
              </button>
            ))}
          </div>
        </div>
      )}

      {pushModalNote && enterprise?.connected ? (
        <EnterprisePushModal
          noteId={pushModalNote.id}
          noteTitle={pushModalNote.title}
          noteBody={pushModalNote.body}
          enterprise={enterprise}
          onClose={() => setPushModalNote(null)}
          onPushed={() => {
            onRefresh();
          }}
          say={say}
        />
      ) : null}
    </div>
  );
}
