import { useEffect, useState } from "react";
import { client, type NoteVersion } from "../api/client";
import { Modal } from "./Modal";

interface Props {
  note: string;
  onClose: () => void;
  onRestore: (version: string) => Promise<void>;
}

const when = (iso: string) => (iso ? new Date(iso).toLocaleString() : "");

export function VersionsModal({ note, onClose, onRestore }: Props) {
  const [versions, setVersions] = useState<NoteVersion[] | null>(null);
  const [shown, setShown] = useState<NoteVersion | null>(null);
  const [problem, setProblem] = useState("");
  const failed = (ex: unknown) => setProblem(ex instanceof Error ? ex.message : "Mercury could not do that.");

  const load = () =>
    void client
      .versions(note)
      .then((found) => setVersions(found.versions))
      .catch(failed);
  useEffect(load, [note]);

  const show = (id: string) =>
    void client
      .version(note, id)
      .then((found) => {
        setProblem("");
        setShown(found.version);
      })
      .catch(failed);

  return (
    <Modal label="Older versions" width={560} onClose={onClose}>
      <h3 className="panel-title">Older versions</h3>
      {problem ? <p role="alert">{problem}</p> : null}
      {versions === null && !problem ? <p role="status">Reading older versions…</p> : null}
      {versions === null && problem ? (
        <button type="button" className="btn sm" onClick={() => (setProblem(""), load())}>
          Try again
        </button>
      ) : null}
      {versions?.length === 0 ? <p>No older version yet. One is kept each time the text changes.</p> : null}
      <div style={{ maxHeight: 160, overflowY: "auto", display: "flex", flexDirection: "column", gap: 4 }}>
        {versions?.map((v) => (
          <button
            key={v.id}
            type="button"
            className={`folder-row ${shown?.id === v.id ? "active" : ""}`}
            aria-pressed={shown?.id === v.id}
            onClick={() => show(v.id)}
          >
            <span>{v.title}</span>
            <span className="folder-count" style={{ flexShrink: 0 }}>{when(v.saved)}</span>
          </button>
        ))}
      </div>
      {shown ? (
        <pre className="code-block" style={{ maxHeight: 220, overflow: "auto", whiteSpace: "pre-wrap" }}>
          {shown.body}
        </pre>
      ) : null}
      <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
        <button type="button" className="btn ghost sm" onClick={onClose}>
          Close
        </button>
        {shown ? (
          <button type="button" className="btn primary sm" onClick={() => void onRestore(shown.id).catch(failed)}>
            Restore this version
          </button>
        ) : null}
      </div>
    </Modal>
  );
}
