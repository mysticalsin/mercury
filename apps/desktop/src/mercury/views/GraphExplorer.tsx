import {
  AlertTriangle,
  Brain,
  Clock,
  FileText,
  Layers,
  Link2,
  Network,
  Plus,
  Sparkles,
  Tag,
  Users,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import {
  client,
  type HindsightEntity,
  type HindsightGraphNode,
  type HindsightGraphPayload,
  type OntologyLabelsConfig,
  type VaultOverview,
} from "../api/client";
import {
  ConstellationCanvas,
  type ConstellationColorMode,
} from "../components/ConstellationCanvas";
import { SourceChip } from "../components/SourceChip";
import type { BrainMotionMode } from "../places";

interface GraphExplorerProps {
  overview: VaultOverview;
  motionMode?: BrainMotionMode;
  onRefresh: () => void;
  onOpenNote: (noteId: string) => void;
  go: (route: string) => void;
  say: (msg: string) => void;
}

type GraphTab = "constellation" | "entities" | "reflect";

const FACT_LAYERS = [
  { id: "world", label: "World", color: "#E9EEEA" },
  { id: "experience", label: "Experience", color: "#7BB5C2" },
  { id: "observation", label: "Observation", color: "#C7DF4E" },
  { id: "mental_model", label: "Mental Model", color: "#FF9A62" },
];

const EDGE_LAYERS = [
  { id: "causal", label: "Causal", color: "#C7DF4E" },
  { id: "entity", label: "Entity", color: "#7BB5C2" },
  { id: "semantic", label: "Semantic", color: "#E9EEEA" },
  { id: "temporal", label: "Temporal", color: "#FF9A62" },
];

export function GraphExplorer({
  overview,
  motionMode = "balanced",
  onRefresh,
  onOpenNote,
  go,
  say,
}: GraphExplorerProps) {
  const [subTab, setSubTab] = useState<GraphTab>("constellation");
  const [payload, setPayload] = useState<HindsightGraphPayload | null>(null);
  const [loading, setLoading] = useState(true);
  const [reflecting, setReflecting] = useState(false);

  // Constellation controls
  const [activeFacts, setActiveFacts] = useState<string[]>([
    "world",
    "experience",
    "observation",
    "mental_model",
  ]);
  const [activeEdges, setActiveEdges] = useState<string[]>([
    "causal",
    "entity",
    "semantic",
    "temporal",
  ]);
  const [colorMode, setColorMode] = useState<ConstellationColorMode>("fact_type");
  const [showHulls, setShowHulls] = useState(true);
  const [search, setSearch] = useState("");
  const [selectedNode, setSelectedNode] = useState<HindsightGraphNode | null>(null);
  const [linking, setLinking] = useState<string | null>(null);

  // Entities & Ontology Vocabulary controls
  const [entityTypeFilter, setEntityTypeFilter] = useState("all");
  const [selectedEntity, setSelectedEntity] = useState<HindsightEntity | null>(null);
  const [newLabelKey, setNewLabelKey] = useState("");
  const [newLabelValues, setNewLabelValues] = useState("");
  const [savingLabels, setSavingLabels] = useState(false);

  const loadHindsight = async () => {
    setLoading(true);
    try {
      const data = await client.hindsightGraph();
      setPayload(data);
      if (data.entities.length > 0 && !selectedEntity) {
        setSelectedEntity(data.entities[0]);
      }
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not read the knowledge graph");
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void loadHindsight();
  }, [overview.notes.length, overview.meetings.length, overview.tasks.length]);

  const entityNamed = (name: string) =>
    payload?.entities.find((entity) => entity.canonicalName.toLowerCase() === name.toLowerCase());

  const toggleFact = (id: string) => {
    setActiveFacts((prev) =>
      prev.includes(id) ? (prev.length > 1 ? prev.filter((x) => x !== id) : prev) : [...prev, id],
    );
  };

  const toggleEdge = (id: string) => {
    setActiveEdges((prev) =>
      prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id],
    );
  };

  const filteredConstellation = useMemo(() => {
    if (!payload) return { nodes: [], edges: [], highlightIds: [] as string[] };
    const nodes = payload.nodes.filter((n) => activeFacts.includes(n.factType));
    const nodeIds = new Set(nodes.map((n) => n.id));
    const edges = payload.edges.filter(
      (e) => activeEdges.includes(e.linkType) && nodeIds.has(e.from) && nodeIds.has(e.to),
    );
    const q = search.trim().toLowerCase();
    const highlightIds = q
      ? nodes
          .filter(
            (n) =>
              n.label.toLowerCase().includes(q) ||
              n.snippet.toLowerCase().includes(q) ||
              n.entities.some((e) => e.toLowerCase().includes(q)),
          )
          .map((n) => n.id)
      : [];
    return { nodes, edges, highlightIds };
  }, [payload, activeFacts, activeEdges, search]);

  const filteredEntities = useMemo(() => {
    const list = payload?.entities ?? [];
    if (entityTypeFilter === "all") return list;
    return list.filter((e) => e.entityType.toLowerCase() === entityTypeFilter.toLowerCase());
  }, [payload?.entities, entityTypeFilter]);

  const entityTypes = useMemo(() => {
    const set = new Set((payload?.entities ?? []).map((e) => e.entityType));
    return ["all", ...Array.from(set)];
  }, [payload?.entities]);

  const runReflect = async () => {
    if (reflecting) return;
    setReflecting(true);
    try {
      const res = await client.hindsightReflect();
      setPayload(res.graph);
      say(
        `Hindsight Reflect synthesized ${res.graph.observations.length} observations & ${res.graph.mentalModels.length} mental models locally`,
      );
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Hindsight Reflect failed");
    } finally {
      setReflecting(false);
    }
  };

  const addOntologyGroup = async () => {
    if (!payload || !newLabelKey.trim() || !newLabelValues.trim() || savingLabels) return;
    setSavingLabels(true);
    try {
      const values = newLabelValues
        .split(",")
        .map((v) => v.trim())
        .filter(Boolean)
        .map((v) => ({ value: v, description: "" }));
      const nextCfg: OntologyLabelsConfig = {
        ...payload.labels,
        attributes: [
          ...payload.labels.attributes,
          {
            key: newLabelKey.trim(),
            description: "Custom controlled ontology dimension",
            kind: "multi-values",
            values,
          },
        ],
      };
      const res = await client.saveHindsightLabels(nextCfg);
      setPayload((prev) => (prev ? { ...prev, labels: res.labels } : prev));
      setNewLabelKey("");
      setNewLabelValues("");
      say(`Added ontology label group "${newLabelKey.trim()}"`);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save ontology labels");
    } finally {
      setSavingLabels(false);
    }
  };

  const linkMention = async (sourceId: string, targetId: string, matched: string) => {
    const key = `${sourceId}:${targetId}`;
    setLinking(key);
    try {
      await client.linkMention(targetId, sourceId);
      say(`Converted "${matched}" into a canonical [[wikilink]] on disk`);
      onRefresh();
      await loadHindsight();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not link mention");
    } finally {
      setLinking(null);
    }
  };

  return (
    <div className="lb-page" data-testid="lb-graph-view">
      <header className="view-header">
        <div>
          <h1>Hindsight Knowledge Graph</h1>
          <p className="view-header-sub" style={{ fontFamily: "var(--font-mono)", fontSize: 12 }}>
            {payload
              ? `${payload.nodes.length} memory nodes · ${payload.edges.length} typed edges · ${payload.stats.entityCount} ontology entities · ${payload.stats.layoutMs.toFixed(1)} ms${payload.stats.lockedNotesExcluded > 0 ? ` · ${payload.stats.lockedNotesExcluded} locked excluded` : ""}`
              : loading
                ? "Building Hindsight cognitive ontology in Rust…"
                : "Ready"}
          </p>
        </div>
        <div className="view-header-actions">
          <div className="seg-tabs" role="tablist" aria-label="Knowledge graph views">
            <button
              type="button"
              role="tab"
              aria-selected={subTab === "constellation"}
              className={`seg-tab ${subTab === "constellation" ? "active" : ""}`}
              onClick={() => setSubTab("constellation")}
            >
              <Network size={13} /> Constellation
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={subTab === "entities"}
              className={`seg-tab ${subTab === "entities" ? "active" : ""}`}
              onClick={() => setSubTab("entities")}
            >
              <Users size={13} /> Entities &amp; Ontology ({payload?.stats.entityCount ?? 0})
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={subTab === "reflect"}
              className={`seg-tab ${subTab === "reflect" ? "active" : ""}`}
              onClick={() => setSubTab("reflect")}
            >
              <Brain size={13} /> Reflect &amp; Models ({payload?.mentalModels.length ?? 0})
            </button>
          </div>
          <button
            type="button"
            className="btn pousse sm"
            disabled={reflecting}
            onClick={() => void runReflect()}
            data-testid="lb-hindsight-reflect-btn"
          >
            <Sparkles size={13} /> {reflecting ? "Reflecting…" : "Run Reflect"}
          </button>
        </div>
      </header>

      {/* TAB 1: HINDSIGHT CONSTELLATION */}
      {subTab === "constellation" ? (
        <>
          <div
            className="panel-card"
            style={{ padding: "12px 14px", display: "flex", flexDirection: "column", gap: 10 }}
          >
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", flexWrap: "wrap", gap: 10 }}>
              <div className="hs-pill-bar" aria-label="Memory network filter">
                <span style={{ fontSize: 11, fontWeight: 600, color: "var(--ink-muted)", textTransform: "uppercase", marginRight: 2 }}>
                  Memory
                </span>
                {FACT_LAYERS.map((fl) => (
                  <button
                    key={fl.id}
                    type="button"
                    className={`hs-fact-pill ${activeFacts.includes(fl.id) ? "active" : ""}`}
                    onClick={() => toggleFact(fl.id)}
                  >
                    <span className="hs-dot" style={{ background: fl.color }} />
                    {fl.label}
                  </button>
                ))}
              </div>

              <div className="hs-pill-bar" aria-label="Link type filter">
                <span style={{ fontSize: 11, fontWeight: 600, color: "var(--ink-muted)", textTransform: "uppercase", marginRight: 2 }}>
                  Links
                </span>
                {EDGE_LAYERS.map((el) => (
                  <button
                    key={el.id}
                    type="button"
                    className={`hs-fact-pill ${activeEdges.includes(el.id) ? "active" : ""}`}
                    onClick={() => toggleEdge(el.id)}
                  >
                    <span className="hs-dot" style={{ background: el.color }} />
                    {el.label}
                  </button>
                ))}
              </div>
            </div>

            <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap", paddingTop: 6, borderTop: "1px solid var(--border)" }}>
              <input
                type="search"
                className="input"
                style={{ width: 240, flex: "0 1 240px", height: 32, padding: "4px 10px", fontSize: 12.5, lineHeight: 1.3 }}
                placeholder="Highlight node or entity…"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
              <select
                className="select"
                style={{ width: "auto", minWidth: 190, flex: "0 0 auto", height: 32, padding: "4px 10px", fontSize: 12.5, lineHeight: 1.3 }}
                aria-label="Color constellation by"
                value={colorMode}
                onChange={(e) => setColorMode(e.target.value as ConstellationColorMode)}
              >
                <option value="fact_type">Color: Memory Type</option>
                <option value="connectivity">Heat: Connectivity</option>
                <option value="recency">Heat: Recency</option>
              </select>
              <label style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 12.5, color: "var(--ink-secondary)", cursor: "pointer", whiteSpace: "nowrap" }}>
                <input
                  type="checkbox"
                  checked={showHulls}
                  onChange={(e) => setShowHulls(e.target.checked)}
                />
                Cluster Hulls
              </label>
            </div>
          </div>

          <div className="split" style={{ gridTemplateColumns: "minmax(0, 1fr) 330px" }}>
            <ConstellationCanvas
              nodes={filteredConstellation.nodes}
              edges={filteredConstellation.edges}
              highlightIds={filteredConstellation.highlightIds}
              selectedId={selectedNode?.id ?? null}
              colorMode={colorMode}
              showHulls={showHulls}
              motionMode={motionMode}
              onSelectNode={setSelectedNode}
            />

            <aside className="panel-card" aria-label="Ontology node inspector and unlinked bridges">
              {selectedNode ? (
                <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                  <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                    <span className="chip pousse">{selectedNode.factType.replace("_", " ")}</span>
                    <span className="chip">{selectedNode.sourceKind}</span>
                    <span className="chip">{Math.round(selectedNode.confidence * 100)}% conf</span>
                  </div>
                  <h2 className="panel-title">{selectedNode.label}</h2>
                  <div style={{ fontSize: 12.5, color: "var(--ink-secondary)", lineHeight: 1.5 }}>
                    {selectedNode.snippet}
                  </div>
                  <div style={{ fontSize: 11.5, fontFamily: "var(--font-mono)", color: "var(--ink-muted)" }}>
                    Cluster: {selectedNode.clusterLabel} · Proof: {selectedNode.proofCount} · Links:{" "}
                    {selectedNode.degree}
                  </div>
                  {selectedNode.entities.length > 0 ? (
                    <div style={{ display: "flex", gap: 4, flexWrap: "wrap" }}>
                      {selectedNode.entities.map((ent) => {
                        const found = entityNamed(ent);
                        return found ? (
                          <button
                            key={ent}
                            type="button"
                            className="chip clickable"
                            onClick={() => {
                              setSelectedEntity(found);
                              setSubTab("entities");
                            }}
                          >
                            {ent}
                          </button>
                        ) : (
                          <span key={ent} className="chip">{ent}</span>
                        );
                      })}
                    </div>
                  ) : null}
                  {selectedNode.sourceKind === "note" ? (
                    <button
                      type="button"
                      className="btn primary sm"
                      onClick={() => onOpenNote(selectedNode.sourceId)}
                    >
                      <FileText size={12} /> Open in Notes Studio
                    </button>
                  ) : null}
                </div>
              ) : (
                <div style={{ fontSize: 12.5, color: "var(--ink-muted)" }}>
                  Click any node in the Hindsight Constellation to inspect its cognitive layer,
                  confidence, ontology entities, and provenance.
                </div>
              )}

              <hr style={{ width: "100%", border: 0, borderTop: "1px solid var(--border)", margin: "2px 0" }} />

              <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                <h3 style={{ margin: 0, fontSize: 13.5, fontWeight: 600 }}>
                  Unlinked Mention Bridges ({overview.unlinked_mentions.length})
                </h3>
                {overview.unlinked_mentions.length === 0 ? (
                  <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)" }}>
                    Zero unlinked prose mentions remaining.
                  </p>
                ) : (
                  <ul className="item-list">
                    {overview.unlinked_mentions.slice(0, 5).map((m) => {
                      const key = `${m.source_note_id}:${m.target_note_id}`;
                      return (
                        <li key={key} className="item-row" style={{ flexDirection: "column", gap: 7 }}>
                          <div style={{ fontSize: 12, lineHeight: 1.4 }}>
                            <strong>{m.source_title}</strong> mentions <code>{m.matched_text}</code>
                          </div>
                          <button
                            type="button"
                            className="btn pousse sm ellipsis-btn"
                            disabled={linking === key}
                            title={`Convert to [[${m.target_title}]]`}
                            onClick={() =>
                              void linkMention(m.source_note_id, m.target_note_id, m.matched_text)
                            }
                          >
                            <Link2 size={12} aria-hidden style={{ flexShrink: 0 }} />
                            <span style={{ overflow: "hidden", textOverflow: "ellipsis" }}>
                              Link [[{m.target_title}]]
                            </span>
                          </button>
                        </li>
                      );
                    })}
                  </ul>
                )}
              </div>
            </aside>
          </div>
        </>
      ) : null}

      {/* TAB 2: ENTITIES & CONTROLLED ONTOLOGY VOCABULARY */}
      {subTab === "entities" && payload ? (
        <div className="split" style={{ gridTemplateColumns: "340px minmax(0, 1fr)" }}>
          <section className="panel-card">
            <div className="panel-head">
              <h2 className="panel-title">Canonical Entities</h2>
              <span className="chip pousse">{filteredEntities.length}</span>
            </div>
            <div style={{ display: "flex", gap: 5, flexWrap: "wrap" }}>
              {entityTypes.map((et) => (
                <button
                  key={et}
                  type="button"
                  className={`chip clickable ${entityTypeFilter === et ? "pousse" : ""}`}
                  onClick={() => setEntityTypeFilter(et)}
                >
                  {et === "all" ? "All" : et}
                </button>
              ))}
            </div>
            <ul className="item-list" style={{ maxHeight: 480, overflowY: "auto" }}>
              {filteredEntities.map((ent) => (
                <li key={ent.id}>
                  <button
                    type="button"
                    className="item-row"
                    style={{
                      width: "100%",
                      textAlign: "left",
                      cursor: "pointer",
                      borderColor: selectedEntity?.id === ent.id ? "var(--pousse-border)" : undefined,
                      background: selectedEntity?.id === ent.id ? "var(--pousse-soft)" : undefined,
                    }}
                    onClick={() => setSelectedEntity(ent)}
                  >
                    <div style={{ minWidth: 0 }}>
                      <strong style={{ fontSize: 13 }}>{ent.canonicalName}</strong>
                      <div style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>
                        {ent.entityType} · {ent.coOccurring.length} co-occurring
                      </div>
                    </div>
                    <span className="chip">{ent.mentionCount}×</span>
                  </button>
                </li>
              ))}
            </ul>
          </section>

          <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
            {selectedEntity ? (
              <section className="panel-card">
                <div className="panel-head">
                  <div>
                    <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                      <span className="chip pousse">{selectedEntity.entityType}</span>
                      <span style={{ fontSize: 11.5, fontFamily: "var(--font-mono)", color: "var(--ink-muted)" }}>
                        {selectedEntity.mentionCount} memories · seen {selectedEntity.firstSeen.slice(0, 10)} →{" "}
                        {selectedEntity.lastSeen.slice(0, 10)}
                      </span>
                    </div>
                    <h2 className="panel-title" style={{ fontSize: 20, marginTop: 6 }}>
                      {selectedEntity.canonicalName}
                    </h2>
                  </div>
                </div>

                {selectedEntity.coOccurring.length > 0 ? (
                  <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                    <span style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>Co-occurs with:</span>
                    {selectedEntity.coOccurring.map((co) => {
                      const found = entityNamed(co);
                      return found ? (
                        <button key={co} type="button" className="chip clickable" onClick={() => setSelectedEntity(found)}>
                          {co}
                        </button>
                      ) : (
                        <span key={co} className="chip">{co}</span>
                      );
                    })}
                  </div>
                ) : null}

                <h3 style={{ margin: "4px 0 0", fontSize: 13, fontWeight: 600, display: "inline-flex", alignItems: "center", gap: 6 }}>
                  <Clock size={13} /> Reverse Chronological Memory Timeline
                </h3>
                <ul className="item-list">
                  {selectedEntity.memories.map((m) => (
                    <li key={`${m.sourceKind}:${m.sourceId}`} className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 5 }}>
                      <div style={{ display: "flex", justifyContent: "space-between", width: "100%", gap: 8 }}>
                        <strong style={{ fontSize: 13 }}>{m.title}</strong>
                        <div style={{ display: "flex", gap: 5 }}>
                          <span className="chip">{m.factType}</span>
                          <span className="chip">{m.occurredAt.slice(0, 10)}</span>
                        </div>
                      </div>
                      <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>{m.excerpt}</span>
                      {m.sourceKind === "note" ? (
                        <button
                          type="button"
                          className="btn ghost sm"
                          onClick={() => onOpenNote(m.sourceId)}
                        >
                          Open note
                        </button>
                      ) : null}
                    </li>
                  ))}
                </ul>
              </section>
            ) : null}

            {/* Controlled Ontology Vocabulary (Hindsight entity_labels.py) */}
            <section className="panel-card">
              <div className="panel-head">
                <h2 className="panel-title">
                  <Tag size={15} /> Controlled Ontology Vocabulary
                </h2>
                <span className="chip">{payload.labels.attributes.length} dimensions</span>
              </div>
              <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(220px, 1fr))", gap: 10 }}>
                {payload.labels.attributes.map((grp) => (
                  <div key={grp.key} className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 6 }}>
                    <strong style={{ fontSize: 12.5, fontFamily: "var(--font-mono)" }}>{grp.key}</strong>
                    <div style={{ display: "flex", gap: 4, flexWrap: "wrap" }}>
                      {grp.values.map((v) => (
                        <span key={v.value} className="chip">{v.value}</span>
                      ))}
                    </div>
                  </div>
                ))}
              </div>
              <div className="fields">
                <label className="field">
                  <span className="field-label">New dimension key</span>
                  <input
                    type="text"
                    className="input"
                    placeholder="e.g. stage"
                    value={newLabelKey}
                    onChange={(e) => setNewLabelKey(e.target.value)}
                  />
                </label>
                <label className="field">
                  <span className="field-label">Allowed values (comma separated)</span>
                  <input
                    type="text"
                    className="input"
                    placeholder="discovery, redline, board_approved"
                    value={newLabelValues}
                    onChange={(e) => setNewLabelValues(e.target.value)}
                  />
                </label>
                <button
                  type="button"
                  className="btn pousse sm"
                  disabled={savingLabels || !newLabelKey.trim() || !newLabelValues.trim()}
                  onClick={() => void addOntologyGroup()}
                >
                  <Plus size={13} /> Add Dimension
                </button>
              </div>
            </section>
          </div>
        </div>
      ) : null}

      {/* TAB 3: CARA REFLECT — OBSERVATIONS & MENTAL MODELS */}
      {subTab === "reflect" && payload ? (
        <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
          <section className="panel-card">
            <div className="panel-head">
              <div>
                <h2 className="panel-title">
                  <Brain size={15} /> Living Mental Models ({payload.mentalModels.length})
                </h2>
                <p style={{ margin: "4px 0 0", fontSize: 12, color: "var(--ink-muted)" }}>
                  Consolidated beliefs synthesized from World Facts &amp; Experiences with evidence
                  provenance and contradiction checks.
                  {payload.stats.lastReflectedAt
                    ? ` Last reflected ${payload.stats.lastReflectedAt.slice(0, 16).replace("T", " ")}.`
                    : ""}
                </p>
              </div>
              <span className="chip">
                {payload.stats.lastReflectedAt
                  ? `Reflected ${payload.stats.lastReflectedAt.slice(0, 16).replace("T", " ")}`
                  : "On-device CARA synthesis"}
              </span>
            </div>

            <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(320px, 1fr))", gap: 12 }}>
              {payload.mentalModels.map((mm) => (
                <article
                  key={mm.id}
                  className="item-row"
                  style={{
                    flexDirection: "column",
                    alignItems: "flex-start",
                    gap: 8,
                    padding: 14,
                    minWidth: 0,
                    overflow: "hidden",
                  }}
                >
                  <div style={{ display: "flex", justifyContent: "space-between", width: "100%", gap: 8 }}>
                    <span className="chip pousse">{mm.domain}</span>
                    <span className={`chip ${mm.status === "attention" ? "eclaircie" : ""}`}>
                      {Math.round(mm.confidence * 100)}% confidence
                    </span>
                  </div>
                  <strong style={{ fontSize: 14.5, maxWidth: "100%", overflowWrap: "anywhere" }}>{mm.name}</strong>
                  <div className="hs-confidence-bar">
                    <div style={{ width: `${Math.round(mm.confidence * 100)}%` }} />
                  </div>
                  <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-secondary)", lineHeight: 1.5 }}>
                    {mm.summary}
                  </p>
                  {mm.contradictions.length > 0 ? (
                    <div style={{ display: "flex", flexDirection: "column", gap: 4, width: "100%" }}>
                      {mm.contradictions.map((c, idx) => (
                        <span key={idx} className="chip eclaircie" style={{ whiteSpace: "normal", maxWidth: "100%" }}>
                          <AlertTriangle size={11} style={{ flexShrink: 0 }} /> {c}
                        </span>
                      ))}
                    </div>
                  ) : null}
                  <div style={{ display: "flex", gap: 5, flexWrap: "wrap", width: "100%", minWidth: 0 }}>
                    {mm.basedOn.slice(0, 3).map((ev) => (
                      <SourceChip
                        key={`${ev.sourceKind}:${ev.sourceId}`}
                        kind={ev.sourceKind}
                        id={ev.sourceId}
                        go={go}
                        title={ev.title}
                        style={{
                          maxWidth: "100%",
                          overflow: "hidden",
                          textOverflow: "ellipsis",
                          whiteSpace: "nowrap",
                          display: "inline-block",
                        }}
                      >
                        {ev.title}
                      </SourceChip>
                    ))}
                  </div>
                </article>
              ))}
            </div>
          </section>

          <section className="panel-card">
            <div className="panel-head">
              <h2 className="panel-title">
                <Layers size={15} /> Synthesized Observations ({payload.observations.length})
              </h2>
              <span className="chip">Proof-backed cross-memory patterns</span>
            </div>
            <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(300px, 1fr))", gap: 10 }}>
              {payload.observations.map((obs) => (
                <article key={obs.id} className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 6, padding: 12 }}>
                  <div style={{ display: "flex", justifyContent: "space-between", width: "100%", gap: 8 }}>
                    <strong style={{ fontSize: 13.5 }}>{obs.title}</strong>
                    <span className="chip pousse">{obs.proofCount} proofs</span>
                  </div>
                  <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)", lineHeight: 1.45 }}>
                    {obs.text}
                  </p>
                </article>
              ))}
            </div>
          </section>
        </div>
      ) : null}
    </div>
  );
}
