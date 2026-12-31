import { useEffect, useState } from "react";
import { client, type NoteItem, type SavedView, type SearchHit } from "../api/client";
import { matchesRecall } from "./RecallFilters";

interface BriefsProps {
  briefs: SavedView[];
  notes: NoteItem[];
  onRefresh: () => void;
  say: (msg: string) => void;
}

// Unmount on close. Opening again always retrieves fresh passages without creating a chat.
function LiveResults({ brief, notes }: { brief: SavedView; notes: NoteItem[] }) {
  const [hits, setHits] = useState<SearchHit[]>();
  const [error, setError] = useState("");
  useEffect(() => {
    let current = true;
    client.search(brief.prompt, brief.filters, true).then(
      ({ results }) => { if (current) setHits(results); },
      (reason) => { if (current) setError(reason instanceof Error ? reason.message : "Could not open this brief."); },
    );
    return () => { current = false; };
  }, [brief.prompt, brief.filters]);
  if (error) return <p role="alert">{error}</p>;
  if (!hits) return <p role="status">Searching…</p>;
  const visible = hits.filter((hit) => hit.kind !== "note"
    ? !Object.values(brief.filters ?? {}).some(Boolean)
    : notes.some((note) => note.id === hit.id && matchesRecall(note, brief.filters ?? {})));
  if (!visible.length) return <p>No matching memories found.</p>;
  return <ul>{visible.map((hit) => (
    <li key={`${hit.kind}:${hit.id}`}><strong>{hit.title}</strong><p>{hit.snippet}</p></li>
  ))}</ul>;
}

export function Briefs({ briefs, notes, onRefresh, say }: BriefsProps) {
  const [open, setOpen] = useState("");
  if (!briefs.length) return null;

  const remove = async (brief: SavedView) => {
    try {
      await client.deleteView(brief.id);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "The brief could not be removed. Try again.");
    }
  };

  return (
    <section className="panel-card" aria-label="Briefs">
      <h2 className="panel-title">Briefs</h2>
      {briefs.map((brief) => (
        <article key={brief.id} aria-label={brief.prompt} style={{ marginTop: 12, overflowWrap: "anywhere" }}>
          <strong>{brief.prompt}</strong>
          <p>{Object.entries(brief.filters ?? {}).filter(([, value]) => value).map(([key, value]) => `${key} ${value}`).join(" · ")}</p>
          <button type="button" className="btn sm" aria-expanded={open === brief.id}
            onClick={() => setOpen(open === brief.id ? "" : brief.id)}>
            {open === brief.id ? "Close brief" : "Open brief"}
          </button>
          <button type="button" className="btn ghost sm" onClick={() => void remove(brief)}>Remove</button>
          {open === brief.id && <LiveResults brief={brief} notes={notes} />}
        </article>
      ))}
    </section>
  );
}
