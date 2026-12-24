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
import { tabKeys } from "../tabs";
import {
  ConstellationCanvas,
  type ConstellationColorMode,
} from "../components/ConstellationCanvas";
import { SourceChip } from "../components/SourceChip";
import { here } from "../../place";
import type { BrainMotionMode } from "../places";
import { count, plain } from "../words";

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
  { id: "world", label: "Knowledge", color: "#E9EEEA" },
  { id: "experience", label: "Activity", color: "#7BB5C2" },
  { id: "observation", label: "Pattern", color: "#C7DF4E" },
  { id: "mental_model", label: "Summary", color: "#FF9A62" },
];

const EDGE_LAYERS = [
  { id: "causal", label: "Direct link", color: "#C7DF4E" },
  { id: "entity", label: "Same name", color: "#7BB5C2" },
  { id: "semantic", label: "Similar words", color: "#E9EEEA" },
  { id: "temporal", label: "Close in time", color: "#FF9A62" },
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
      say(ex instanceof Error ? ex.message : "Could not read the mind graph");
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
        `Updated: ${count(res.graph.observations.length, "pattern")} and ${count(res.graph.mentalModels.length, "summary", "summaries")}`,
      );
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not update the summaries");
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
            description: "Your own label group",
            kind: "multi-values",
            values,
          },
        ],
      };
      const res = await client.saveHindsightLabels(nextCfg);
      setPayload((prev) => (prev ? { ...prev, labels: res.labels } : prev));
      setNewLabelKey("");
      setNewLabelValues("");
      say(`Added the label group "${newLabelKey.trim()}"`);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save the labels");
    } finally {
      setSavingLabels(false);
    }
  };

  const linkMention = async (sourceId: string, targetId: string, matched: string) => {
    const key = `${sourceId}:${targetId}`;
    setLinking(key);
    try {
      await client.linkMention(targetId, sourceId);
      say(`Linked "${matched}"`);
      onRefresh();
      await loadHindsight();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not add the link");
    } finally {
      setLinking(null);
    }
  };

  return (
    <div className="lb-page" data-testid="lb-graph-view">
      <header className="view-header">
        <div>
          <h1>Mind graph</h1>
          <p className="view-header-sub">
            {payload
              ? `${count(payload.nodes.length, "item")} · ${count(payload.edges.length, "link")} · ${count(payload.stats.entityCount, "name")}${payload.stats.lockedNotesExcluded > 0 ? ` · ${count(payload.stats.lockedNotesExcluded, "locked note")} left out` : ""}`
              : loading
                ? "Reading your notes, meetings and tasks…"
                : "Nothing to show yet"}
          </p>
        </div>
        <div className="view-header-actions">
          <div className="seg-tabs" role="tablist" onKeyDown={tabKeys} aria-label="Mind graph views">
            <button
              type="button"
              role="tab"
              aria-selected={subTab === "constellation"}
              tabIndex={subTab === "constellation" ? 0 : -1}
              className={`seg-tab ${subTab === "constellation" ? "active" : ""}`}
              onClick={() => setSubTab("constellation")}
            >
              <Network size={13} /> Map
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={subTab === "entities"}
              tabIndex={subTab === "entities" ? 0 : -1}
              className={`seg-tab ${subTab === "entities" ? "active" : ""}`}
              onClick={() => setSubTab("entities")}
            >
              <Users size={13} /> Names and labels ({payload?.stats.entityCount ?? 0})
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={subTab === "reflect"}
              tabIndex={subTab === "reflect" ? 0 : -1}
              className={`seg-tab ${subTab === "reflect" ? "active" : ""}`}
              onClick={() => setSubTab("reflect")}
            >
              <Brain size={13} /> Summaries ({payload?.mentalModels.length ?? 0})
            </button>
          </div>
          <button
            type="button"
            className="btn pousse sm"
            disabled={reflecting}
            onClick={() => void runReflect()}
            data-testid="lb-hindsight-reflect-btn"
          >
            <Sparkles size={13} /> {reflecting ? "Updating…" : "Update summaries"}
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
              <div className="hs-pill-bar" role="group" aria-label="Item type filter">
                <span style={{ fontSize: 11, fontWeight: 600, color: "var(--ink-muted)", textTransform: "uppercase", marginRight: 2 }}>
                  Type
                </span>
                {FACT_LAYERS.map((fl) => (
                  <button
                    key={fl.id}
                    type="button"
                    className={`hs-fact-pill ${activeFacts.includes(fl.id) ? "active" : ""}`}
                    aria-pressed={activeFacts.includes(fl.id)}
                    onClick={() => toggleFact(fl.id)}
                  >
                    <span className="hs-dot" style={{ background: fl.color }} />
                    {fl.label}
                  </button>
                ))}
              </div>

              <div className="hs-pill-bar" role="group" aria-label="Link type filter">
                <span style={{ fontSize: 11, fontWeight: 600, color: "var(--ink-muted)", textTransform: "uppercase", marginRight: 2 }}>
                  Links
                </span>
                {EDGE_LAYERS.map((el) => (
                  <button
                    key={el.id}
                    type="button"
                    className={`hs-fact-pill ${activeEdges.includes(el.id) ? "active" : ""}`}
                    aria-pressed={activeEdges.includes(el.id)}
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
                placeholder="Highlight a word or name…"
                aria-label="Highlight a word or name"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
              <select
                className="select"
                style={{ width: "auto", minWidth: 190, flex: "0 0 auto", height: 32, padding: "4px 10px", fontSize: 12.5, lineHeight: 1.3 }}
                aria-label="Color the map by"
                value={colorMode}
                onChange={(e) => setColorMode(e.target.value as ConstellationColorMode)}
              >
                <option value="fact_type">Color: type</option>
                <option value="connectivity">Color: number of links</option>
                <option value="recency">Color: how recent</option>
              </select>
              <label style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 12.5, color: "var(--ink-secondary)", cursor: "pointer", whiteSpace: "nowrap" }}>
                <input
                  type="checkbox"
                  checked={showHulls}
                  onChange={(e) => setShowHulls(e.target.checked)}
                />
                Outline groups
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

            <aside className="panel-card" aria-label="Selected item and missing links">
              {selectedNode ? (
                <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                  <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                    <span className="chip pousse">{plain(selectedNode.factType)}</span>
                    <span className="chip">{plain(selectedNode.sourceKind)}</span>
                  </div>
                  <h2 className="panel-title">{selectedNode.label}</h2>
                  <div style={{ fontSize: 12.5, color: "var(--ink-secondary)", lineHeight: 1.5 }}>
                    {selectedNode.snippet}
                  </div>
                  <div style={{ fontSize: 11.5, fontFamily: "var(--font-mono)", color: "var(--ink-muted)" }}>
                    Group: {selectedNode.clusterLabel} · {count(selectedNode.degree, "link")}
                    {selectedNode.proofCount > 1 ? ` · based on ${selectedNode.proofCount} items` : ""}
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
                  {selectedNode.sourceKind === "record" ? (
                    <button
                      type="button"
                      className="btn primary sm"
                      onClick={() => { window.location.hash = `brain/records/${selectedNode.sourceId}`; }}
                    >
                      <Users size={12} /> Open its page
                    </button>
                  ) : null}
                  {selectedNode.sourceKind === "note" ? (
                    <button
                      type="button"
                      className="btn primary sm"
                      onClick={() => onOpenNote(selectedNode.sourceId)}
                    >
                      <FileText size={12} /> Open note
                    </button>
                  ) : null}
                </div>
              ) : (
                <div style={{ fontSize: 12.5, color: "var(--ink-muted)" }}>
                  Click a dot on the map to see what it is and where it comes from.
                </div>
              )}

              <hr style={{ width: "100%", border: 0, borderTop: "1px solid var(--border)", margin: "2px 0" }} />

              <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                <h3 style={{ margin: 0, fontSize: 13.5, fontWeight: 600 }}>
                  Mentions without a link ({overview.unlinked_mentions.length})
                </h3>
                {overview.unlinked_mentions.length === 0 ? (
                  <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)" }}>
                    Every mention is already a link.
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
                            title={`Turn this mention into a link to ${m.target_title}`}
                            onClick={() =>
                              void linkMention(m.source_note_id, m.target_note_id, m.matched_text)
                            }
                          >
                            <Link2 size={12} aria-hidden style={{ flexShrink: 0 }} />
                            <span style={{ overflow: "hidden", textOverflow: "ellipsis" }}>
                              Link to {m.target_title}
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
              <h2 className="panel-title">Names</h2>
              <span className="chip pousse">{filteredEntities.length}</span>
            </div>
            <div style={{ display: "flex", gap: 5, flexWrap: "wrap" }}>
              {entityTypes.map((et) => (
                <button
                  key={et}
                  type="button"
                  className={`chip clickable ${entityTypeFilter === et ? "pousse" : ""}`}
                  aria-pressed={entityTypeFilter === et}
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
                        {ent.entityType} · seen with {count(ent.coOccurring.length, "other name")}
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
                        Named in {count(selectedEntity.mentionCount, "item")} · {selectedEntity.firstSeen.slice(0, 10)} to{" "}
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
                    <span style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>Often with:</span>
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
                  <Clock size={13} /> Where it comes up, newest first
                </h3>
                <ul className="item-list">
                  {selectedEntity.memories.map((m) => (
                    <li key={`${m.sourceKind}:${m.sourceId}`} className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 5 }}>
                      <div className="wrap-narrow" style={{ display: "flex", justifyContent: "space-between", width: "100%", gap: 8 }}>
                        <strong style={{ fontSize: 13 }}>{m.title}</strong>
                        <div style={{ display: "flex", gap: 5 }}>
                          <span className="chip">{plain(m.factType)}</span>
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

            {/* Label groups */}
            <section className="panel-card">
              <div className="panel-head">
                <h2 className="panel-title">
                  <Tag size={15} /> Labels
                </h2>
                <span className="chip">{count(payload.labels.attributes.length, "label group")}</span>
              </div>
              <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(min(220px, 100%), 1fr))", gap: 10 }}>
                {payload.labels.attributes.map((grp) => (
                  <div key={grp.key} className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 6 }}>
                    <strong style={{ fontSize: 12.5, fontFamily: "var(--font-mono)" }}>{plain(grp.key)}</strong>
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
                  <span className="field-label">New group name</span>
                  <input
                    type="text"
                    className="input"
                    placeholder="e.g. stage"
                    value={newLabelKey}
                    onChange={(e) => setNewLabelKey(e.target.value)}
                  />
                </label>
                <label className="field">
                  <span className="field-label">Labels, separated by commas</span>
                  <input
                    type="text"
                    className="input"
                    placeholder="draft, in review, approved"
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
                  <Plus size={13} /> Add label group
                </button>
              </div>
            </section>
          </div>
        </div>
      ) : null}

      {/* TAB 3: SUMMARIES AND PATTERNS */}
      {subTab === "reflect" && payload ? (
        <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
          <section className="panel-card">
            <div className="panel-head">
              <div>
                <h2 className="panel-title">
                  <Brain size={15} /> Summaries ({payload.mentalModels.length})
                </h2>
                <p style={{ margin: "4px 0 0", fontSize: 12, color: "var(--ink-muted)" }}>
                  One summary for each name that comes up often: how often, what it appears with and open
                  risks from meetings. No AI model writes them.
                </p>
              </div>
              <span className="chip">
                {payload.stats.lastReflectedAt
                  ? `Updated ${payload.stats.lastReflectedAt.slice(0, 16).replace("T", " ")}`
                  : `Made on ${here()}`}
              </span>
            </div>

            <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(min(320px, 100%), 1fr))", gap: 12 }}>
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
                  <div className="wrap-narrow" style={{ display: "flex", justifyContent: "space-between", width: "100%", gap: 8 }}>
                    <span className="chip pousse">{mm.domain}</span>
                    {mm.status === "attention" ? <span className="chip eclaircie">Open risk</span> : null}
                  </div>
                  <strong style={{ fontSize: 14.5, maxWidth: "100%", overflowWrap: "anywhere" }}>{mm.name}</strong>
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
                <Layers size={15} /> Patterns ({payload.observations.length})
              </h2>
              <span className="chip">Names and risks that come up in several places</span>
            </div>
            <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(min(300px, 100%), 1fr))", gap: 10 }}>
              {payload.observations.map((obs) => (
                <article key={obs.id} className="item-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 6, padding: 12 }}>
                  <div className="wrap-narrow" style={{ display: "flex", justifyContent: "space-between", width: "100%", gap: 8 }}>
                    <strong style={{ fontSize: 13.5 }}>{obs.title}</strong>
                    <span className="chip pousse">{count(obs.proofCount, "item")}</span>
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
