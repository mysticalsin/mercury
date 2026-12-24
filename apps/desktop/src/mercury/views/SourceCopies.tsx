import { useState } from "react";
import { client, type KeptCopy, type OAuthProviderView } from "../api/client";
import { count } from "../words";

type Say = (message: string) => void;
const why = (ex: unknown, otherwise: string) => (ex instanceof Error ? ex.message : otherwise);

/** Documents an account would not give, each with its reason. */
export function FailedCopies({ account, say, onChange }: { account: OAuthProviderView; say: Say; onChange: () => void }) {
  const [busy, setBusy] = useState<string | null>(null);
  if (!account.failed?.length) return null;
  const retry = async (reference: string) => {
    setBusy(reference);
    try {
      say((await client.oauthRetry(account.id, reference)).report.message);
    } catch (ex) {
      say(why(ex, "That document could not be copied"));
    }
    setBusy(null);
    onChange();
  };
  return (
    <div>
      <strong style={{ fontSize: 12.5 }}>Not copied ({account.failed.length})</strong>
      <ul className="item-list">
        {account.failed.map((f) => (
          <li key={f.reference} className="item-row">
            <div>
              <strong style={{ fontSize: 12.5 }}>{f.name || "A document already copied"}</strong>
              <div style={{ fontSize: 11.5, color: "var(--danger)" }}>{f.why}</div>
            </div>
            <button type="button" className="btn sm" aria-label={`Retry ${f.name || "document"}`} disabled={busy !== null} onClick={() => void retry(f.reference)}>
              {busy === f.reference ? "Trying…" : "Retry"}
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}

/** The copies kept from a source that is no longer connected, to be moved to the trash together. */
export function KeptCopies({ source, name, kept, say, onChange }: { source: string; name: string; kept: number; say: Say; onChange: () => void }) {
  const [copies, setCopies] = useState<KeptCopy[] | null>(null);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [moving, setMoving] = useState(false);
  const open = async () => {
    try {
      setCopies((await client.copies(source)).copies);
      setChosen(new Set());
    } catch (ex) {
      say(why(ex, "The copies could not be listed"));
    }
  };
  const toggle = (id: string) => {
    const next = new Set(chosen);
    if (!next.delete(id)) next.add(id);
    setChosen(next);
  };
  const trash = async () => {
    setMoving(true);
    try {
      const res = await client.trashCopies(source, [...chosen]);
      say(`Moved ${count(res.removedCopies, "copy", "copies")} from ${name} to the trash.`);
      setCopies(null);
      onChange();
    } catch (ex) {
      say(why(ex, "The copies could not be moved"));
    }
    setMoving(false);
  };
  return (
    <div>
      <p style={{ margin: 0, fontSize: 12.5 }}>
        Disconnected · {count(kept, "copy", "copies")} kept
      </p>
      {copies === null ? (
        <button type="button" className="btn sm" aria-label={`Choose copies from ${name}`} onClick={() => void open()}>
          Choose copies
        </button>
      ) : (
        <>
          <label style={{ display: "flex", gap: 6, fontSize: 12.5 }}>
            <input
              type="checkbox"
              checked={copies.length > 0 && chosen.size === copies.length}
              onChange={(e) => setChosen(new Set(e.target.checked ? copies.map((c) => c.id) : []))}
            />
            All {copies.length}
          </label>
          <ul className="item-list" style={{ maxHeight: 220, overflow: "auto" }}>
            {copies.map((c) => (
              <li key={c.id} className="item-row">
                <label style={{ display: "flex", gap: 6, fontSize: 12.5 }}>
                  <input type="checkbox" checked={chosen.has(c.id)} onChange={() => toggle(c.id)} />
                  {c.title}
                </label>
              </li>
            ))}
          </ul>
          {copies.length < kept ? <p style={{ margin: 0, fontSize: 11.5 }}>Locked copies are not listed and stay.</p> : null}
          <div style={{ display: "flex", gap: 6 }}>
            <button type="button" className="btn sm" disabled={moving || chosen.size === 0} onClick={() => void trash()}>
              Move {chosen.size} to the trash
            </button>
            <button type="button" className="btn ghost sm" onClick={() => setCopies(null)}>
              Close
            </button>
          </div>
        </>
      )}
    </div>
  );
}
