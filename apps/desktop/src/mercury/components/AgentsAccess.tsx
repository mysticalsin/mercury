// "Agents may not read this", on a note or a folder, and who has read a note.
import { useEffect, useState } from "react";
import { client, type NoteReaders } from "../api/client";
import { here } from "../../place";

const when = (at: number) => new Date(at).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
const lower = (name: string) => name.normalize("NFC").toLowerCase();

/** Whether the folder is one of those chosen, or lies inside one. */
export const closedBy = (folder: string, chosen: string[]) =>
  chosen.find((one) => lower(folder) === lower(one) || lower(folder).startsWith(lower(one) + "/"));

export function NoteAccess({ id, changed, say }: { id: string; changed: string; say: (message: string) => void }) {
  const [told, setTold] = useState<(NoteReaders & { id: string }) | null>(null);
  const [busy, setBusy] = useState(false);
  const [looked, setLooked] = useState(0);
  useEffect(() => {
    let current = true;
    client
      .noteReaders(id)
      .then((found) => current && found.since && setTold({ ...found, id }))
      .catch(() => current && setTold(null));
    return () => void (current = false);
  }, [id, changed, looked]);
  if (told?.id !== id) return null;

  const close = async (closed: boolean) => {
    setBusy(true);
    try {
      setTold({ ...(await client.closeNote(id, closed)), id });
      say(closed ? "Agents may not read this note now" : "Agents may read this note again");
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Mercury could not change who may read this.");
    }
    setBusy(false);
  };
  const shut = told.closed || Boolean(told.closedFolder);
  return (
    <details className="note-props" onToggle={(e) => e.currentTarget.open && setLooked((n) => n + 1)}>
      <summary>{shut ? "Agents may not read this" : "Who may read this"}</summary>
      <label className="check">
        <input
          type="checkbox"
          checked={shut}
          disabled={busy || Boolean(told.closedFolder)}
          onChange={(e) => void close(e.target.checked)}
        />
        <span>Agents may not read this</span>
      </label>
      <p className="muted">
        {told.closedFolder
          ? `The folder ${told.closedFolder} is closed to agents, with everything in it.`
          : "Covers agents, outside tools and keys. You still see and search it."}
      </p>
      {told.readers.length ? (
        <ul aria-label="Read by">
          {told.readers.map((read, n) => (
            <li key={n}>
              {read.reader}, {read.via === "tool" ? "outside tool or key" : "agent"}, {when(read.at)}
            </li>
          ))}
        </ul>
      ) : (
        <p className="muted">No agent, outside tool or key has read it.</p>
      )}
      <p className="muted">
        This list is kept on {here()} since {when(told.since)}. Your own reading is not in it.
      </p>
    </details>
  );
}

export function FolderAccess({
  folder,
  chosen,
  onChange,
  say,
}: {
  folder: string;
  chosen: string[];
  onChange: (folders: string[]) => void;
  say: (message: string) => void;
}) {
  const by = closedBy(folder, chosen);
  const above = by !== undefined && lower(by) !== lower(folder);
  const close = async (closed: boolean) => {
    try {
      onChange((await client.closeFolder(folder, closed)).folders);
      say(closed ? `Agents may not read the folder "${folder}" now` : `Agents may read the folder "${folder}" again`);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Mercury could not change who may read this.");
    }
  };
  return (
    <label className="check" title={above ? `The folder ${by} is closed to agents, with everything in it.` : undefined}>
      <input type="checkbox" checked={by !== undefined} disabled={above} onChange={(e) => void close(e.target.checked)} />
      <span>Agents may not read this folder</span>
    </label>
  );
}
