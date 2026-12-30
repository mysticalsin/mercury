import { FileText, Search, SlidersHorizontal } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { useKept } from "../kept";
import { client, type SearchHit, type VaultOverview } from "../api/client";
import { RecallControls, matchesRecall } from "./RecallFilters";
import type { RecallFilters } from "../api/client";
import { sourceRoute } from "../places";

interface RecallViewProps {
  overview: VaultOverview;
  onOpenNote: (noteId: string) => void;
  onAskMind: (prompt: string) => void;
  go?: (route: string) => void;
}

export function RecallView({ overview, onOpenNote, onAskMind, go }: RecallViewProps) {
  const [query, setQuery] = useKept("recall.query");
  const [filters, setFilters] = useState<RecallFilters>({});
  const [message, say] = useState("");
  const [saving, setSaving] = useState(false);
  async function saveBrief() {
    const prompt = query.trim();
    setSaving(true);
    try {
      await client.saveView(prompt.slice(0, 90), prompt, "brief", filters);
      say("Saved under Briefs in Ask.");
    } catch (error) {
      say(error instanceof Error ? error.message : "Could not save the brief.");
    } finally {
      setSaving(false);
    }
  }
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [elapsedMs, setElapsedMs] = useState<number | null>(null);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [showAll, setShowAll] = useState(false);
  const [keywordWeight, setKeywordWeight] = useState(55);
  const [recencyWeight, setRecencyWeight] = useState(25);
  const [linkWeight, setLinkWeight] = useState(20);

  useEffect(() => {
    say("");
    setShowAll(false);
    const q = query.trim();
    if (!q) {
      setHits([]);
      setElapsedMs(null);
      setSearchError(null);
      return;
    }
    let alive = true;
    const t = window.setTimeout(async () => {
      try {
        const res = await client.search(q, filters);
        if (!alive) return;
        setHits(res.results);
        setElapsedMs(typeof res.elapsedMs === "number" ? res.elapsedMs : null);
        setSearchError(null);
      } catch (ex) {
        if (alive) {
          setHits([]);
          setSearchError(ex instanceof Error && ex.message ? ex.message : "Could not search Recall.");
        }
      }
    }, 90);
    return () => {
      alive = false;
      window.clearTimeout(t);
    };
  }, [query, filters, overview.notes]);

  const noteById = useMemo(
    () => new Map(overview.notes.map((n) => [n.id, n])),
    [overview.notes],
  );

  // Re-rank live vault hits deterministically by the user's Recall weight sliders (ACCEPTANCE J09)
  const ranked = useMemo(() => {
    const total = Math.max(1, keywordWeight + recencyWeight + linkWeight);
    const wKey = keywordWeight / total;
    const wRec = recencyWeight / total;
    const wLink = linkWeight / total;
    const nowMs = Date.now();
    const eligible = hits.filter((hit) => {
      if (hit.kind !== "note") return !Object.values(filters).some(Boolean);
      const note = noteById.get(hit.id);
      return note && matchesRecall(note, filters);
    });
    const top = Math.max(...eligible.map((h) => h.score), 1e-9);
    const list = query.trim()
      ? eligible.map((h) => {
          const note = h.kind === "note" ? noteById.get(h.id) : undefined;
          const ageDays = note?.updated
            ? Math.max(0, (nowMs - new Date(note.updated).getTime()) / 86_400_000)
            : 30;
          const recencyScore = 1 / (1 + ageDays / 7);
          const linkScore = Math.min(1, (note?.outgoing_links.length ?? 0) / 5);
          const combined = (h.score / top) * wKey + recencyScore * wRec + linkScore * wLink;
          return { ...h, combined, folder: note?.folder || h.kind };
        })
      : overview.notes
          .filter((n) => matchesRecall(n, filters))
          .map((n) => {
            const ageDays = Math.max(0, (nowMs - new Date(n.updated).getTime()) / 86_400_000);
            const recencyScore = 1 / (1 + ageDays / 7);
            const linkScore = Math.min(1, n.outgoing_links.length / 5);
            const combined = 0.5 * wKey + recencyScore * wRec + linkScore * wLink;
            return {
              kind: "note",
              id: n.id,
              path: n.path,
              title: n.title,
              snippet: n.body.slice(0, 160),
              score: combined,
              tags: n.tags,
              combined,
              folder: n.folder,
            };
          });
    return list.sort((a, b) => b.combined - a.combined);
  }, [query, filters, hits, overview.notes, noteById, keywordWeight, recencyWeight, linkWeight]);

  return (
    <div className="today-stage" data-testid="lb-recall-view">
      <div className="today-card">
        <header className="today-card-head">
          <span>HYBRID RECALL</span>
          {elapsedMs !== null ? <small>{elapsedMs.toFixed(1)} ms</small> : <small>Local index</small>}
        </header>

        <form
          className="cortex-search"
          style={{ width: "100%", height: 38 }}
          onSubmit={(e) => {
            e.preventDefault();
            if (query.trim()) onAskMind(query.trim());
          }}
        >
          <Search size={14} className="cortex-search-icon" />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search memories by keyword, concept, or person…"
            aria-label="Search Recall"
          />
        </form>

        <RecallControls notes={overview.notes} value={filters} change={setFilters} />
        <button className="btn sm" type="button" disabled={!query.trim() || saving || Boolean(filters.from && filters.to && filters.from > filters.to)}
          onClick={() => void saveBrief()}>Save live brief</button>
        {message && <p role="status">{message}</p>}
        <div className="recall-weights">
          <div className="recall-weights-head">
            <SlidersHorizontal size={13} />
            <span>Recall weights</span>
          </div>
          <div className="recall-sliders">
            <label>
              <span>Relevance ({keywordWeight}%)</span>
              <input
                type="range"
                min={0}
                max={100}
                value={keywordWeight}
                onChange={(e) => setKeywordWeight(Number(e.target.value))}
              />
            </label>
            <label>
              <span>Recency ({recencyWeight}%)</span>
              <input
                type="range"
                min={0}
                max={100}
                value={recencyWeight}
                onChange={(e) => setRecencyWeight(Number(e.target.value))}
              />
            </label>
            <label>
              <span>Connections ({linkWeight}%)</span>
              <input
                type="range"
                min={0}
                max={100}
                value={linkWeight}
                onChange={(e) => setLinkWeight(Number(e.target.value))}
              />
            </label>
          </div>
        </div>
      </div>

      <div className="today-card">
        <header className="today-card-head">
          <span>{query.trim() ? `RESULTS (${ranked.length})` : `RANKED MEMORIES (${ranked.length})`}</span>
        </header>
        {searchError ? (
          <p className="today-empty" role="alert" data-testid="lb-recall-error">
            Search failed: {searchError}
          </p>
        ) : ranked.length === 0 ? (
          <p className="today-empty">No matching unlocked memories found.</p>
        ) : (
          <>
          <div className="today-list">
            {(showAll ? ranked : ranked.slice(0, 24)).map((item) => (
              <button
                key={`${item.kind}:${item.id}`}
                type="button"
                className="today-row recall-row"
                // A record of the Brain has no page: the workspace screens open it over this one.
                data-cmd={item.kind === "knowledge" ? "knowledge" : undefined}
                data-key={item.kind === "knowledge" ? item.id : undefined}
                onClick={() => {
                  if (item.kind === "note") return onOpenNote(item.id);
                  if (item.kind === "knowledge") return;
                  const route = sourceRoute(item.kind, item.id);
                  if (route) go?.(route);
                }}
              >
                <FileText size={14} />
                <span className="cortex-list-main">
                  <strong>{item.title}</strong>
                  <small>{item.snippet.replace(/\s+/g, " ").slice(0, 120)}</small>
                </span>
                <small>{(item.combined * 100).toFixed(0)}</small>
              </button>
            ))}
          </div>
          {!showAll && ranked.length > 24 ? (
            <button
              type="button"
              className="btn ghost sm"
              onClick={() => setShowAll(true)}
              data-testid="lb-recall-show-all"
              style={{ marginTop: 8 }}
            >
              Show all {ranked.length} memories
            </button>
          ) : null}
          </>
        )}
      </div>
    </div>
  );
}
