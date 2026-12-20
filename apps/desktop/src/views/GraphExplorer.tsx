import { Link2 } from "lucide-react";
import { useMemo, useState } from "react";
import { client, type GraphNode, type VaultOverview } from "../api/client";
import { ForceGraphCanvas } from "../components/ForceGraphCanvas";

interface GraphExplorerProps {
  overview: VaultOverview;
  onRefresh: () => void;
  onOpenNote: (noteId: string) => void;
  say: (msg: string) => void;
}

export function GraphExplorer({ overview, onRefresh, onOpenNote, say }: GraphExplorerProps) {
  const [kindFilter, setKindFilter] = useState<string>("all");
  const [search, setSearch] = useState("");
  const [selected, setSelected] = useState<GraphNode | null>(null);
  const [linking, setLinking] = useState<string | null>(null);

  const filtered = useMemo(() => {
    const nodes =
      kindFilter === "all"
        ? overview.graph.nodes
        : overview.graph.nodes.filter((n) => n.kind === kindFilter);
    const ids = new Set(nodes.map((n) => n.id));
    const edges = overview.graph.edges.filter((e) => ids.has(e.from) && ids.has(e.to));
    const q = search.trim().toLowerCase();
    const highlightIds = q
      ? nodes.filter((n) => n.label.toLowerCase().includes(q)).map((n) => n.id)
      : [];
    return { nodes, edges, highlightIds };
  }, [overview.graph, kindFilter, search]);

  const linkMention = async (sourceId: string, targetId: string, matched: string) => {
    const key = `${sourceId}:${targetId}`;
    setLinking(key);
    try {
      await client.linkMention(targetId, sourceId);
      say(`Converted "${matched}" into a canonical [[wikilink]] on disk.`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not link mention.");
    } finally {
      setLinking(null);
    }
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
      <div
        className="panel-card"
        style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", justifyContent: "space-between" }}
      >
        <div>
          <h1 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 21 }}>
            Second Brain Knowledge Graph
          </h1>
          <div style={{ fontSize: 12, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
            {filtered.nodes.length} nodes · {filtered.edges.length} edges · Rust force layout{" "}
            {overview.graph.layout_ms.toFixed(2)} ms
          </div>
        </div>
        <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
          <input
            type="search"
            className="input"
            style={{ width: 210 }}
            placeholder="Highlight node..."
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
          {["all", "note", "task", "orb", "skill"].map((k) => (
            <button
              key={k}
              type="button"
              className={`btn sm ${kindFilter === k ? "primary" : ""}`}
              onClick={() => setKindFilter(k)}
            >
              {k}
            </button>
          ))}
        </div>
      </div>

      <div style={{ display: "grid", gridTemplateColumns: "minmax(0, 1fr) 310px", gap: 14 }}>
        <ForceGraphCanvas
          nodes={filtered.nodes}
          edges={filtered.edges}
          highlightIds={filtered.highlightIds}
          tall
          onSelectNode={setSelected}
        />

        <aside className="panel-card" aria-label="Node inspector and unlinked bridges">
          {selected ? (
            <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
              <span className="chip pousse">{selected.kind}</span>
              <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 17 }}>
                {selected.label}
              </h2>
              <div style={{ fontSize: 12, color: "var(--ink-muted)" }}>{selected.meta}</div>
              {selected.path ? (
                <code style={{ fontSize: 11, color: "var(--ink-muted)" }}>{selected.path}</code>
              ) : null}
              <div style={{ fontSize: 12 }}>Connections: {selected.degree}</div>
              {selected.kind === "note" ? (
                <button
                  type="button"
                  className="btn primary sm"
                  onClick={() => onOpenNote(selected.id.replace(/^note:/, ""))}
                >
                  Open in Notes Studio
                </button>
              ) : null}
            </div>
          ) : (
            <div style={{ fontSize: 13, color: "var(--ink-muted)" }}>
              Click any node in the graph to inspect its metadata, file path, and connections.
            </div>
          )}

          <hr style={{ width: "100%", border: 0, borderTop: "1px solid var(--border)" }} />

          <div>
            <h3 style={{ margin: "0 0 8px", fontSize: 13.5 }}>
              Unlinked Mention Bridges ({overview.unlinked_mentions.length})
            </h3>
            {overview.unlinked_mentions.length === 0 ? (
              <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)" }}>
                Zero unlinked prose mentions remaining.
              </p>
            ) : (
              <ul className="item-list">
                {overview.unlinked_mentions.slice(0, 6).map((m) => {
                  const key = `${m.source_note_id}:${m.target_note_id}`;
                  return (
                    <li key={key} className="item-row" style={{ flexDirection: "column", gap: 6 }}>
                      <div style={{ fontSize: 12 }}>
                        <b>{m.source_title}</b> mentions <code>{m.matched_text}</code>
                      </div>
                      <button
                        type="button"
                        className="btn pousse sm"
                        disabled={linking === key}
                        onClick={() =>
                          void linkMention(m.source_note_id, m.target_note_id, m.matched_text)
                        }
                      >
                        <Link2 size={12} aria-hidden /> Link [[{m.target_title.slice(0, 22)}]]
                      </button>
                    </li>
                  );
                })}
              </ul>
            )}
          </div>
        </aside>
      </div>
    </div>
  );
}
