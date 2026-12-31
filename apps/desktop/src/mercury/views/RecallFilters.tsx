import type { NoteItem, RecallFilters } from "../api/client";

export function recallable(note: NoteItem) {
  return !note.locked && note.properties?.exclude_from_recall?.toLowerCase() !== "true";
}

export function matchesRecall(note: NoteItem, filters: RecallFilters) {
  const day = note.updated.slice(0, 10);
  return recallable(note)
    && (!filters.source || filters.source === note.source_app)
    && (!filters.folder || filters.folder === note.folder)
    && (!filters.tag || note.tags.includes(filters.tag))
    && (!filters.from || day >= filters.from)
    && (!filters.to || day <= filters.to);
}

export function RecallControls({ notes, value, change }: {
  notes: NoteItem[];
  value: RecallFilters;
  change: (filters: RecallFilters) => void;
}) {
  const available = notes.filter(recallable);
  function select(key: "source" | "folder" | "tag", label: string, choices: string[]) {
    return (
      <label>{label}
        <select value={value[key] ?? ""} onChange={(e) => change({ ...value, [key]: e.target.value })}>
          <option value="">All</option>
          {[...new Set([...choices, value[key] ?? ""])].filter(Boolean).sort().map((item) =>
            <option key={item} value={item}>{item}</option>)}
        </select>
      </label>
    );
  }
  return (
    <div className="recall-filters">
      {select("source", "Source", available.map((n) => n.source_app ?? ""))}
      {select("folder", "Folder", available.map((n) => n.folder))}
      {select("tag", "Tag", available.flatMap((n) => n.tags))}
      <label>Updated from<input type="date" value={value.from ?? ""} max={value.to || undefined}
        onChange={(e) => change({ ...value, from: e.target.value })} /></label>
      <label>Updated through<input type="date" value={value.to ?? ""} min={value.from || undefined}
        onChange={(e) => change({ ...value, to: e.target.value })} /></label>
      {Object.values(value).some(Boolean) && <button type="button" className="btn ghost sm" onClick={() => change({})}>Clear filters</button>}
    </div>
  );
}
