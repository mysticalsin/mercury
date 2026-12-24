// Renaming and deleting the folder that is chosen in the library.
import { Pencil, Trash2 } from "lucide-react";
import { useState } from "react";
import { client } from "../api/client";

interface Props {
  folder: string;
  /** Notes in the folder and in the folders inside it. */
  notes: number;
  /** The folder's new name, or null once it is deleted. */
  onDone: (name: string | null) => void;
  say: (message: string) => void;
}

export function FolderActions({ folder, notes, onDone, say }: Props) {
  const [asked, setAsked] = useState<"rename" | "delete" | null>(null);
  const [name, setName] = useState(folder);
  const [busy, setBusy] = useState(false);
  const going = notes === 0 ? "It holds no notes." : notes === 1 ? "Its 1 note goes to the Trash." : `Its ${notes} notes go to the Trash.`;

  const run = async (work: () => Promise<[string | null, string]>, failed: string) => {
    setBusy(true);
    try {
      const [next, done] = await work();
      say(done);
      setAsked(null);
      onDone(next);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : failed);
    }
    setBusy(false);
  };
  const rename = () =>
    run(async () => {
      const to = name.trim();
      await client.renameFolder(folder, to);
      return [to, `Renamed the folder "${folder}" to "${to}"`];
    }, "Could not rename the folder");
  const remove = () =>
    run(async () => {
      const { trashed } = await client.deleteFolder(folder);
      return [null, `Deleted the folder "${folder}"${trashed ? `. ${trashed === 1 ? "1 note is" : `${trashed} notes are`} in the Trash` : ""}`];
    }, "Could not delete the folder");

  if (asked === "rename")
    return (
      <form
        className="folder-actions"
        onSubmit={(e) => {
          e.preventDefault();
          if (name.trim() && name.trim() !== folder) void rename();
        }}
      >
        <input
          type="text"
          className="input"
          aria-label="New folder name"
          autoFocus
          value={name}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => e.key === "Escape" && setAsked(null)}
        />
        <button type="submit" className="btn sm" disabled={busy || !name.trim() || name.trim() === folder}>
          Rename
        </button>
        <button type="button" className="btn sm ghost" onClick={() => setAsked(null)}>
          Cancel
        </button>
      </form>
    );
  if (asked === "delete")
    return (
      <div className="folder-actions" role="alertdialog" aria-label="Delete folder">
        <p>
          Delete the folder "{folder}"? {going}
        </p>
        <button type="button" className="btn sm danger" disabled={busy} onClick={() => void remove()}>
          Delete
        </button>
        <button type="button" className="btn sm ghost" autoFocus onClick={() => setAsked(null)}>
          Cancel
        </button>
      </div>
    );
  return (
    <div className="folder-actions">
      <button
        type="button"
        className="btn sm ghost"
        onClick={() => {
          setName(folder);
          setAsked("rename");
        }}
      >
        <Pencil size={12} /> Rename folder
      </button>
      <button type="button" className="btn sm ghost" onClick={() => setAsked("delete")}>
        <Trash2 size={12} /> Delete folder
      </button>
    </div>
  );
}
