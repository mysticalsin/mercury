import { useEffect, useRef, useState } from "react";
import { client, type TrashItem } from "../api/client";
import { Modal } from "./Modal";

interface Props {
  onClose: () => void;
  onRefresh: () => Promise<void> | void;
  say: (message: string) => void;
}

const when = (iso: string) => (iso ? new Date(iso).toLocaleDateString() : "");

export function TrashModal({ onClose, onRefresh, say }: Props) {
  const [items, setItems] = useState<TrashItem[] | null>(null);
  const [asking, setAsking] = useState<TrashItem | "all" | null>(null);
  const [problem, setProblem] = useState("");

  const load = () =>
    client
      .trash()
      .then((found) => setItems(found.items))
      .catch((ex: Error) => setProblem(ex.message));
  useEffect(() => void load(), []);

  // Where the keyboard was when the question was asked, and where it goes if that button is gone.
  const asker = useRef<HTMLElement | null>(null);
  const close = useRef<HTMLButtonElement>(null);
  const ask = (about: TrashItem | "all") => {
    asker.current = document.activeElement as HTMLElement | null;
    setAsking(about);
  };
  const keepIt = () => {
    setAsking(null);
    asker.current?.focus();
  };

  const run = async (work: () => Promise<unknown>, done: string) => {
    setAsking(null);
    setProblem("");
    close.current?.focus();
    try {
      await work();
      say(done);
    } catch (ex) {
      setProblem(ex instanceof Error ? ex.message : "Mercury could not do that.");
    }
    await load();
    await onRefresh();
  };

  return (
    <Modal label="Trash" width={560} onClose={asking ? keepIt : onClose}>
      <h3 className="panel-title">Trash</h3>
      {problem ? <p role="alert">{problem}</p> : null}
      {items === null && !problem ? <p role="status">Reading the trash…</p> : null}
      {items === null && problem ? (
        <button type="button" className="btn sm" onClick={() => (setProblem(""), void load())}>
          Try again
        </button>
      ) : null}
      {asking ? (
        <div className="item-row" role="alert" style={{ gap: 8, flexWrap: "wrap" }}>
          <span style={{ flex: "1 1 200px" }}>
            {asking === "all" ? "Delete everything in the trash for good?" : `Delete “${asking.title}” for good?`} This cannot
            be undone.
          </span>
          <button
            type="button"
            className="btn danger sm"
            onClick={() =>
              void run(
                () => (asking === "all" ? client.emptyTrash() : client.purgeTrash(asking.id)),
                asking === "all" ? "Emptied the trash" : "Deleted for good",
              )
            }
          >
            Yes, delete for good
          </button>
          <button type="button" className="btn ghost sm" autoFocus onClick={keepIt}>
            Keep
          </button>
        </div>
      ) : null}
      <div style={{ maxHeight: 360, overflowY: "auto", display: "flex", flexDirection: "column", gap: 6 }}>
        {items?.length === 0 ? <p>The trash is empty.</p> : null}
        {items?.map((item) => (
          <div key={item.id} className="item-row" style={{ gap: 8, flexWrap: "wrap" }}>
            <span style={{ flex: "1 1 200px", minWidth: 0, overflowWrap: "anywhere" }}>
              <strong>{item.title}</strong>
              <br />
              <small>
                {item.kind} · {item.path} {when(item.deletedAt)}
              </small>
              {item.problem ? (
                <>
                  <br />
                  <small>{item.problem}</small>
                </>
              ) : null}
            </span>
            {item.problem ? null : (
              <button
                type="button"
                className="btn sm"
                aria-label={`Restore ${item.title}`}
                onClick={() => void run(() => client.restoreTrash(item.id), `Restored “${item.title}”`)}
              >
                Restore
              </button>
            )}
            {item.kind === "away" ? null : (
              <button
                type="button"
                className="btn ghost sm"
                aria-label={`Delete ${item.title} for good`}
                onClick={() => ask(item)}
              >
                Delete for good
              </button>
            )}
          </div>
        ))}
      </div>
      <div style={{ display: "flex", justifyContent: "space-between", gap: 8 }}>
        <button type="button" className="btn ghost sm" disabled={!items?.length} onClick={() => ask("all")}>
          Empty the trash
        </button>
        <button ref={close} type="button" className="btn sm" onClick={onClose}>
          Close
        </button>
      </div>
    </Modal>
  );
}
