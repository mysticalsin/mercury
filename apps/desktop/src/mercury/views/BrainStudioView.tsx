import {
  ChevronRight,
  Crosshair,
  List,
  Minus,
  Pause,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  X,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  client,
  type EnterpriseStatus,
  type HindsightGraphPayload,
  type VaultOverview,
} from "../api/client";
import { ConstellationCanvas } from "../components/ConstellationCanvas";
import {
  NeuralBrainCanvas,
  nodeGlyphGroup,
  type NeuralLink,
  type NeuralNode,
} from "../components/NeuralBrainCanvas";
import { type BrainMotionMode, type Place, sourceRoute } from "../places";
import { EnterprisePushModal } from "./EnterprisePushModal";

type BrainViewMode = "cortex" | "network" | "list";
type KindFilter = "all" | "note" | "context" | "work" | "meeting" | "task" | "observation" | "mental_model";
type LinkFilter = "all" | "markdown" | "entity" | "semantic" | "causal";
type LayerFilter = "all" | "world" | "experience" | "observation" | "mental_model";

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

function cleanMarkdownPreview(raw: string, maxLen = 180): string {
  const plain = raw
    .replace(/^#{1,6}\s+/gm, "")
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

function formatDateDmy(iso?: string | null): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso.slice(0, 10);
  const dd = String(d.getDate()).padStart(2, "0");
  const mm = String(d.getMonth() + 1).padStart(2, "0");
  const yyyy = d.getFullYear();
  return `${dd}/${mm}/${yyyy}`;
}

function describeLinkRelation(kind: string, direction: "incoming" | "outgoing"): string {
  const k = kind.toLowerCase();
  if (k === "wikilink" || k === "markdown") return `Markdown link · ${direction}`;
  if (k === "entity") return `Markdown record: based on · ${direction}`;
  if (k === "causal") return `Causal link · ${direction}`;
  if (k === "temporal") return `Temporal link · ${direction}`;
  return `Semantic link · ${direction}`;
}

const LINK_CYCLE: { id: LinkFilter; label: string }[] = [
  { id: "all", label: "All links" },
  { id: "markdown", label: "Markdown links" },
  { id: "entity", label: "Entity links" },
  { id: "semantic", label: "Semantic links" },
  { id: "causal", label: "Causal links" },
];

const LAYER_CYCLE: { id: LayerFilter; label: string }[] = [
  { id: "all", label: "All layers" },
  { id: "world", label: "World" },
  { id: "experience", label: "Experience" },
  { id: "observation", label: "Observation" },
  { id: "mental_model", label: "Mental model" },
];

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
  const [mode, setMode] = useState<BrainViewMode>("cortex");
  const [filter, setFilter] = useState<KindFilter>("all");
  const [linkFilter, setLinkFilter] = useState<LinkFilter>("all");
  const [layerFilter, setLayerFilter] = useState<LayerFilter>("all");
  const [hindsight, setHindsight] = useState<HindsightGraphPayload | null>(null);
  const [selected, setSelected] = useState<NeuralNode | null>(null);
  const [dockQuery, setDockQuery] = useState("");
  const [highlightIds, setHighlightIds] = useState<string[]>([]);
  const [searchMs, setSearchMs] = useState<number | null>(null);
  const [paused, setPaused] = useState(false);
  const [zoom, setZoom] = useState(1);
  const [resetCounter, setResetCounter] = useState(0);
  const [centerCounter, setCenterCounter] = useState(0);
  const inspectorRef = useRef<HTMLElement>(null);
  const [pushModalNote, setPushModalNote] = useState<{
    id: string;
    title: string;
    body: string;
  } | null>(null);

  useEffect(() => {
    if (inspectorRef.current) {
      inspectorRef.current.scrollTop = 0;
    }
  }, [selected?.id]);

  const loadGraph = useCallback(() => {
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
  }, []);

  useEffect(() => loadGraph(), [loadGraph, overview.notes.length, overview.meetings.length, overview.tasks.length]);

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
      factType: n.kind === "note" ? "world" : n.kind === "meeting" ? "experience" : "world",
    }));
    const fallbackLinks: NeuralLink[] = overview.graph.edges.map((e) => ({
      from: e.from,
      to: e.to,
      kind: e.kind,
    }));
    return { allNodes: fallbackNodes, allLinks: fallbackLinks };
  }, [hindsight, overview.graph]);

  // Auto-select the highest-degree unlocked note on first load when data exists so
  // users immediately see the luminous synapse arcs and right inspector (matching 0.2.0)
  useEffect(() => {
    if (!selected && allNodes.length > 0) {
      const top = [...allNodes].sort((a, b) => b.degree - a.degree)[0];
      if (top && top.degree > 0) {
        setSelected(top);
      }
    }
  }, [allNodes, selected]);

  const filtered = useMemo(() => {
    let nodes = allNodes;
    if (filter === "note") nodes = nodes.filter((n) => nodeGlyphGroup(n.kind) === "note");
    else if (filter === "context") nodes = nodes.filter((n) => nodeGlyphGroup(n.kind) === "context");
    else if (filter === "work") nodes = nodes.filter((n) => nodeGlyphGroup(n.kind) === "work");
    else if (filter !== "all") nodes = nodes.filter((n) => n.kind === filter);

    if (layerFilter !== "all") {
      nodes = nodes.filter((n) => (n.factType ?? "world") === layerFilter);
    }

    const idSet = new Set(nodes.map((n) => n.id));
    let links = allLinks.filter((l) => idSet.has(l.from) && idSet.has(l.to));
    if (linkFilter !== "all") {
      links = links.filter((l) => {
        const k = l.kind.toLowerCase();
        if (linkFilter === "markdown") return k === "wikilink" || k === "markdown";
        return k === linkFilter;
      });
    }
    return { nodes, links };
  }, [allNodes, allLinks, filter, layerFilter, linkFilter]);

  // Real-time Hybrid RRF search-and-fire illumination inside the 3D Cortex
  useEffect(() => {
    const q = dockQuery.trim();
    if (!q) {
      setHighlightIds([]);
      setSearchMs(null);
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
        const low = q.toLowerCase();
        for (const n of allNodes) {
          if (n.label.toLowerCase().includes(low) || n.subtitle.toLowerCase().includes(low)) {
            matched.add(n.id);
          }
        }
        setHighlightIds(Array.from(matched));
        setSearchMs(typeof res.elapsedMs === "number" ? res.elapsedMs : null);
      } catch {
        if (!cancelled) setHighlightIds([]);
      }
    }, 110);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [dockQuery, allNodes]);

  // Connected 1-hop neighbors with incoming/outgoing provenance for the Inspector
  const selectedNeighbors = useMemo(() => {
    if (!selected) return [];
    const byId = new Map(allNodes.map((n) => [n.id, n]));
    const seen = new Set<string>();
    const out: { node: NeuralNode; edgeKind: string; direction: "incoming" | "outgoing" }[] = [];
    for (const l of allLinks) {
      if (l.from === selected.id && !seen.has(l.to)) {
        const target = byId.get(l.to);
        if (target) {
          seen.add(l.to);
          out.push({ node: target, edgeKind: l.kind, direction: "outgoing" });
        }
      } else if (l.to === selected.id && !seen.has(l.from)) {
        const target = byId.get(l.from);
        if (target) {
          seen.add(l.from);
          out.push({ node: target, edgeKind: l.kind, direction: "incoming" });
        }
      }
    }
    return out;
  }, [selected, allNodes, allLinks]);

  const selectedFullNote = useMemo(() => {
    if (!selected || selected.kind !== "note") return null;
    return overview.notes.find((n) => n.id === selected.sourceId) ?? null;
  }, [selected, overview.notes]);

  const selectedEntityTags = useMemo(() => {
    if (!selected) return [];
    const tags = new Set<string>();
    if (selectedFullNote) {
      for (const t of selectedFullNote.tags) tags.add(t);
    }
    if (hindsight?.entities) {
      for (const ent of hindsight.entities) {
        if (
          ent.memories.some(
            (m) => m.sourceId === selected.sourceId || m.sourceId === selected.id,
          )
        ) {
          tags.add(ent.canonicalName);
        }
      }
    }
    return Array.from(tags).slice(0, 6);
  }, [selected, selectedFullNote, hindsight]);

  const handleDropFiles = useCallback(
    async (files: FileList) => {
      let saved = 0;
      for (const file of Array.from(files).slice(0, 5)) {
        try {
          const text = await file.text();
          const title = file.name.replace(/\.[^.]+$/, "") || "Dropped note";
          await client.upsertNote({
            title,
            body: text.slice(0, 50_000) || `Dropped file: ${file.name}`,
            folder: "Notes",
            tags: ["captured"],
          });
          saved += 1;
        } catch {
          // ignore unreadable binary
        }
      }
      if (saved > 0) {
        say(`Saved ${saved} ${saved === 1 ? "file" : "files"} into Mercury Brain`);
        onRefresh();
      } else {
        say("Drop a Markdown or text file to save it into Mercury Brain.");
      }
    },
    [onRefresh, say],
  );

  const cycleLinkFilter = () => {
    const idx = LINK_CYCLE.findIndex((c) => c.id === linkFilter);
    setLinkFilter(LINK_CYCLE[(idx + 1) % LINK_CYCLE.length].id);
  };

  const cycleLayerFilter = () => {
    const idx = LAYER_CYCLE.findIndex((c) => c.id === layerFilter);
    setLayerFilter(LAYER_CYCLE[(idx + 1) % LAYER_CYCLE.length].id);
  };

  const linkLabel = LINK_CYCLE.find((c) => c.id === linkFilter)?.label ?? "All links";
  const layerLabel = LAYER_CYCLE.find((c) => c.id === layerFilter)?.label ?? "All layers";
  const healthScore = overview.health?.score ?? null;
  const networkNodes = useMemo(() => {
    if (hindsight?.nodes.length) {
      const ids = new Set(filtered.nodes.map((n) => n.id));
      return hindsight.nodes.filter((n) => ids.has(n.id));
    }
    return filtered.nodes.map((n, idx) => ({
      id: n.id,
      sourceId: n.sourceId,
      sourceKind: n.kind,
      label: n.label,
      factType: (n.factType as "world" | "experience" | "observation" | "mental_model") || "world",
      clusterKey: n.cluster,
      clusterLabel: n.cluster,
      snippet: n.subtitle,
      entities: [],
      tags: [],
      degree: n.degree,
      proofCount: 1,
      confidence: 1,
      connectivityHeat: Math.min(1, n.degree / 8),
      recencyHeat: 0.6,
      occurredAt: "",
      mentionedAt: "",
      fx: Math.cos(idx * 2.399) * 0.45,
      fy: Math.sin(idx * 2.399) * 0.45,
    }));
  }, [hindsight, filtered.nodes]);
  const networkEdges = useMemo(() => {
    return filtered.links.map((l) => ({
      from: l.from,
      to: l.to,
      linkType: (l.kind as "causal" | "entity" | "semantic" | "temporal") || "semantic",
      weight: l.weight ?? 0.7,
      label: l.kind,
    }));
  }, [filtered.links]);

  const namedByCount = selectedNeighbors.filter((n) => n.direction === "incoming").length;

  return (
    <div className="brain-studio" data-testid="lb-brain-studio">
      {/* Top 0.2.0 Toolbar Row */}
      <header className="cortex-toolbar">
        <div className="cortex-stats">
          <span className="cortex-counts">
            {filtered.nodes.length} {filtered.nodes.length === 1 ? "item" : "items"} ·{" "}
            {filtered.links.length} {filtered.links.length === 1 ? "connection" : "connections"}
          </span>
          {healthScore !== null ? <span className="cortex-health-pill">Health {healthScore}%</span> : null}
        </div>

        <div className="cortex-controls">
          <form
            className="cortex-search"
            onSubmit={(e) => {
              e.preventDefault();
              if (dockQuery.trim()) onAskMind(dockQuery.trim());
            }}
          >
            <Search size={14} className="cortex-search-icon" aria-hidden="true" />
            <input
              type="text"
              placeholder="Find a note or person"
              value={dockQuery}
              onChange={(e) => setDockQuery(e.target.value)}
              aria-label="Find a note or person or ask Mercury Brain"
            />
            {highlightIds.length > 0 ? (
              <span className="cortex-lit-badge">
                {highlightIds.length} lit{searchMs !== null ? ` · ${searchMs.toFixed(1)}ms` : ""}
              </span>
            ) : null}
            {dockQuery ? (
              <button
                type="button"
                className="cortex-clear-btn"
                onClick={() => setDockQuery("")}
                aria-label="Clear brain search"
              >
                <X size={12} />
              </button>
            ) : null}
          </form>

          <select
            className="cortex-select"
            aria-label="Filter items"
            value={filter}
            onChange={(e) => setFilter(e.target.value as KindFilter)}
          >
            <option value="all">All items</option>
            <option value="note">Notes</option>
            <option value="context">Context</option>
            <option value="work">Work</option>
            <option value="meeting">Meetings</option>
            <option value="task">Tasks</option>
            <option value="observation">Observations</option>
            <option value="mental_model">Models</option>
          </select>

          <button type="button" className="cortex-filter-btn" onClick={cycleLinkFilter}>
            {linkLabel}
          </button>

          <button type="button" className="cortex-filter-btn" onClick={cycleLayerFilter}>
            {layerLabel}
          </button>

          <select
            className="cortex-select cortex-motion-select"
            aria-label="Motion"
            value={motionMode}
            onChange={(event) => onChangeMotion(event.target.value as BrainMotionMode)}
          >
            <option value="balanced">Balanced</option>
            <option value="high">High</option>
            <option value="reduced">Reduced</option>
          </select>

          <button
            type="button"
            className="cortex-icon-btn"
            onClick={() => {
              onRefresh();
              loadGraph();
            }}
            aria-label="Refresh Mercury Brain"
            title="Refresh Mercury Brain"
          >
            <RefreshCw size={14} />
          </button>
        </div>
      </header>

      {/* Framed Pure-Black Stage */}
      <section className={`cortex-stage${selected ? " with-inspector" : ""}`}>
        <div className="cortex-canvas-pane">
          {/* Top-left Mode Segmented Pill (Cortex | Network | List) */}
          <div className="cortex-mode-tabs" role="tablist" aria-label="Brain visualization mode">
            <button
              type="button"
              role="tab"
              aria-selected={mode === "cortex"}
              className={`cortex-mode-tab${mode === "cortex" ? " active" : ""}`}
              onClick={() => setMode("cortex")}
            >
              Cortex
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mode === "network"}
              className={`cortex-mode-tab${mode === "network" ? " active" : ""}`}
              onClick={() => setMode("network")}
            >
              Network
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mode === "list"}
              className={`cortex-mode-tab${mode === "list" ? " active" : ""}`}
              onClick={() => setMode("list")}
            >
              <List size={13} /> List
            </button>
          </div>

          {mode === "cortex" ? (
            <div className="cortex-hint" aria-hidden="true">
              Drag to orbit · Shift to pan
            </div>
          ) : null}

          {mode === "cortex" ? (
            <NeuralBrainCanvas
              variant="studio"
              nodes={filtered.nodes}
              links={filtered.links}
              highlightIds={highlightIds}
              selectedId={selected?.id ?? null}
              active={Boolean(dockQuery.trim())}
              motionMode={motionMode}
              paused={paused}
              zoom={zoom}
              resetCounter={resetCounter}
              centerCounter={centerCounter}
              onZoomChange={setZoom}
              onSelectNode={setSelected}
              onDropFiles={handleDropFiles}
            />
          ) : mode === "network" ? (
            <div style={{ width: "100%", height: "100%", paddingTop: 48 }}>
              <ConstellationCanvas
                nodes={networkNodes}
                edges={networkEdges}
                selectedId={selected?.id ?? null}
                highlightIds={highlightIds}
                colorMode="fact_type"
                showHulls={false}
                motionMode={motionMode}
                onSelectNode={(n) => {
                  const found = filtered.nodes.find((x) => x.id === n.id);
                  if (found) setSelected(found);
                }}
              />
            </div>
          ) : (
            <div className="cortex-list-view">
              {filtered.nodes.length === 0 ? (
                <div className="cortex-empty">No items match the current filter.</div>
              ) : (
                filtered.nodes.map((n) => {
                  const grp = nodeGlyphGroup(n.kind);
                  return (
                    <button
                      key={n.id}
                      type="button"
                      className={`cortex-list-row${selected?.id === n.id ? " active" : ""}`}
                      onClick={() => setSelected(n)}
                    >
                      <span className="cortex-glyph" aria-hidden="true">
                        {grp === "note" ? "●" : grp === "context" ? "○" : "◆"}
                      </span>
                      <span className="cortex-list-main">
                        <strong>{n.label}</strong>
                        <small>{cleanMarkdownPreview(n.subtitle, 96)}</small>
                      </span>
                      <span className="cortex-list-deg">{n.degree} links</span>
                      <ChevronRight size={14} className="cortex-chev" />
                    </button>
                  );
                })
              )}
            </div>
          )}

          {/* Bottom-left Floating Zoom Bar + Category Legend */}
          {mode === "cortex" ? (
            <div className="cortex-bottom-left">
              <div className="cortex-zoom-pill" role="group" aria-label="Zoom controls">
                <button
                  type="button"
                  onClick={() => setZoom((z) => Math.max(0.55, +(z - 0.15).toFixed(2)))}
                  aria-label="Zoom out"
                >
                  <Minus size={13} />
                </button>
                <span className="cortex-zoom-pct">{Math.round(zoom * 100)}%</span>
                <button
                  type="button"
                  onClick={() => setZoom((z) => Math.min(2.2, +(z + 0.15).toFixed(2)))}
                  aria-label="Zoom in"
                >
                  <Plus size={13} />
                </button>
                <button
                  type="button"
                  onClick={() => setCenterCounter((c) => c + 1)}
                  aria-label="Center cortex"
                  title="Center cortex"
                >
                  <Crosshair size={13} />
                </button>
                <button
                  type="button"
                  onClick={() => setResetCounter((c) => c + 1)}
                  aria-label="Reset view"
                  title="Reset view"
                >
                  <RotateCcw size={13} />
                </button>
              </div>

              <div className="cortex-legend" aria-label="Node types">
                <span>
                  <i className="g-dot" /> Note
                </span>
                <span>
                  <i className="g-ring" /> Context
                </span>
                <span>
                  <i className="g-dia" /> Work
                </span>
              </div>
            </div>
          ) : null}

          {/* Bottom-right Pause & Visible Count */}
          <div className="cortex-bottom-right">
            {mode === "cortex" ? (
              <button
                type="button"
                className="cortex-pause-btn"
                onClick={() => setPaused((p) => !p)}
                aria-label={paused ? "Resume rotation" : "Pause rotation"}
                title={paused ? "Resume rotation" : "Pause rotation"}
              >
                {paused ? <Play size={13} /> : <Pause size={13} />}
              </button>
            ) : null}
            <span className="cortex-visible-count">{filtered.nodes.length} visible</span>
          </div>
        </div>

        {/* Right-Side Sleek Inspector Panel (Matches Screenshot `Studio visit`) */}
        {selected ? (
          <aside ref={inspectorRef} className="cortex-inspector" aria-label="Selected item inspector">
            <div className="cortex-inspector-head">
              <span className="cortex-eyebrow">
                {nodeGlyphGroup(selected.kind).toUpperCase()}
              </span>
              <button
                type="button"
                className="cortex-close-btn"
                onClick={() => setSelected(null)}
                aria-label="Close inspector"
              >
                <X size={15} />
              </button>
            </div>

            <h2 className="cortex-inspector-title">{selected.label}</h2>
            <div className="cortex-inspector-meta">
              <div>
                {selectedFullNote?.folder || selected.cluster}
                {selectedFullNote?.updated ? ` · ${formatDateDmy(selectedFullNote.updated)}` : ""}
              </div>
              <div>
                {selected.factType || "world"}, named by {namedByCount}{" "}
                {namedByCount === 1 ? "item" : "items"}
              </div>
            </div>

            <p className="cortex-inspector-excerpt">
              {selectedFullNote
                ? cleanMarkdownPreview(selectedFullNote.body, 320)
                : cleanMarkdownPreview(selected.subtitle, 240)}
            </p>

            <div className="cortex-inspector-actions">
              {selected.kind === "note" ? (
                <button
                  type="button"
                  className="cortex-btn-primary"
                  onClick={() => onOpenNote(selected.sourceId)}
                >
                  Open note
                </button>
              ) : selected.kind === "meeting" ? (
                <button
                  type="button"
                  className="cortex-btn-primary"
                  onClick={() => go(sourceRoute("meeting", selected.sourceId) as string)}
                >
                  Open meeting
                </button>
              ) : selected.kind === "task" ? (
                <button
                  type="button"
                  className="cortex-btn-primary"
                  onClick={() => onNavigate("tasks")}
                >
                  Open task
                </button>
              ) : null}

              <button
                type="button"
                className="cortex-btn-secondary"
                onClick={() => onAskMind(`Tell me everything connected to ${selected.label}`)}
              >
                Ask about it
              </button>

              {selectedFullNote && !selectedFullNote.locked ? (
                <button
                  type="button"
                  className="cortex-btn-secondary"
                  onClick={() => {
                    if (enterprise?.connected) {
                      setPushModalNote({
                        id: selectedFullNote.id,
                        title: selectedFullNote.title,
                        body: selectedFullNote.body,
                      });
                    } else {
                      say(
                        "Everything stays local on this device until you connect Enterprise Brain and confirm.",
                      );
                      onNavigate("gateway");
                    }
                  }}
                >
                  Send to department
                </button>
              ) : null}
            </div>

            {selectedEntityTags.length > 0 ? (
              <div className="cortex-entity-tags">
                {selectedEntityTags.map((tag) => (
                  <span key={tag} className="cortex-entity-tag">
                    {tag}
                  </span>
                ))}
              </div>
            ) : null}

            <div className="cortex-conn-header">
              <span>CONNECTIONS</span>
              <strong>{selectedNeighbors.length}</strong>
            </div>

            <div className="cortex-conn-list">
              {selectedNeighbors.length === 0 ? (
                <p className="cortex-conn-empty">
                  No direct connections yet. Add a [[wikilink]] or run Reflect.
                </p>
              ) : (
                selectedNeighbors.map(({ node, edgeKind, direction }) => (
                  <button
                    key={`${node.id}:${direction}`}
                    type="button"
                    className="cortex-conn-row"
                    onClick={() => setSelected(node)}
                  >
                    <span className="cortex-conn-copy">
                      <strong>{node.label}</strong>
                      <small>{describeLinkRelation(edgeKind, direction)}</small>
                    </span>
                    <ChevronRight size={14} className="cortex-chev" />
                  </button>
                ))
              )}
            </div>
          </aside>
        ) : null}
      </section>

      {pushModalNote && enterprise?.connected ? (
        <EnterprisePushModal
          noteId={pushModalNote.id}
          noteTitle={pushModalNote.title}
          noteBody={pushModalNote.body}
          enterprise={enterprise}
          onClose={() => setPushModalNote(null)}
          onPushed={() => onRefresh()}
          say={say}
        />
      ) : null}
    </div>
  );
}
