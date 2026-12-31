import { Check, Clock, Copy, Lock, Share2 } from "lucide-react";
import { useEffect, useState } from "react";
import { useKept } from "../kept";
import { client, type CreateShareGrantResponse, type NoteItem, type PublicShareGrant } from "../api/client";

/** Lends a few notes to one program on this computer for a quarter of an hour at most. */
export function TemporaryShares({ notes, say }: { notes: NoteItem[]; say: (msg: string) => void }) {
  const [shareGrants, setShareGrants] = useState<PublicShareGrant[]>([]);
  const [shareClientName, setShareClientName] = useKept("share.client");
  const [shareNoteIds, setShareNoteIds] = useState<string[]>([]);
  const [shareTtlMinutes, setShareTtlMinutes] = useState(15);
  const [creatingShare, setCreatingShare] = useState(false);
  const [latestShare, setLatestShare] = useState<CreateShareGrantResponse | null>(null);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [noteQuery, setNoteQuery] = useState("");
  const [showAllNotes, setShowAllNotes] = useState(false);
  const unlockedNotes = notes.filter((n) => !n.locked);
  const lockedNotesCount = notes.length - unlockedNotes.length;
  const trimmedNoteQuery = noteQuery.trim().toLowerCase();
  const filteredNotes = trimmedNoteQuery
    ? unlockedNotes.filter(
        (n) =>
          n.title.toLowerCase().includes(trimmedNoteQuery) ||
          (n.folder || "").toLowerCase().includes(trimmedNoteQuery),
      )
    : unlockedNotes;
  const visibleNotes = showAllNotes ? filteredNotes : filteredNotes.slice(0, 24);

  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    let current = true;
    const load = () =>
      client.shareGrants().then(
        (res) => current && setShareGrants(Array.isArray(res?.grants) ? res.grants : []),
        (ex) => say(ex instanceof Error ? ex.message : "Could not load temporary shares"),
      );
    void load();
    // Reads and revocations made elsewhere show up while the page stays open.
    const poll = window.setInterval(() => void load(), 10_000);
    const tick = window.setInterval(() => setNow(Date.now()), 15_000);
    return () => {
      current = false;
      window.clearInterval(poll);
      window.clearInterval(tick);
    };
  }, [say]);

  /** Seconds left, from the expiry time and the clock, so the countdown moves between refreshes. */
  const secondsLeft = (grant: PublicShareGrant) => {
    const expires = Date.parse(grant.expiresAt);
    return Number.isNaN(expires) ? grant.remainingSeconds : Math.max(0, Math.floor((expires - now) / 1000));
  };

  const copyText = async (id: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedId(id);
      setTimeout(() => setCopiedId(null), 1600);
      say("Copied to clipboard");
    } catch {
      say("Select and copy manually");
    }
  };

  const toggleShareNote = (id: string) => {
    setShareNoteIds((prev) => {
      if (prev.includes(id)) return prev.filter((item) => item !== id);
      if (prev.length >= 8) {
        say("Temporary shares allow up to 8 unlocked notes at a time.");
        return prev;
      }
      return [...prev, id];
    });
  };

  const createTemporaryShare = async () => {
    if (!shareClientName.trim() || shareNoteIds.length === 0 || creatingShare) return;
    setCreatingShare(true);
    try {
      const res = await client.createShareGrant({
        clientName: shareClientName.trim(),
        noteIds: shareNoteIds,
        ttlMinutes: shareTtlMinutes,
      });
      setLatestShare(res);
      setShareClientName("");
      setShareNoteIds([]);
      setShareGrants((prev) => [res.grant, ...prev.filter((g) => g.id !== res.grant.id)]);
      say(
        `Created ${shareTtlMinutes}-minute read-only share for ${res.grant.clientName} (${res.grant.noteIds.length} note${res.grant.noteIds.length === 1 ? "" : "s"}).`,
      );
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not create temporary share");
    } finally {
      setCreatingShare(false);
    }
  };

  const revokeTemporaryShare = async (id: string) => {
    try {
      const res = await client.revokeShareGrant(id);
      setShareGrants((prev) => prev.map((g) => (g.id === id ? res.grant : g)));
      if (latestShare?.grant.id === id) setLatestShare(null);
      say(`Revoked temporary share for ${res.grant.clientName}`);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not revoke share");
    }
  };

  return (
    <section className="panel-card share-panel" aria-label="Temporary Note Shares" data-testid="lb-temp-shares-card">
      <div className="panel-head">
        <div>
          <h2 className="panel-title">
            <Share2 size={15} /> Temporary Scoped Note Shares
          </h2>
          <p className="share-sub">
            Grant one named local client temporary read-only access to up to 8 unlocked notes
            for at most 15 minutes. Locked notes are excluded automatically and re-checked on
            every read.
          </p>
        </div>
        {lockedNotesCount > 0 ? (
          <span className="chip" data-testid="lb-share-locked-badge">
            <Lock size={11} /> {lockedNotesCount} locked excluded
          </span>
        ) : null}
      </div>

      <div className="fields">
        <label className="field">
          <span className="field-label">Named client (1 client per share)</span>
          <input
            type="text"
            className="input"
            placeholder="e.g. Claude Desktop or Cursor"
            value={shareClientName}
            onChange={(e) => setShareClientName(e.target.value)}
            data-testid="lb-share-client-input"
          />
        </label>
        <label className="field">
          <span className="field-label">Expires in (max 15 min)</span>
          <select
            className="input"
            value={shareTtlMinutes}
            onChange={(e) => setShareTtlMinutes(Number(e.target.value))}
            data-testid="lb-share-ttl-select"
          >
            <option value={5}>5 minutes</option>
            <option value={10}>10 minutes</option>
            <option value={15}>15 minutes</option>
          </select>
        </label>
        <button
          type="button"
          className="btn primary"
          disabled={creatingShare || !shareClientName.trim() || shareNoteIds.length === 0}
          onClick={() => void createTemporaryShare()}
          data-testid="lb-share-create-btn"
        >
          <Clock size={13} /> {creatingShare ? "Creating…" : `Share ${shareNoteIds.length || 0} note${shareNoteIds.length === 1 ? "" : "s"}`}
        </button>
      </div>

      <div className="share-note-picker" role="group" aria-label="Choose up to 8 unlocked notes to share">
        <div className="panel-head">
          <span className="field-label">Unlocked notes ({shareNoteIds.length} / 8 selected)</span>
          {shareNoteIds.length > 0 ? (
            <button type="button" className="btn ghost sm" onClick={() => setShareNoteIds([])}>
              Clear selection
            </button>
          ) : null}
        </div>
        {unlockedNotes.length === 0 ? (
          <p className="today-empty">No unlocked notes available to share.</p>
        ) : (
          <>
            <input
              type="search"
              className="input"
              placeholder="Filter unlocked notes by title or folder…"
              aria-label="Filter unlocked notes to share"
              value={noteQuery}
              onChange={(e) => setNoteQuery(e.target.value)}
              data-testid="lb-share-note-filter"
              style={{ marginBottom: 8 }}
            />
            {filteredNotes.length === 0 ? (
              <p className="today-empty">No unlocked notes match "{noteQuery.trim()}".</p>
            ) : (
              <>
                <div className="share-note-grid">
                  {visibleNotes.map((note) => {
              const checked = shareNoteIds.includes(note.id);
              const maxed = !checked && shareNoteIds.length >= 8;
              return (
                <label
                  key={note.id}
                  className={`share-note-chip${checked ? " selected" : ""}${maxed ? " disabled" : ""}`}
                >
                  <input
                    type="checkbox"
                    checked={checked}
                    disabled={maxed}
                    onChange={() => toggleShareNote(note.id)}
                    data-testid={`lb-share-note-${note.id}`}
                  />
                  <span className="share-note-title">{note.title}</span>
                </label>
              );
                  })}
                </div>
                {filteredNotes.length > visibleNotes.length ? (
                  <button
                    type="button"
                    className="btn ghost sm"
                    onClick={() => setShowAllNotes(true)}
                    data-testid="lb-share-show-all"
                    style={{ marginTop: 8 }}
                  >
                    Show all {filteredNotes.length} unlocked notes
                  </button>
                ) : null}
              </>
            )}
          </>
        )}
      </div>

      {latestShare ? (
        <div className="share-token-reveal" data-testid="lb-share-token-reveal">
          <div className="panel-head">
            <span className="chip pousse">
              One-time token for {latestShare.grant.clientName} · shown once
            </span>
            <div style={{ display: "flex", gap: 6 }}>
              <button
                type="button"
                className="btn sm"
                onClick={() => void copyText("share-token", latestShare.token)}
              >
                {copiedId === "share-token" ? <Check size={12} /> : <Copy size={12} />} Copy token
              </button>
              <button
                type="button"
                className="btn sm"
                onClick={() =>
                  void copyText(
                    "share-curl",
                    `curl -H "Authorization: Bearer ${latestShare.token}" "${latestShare.readUrl}"`,
                  )
                }
              >
                {copiedId === "share-curl" ? <Check size={12} /> : <Copy size={12} />} Copy curl
              </button>
              <button
                type="button"
                className="btn ghost sm"
                onClick={() => setLatestShare(null)}
              >
                Hide
              </button>
            </div>
          </div>
          <pre className="code-block" style={{ fontSize: 11 }}>{`Authorization: Bearer ${latestShare.token}\nGET ${latestShare.readUrl}`}</pre>
        </div>
      ) : null}

      {shareGrants.length > 0 ? (
        <ul className="item-list" data-testid="lb-share-grants-list">
          {shareGrants.map((grant) => (
            <li key={grant.id} className="item-row">
              <div>
                <strong style={{ fontSize: 13 }}>{grant.clientName}</strong>{" "}
                <span className={`chip ${grant.active && secondsLeft(grant) > 0 ? "pousse" : ""}`}>
                  {grant.active && secondsLeft(grant) > 0
                    ? `Active · ${Math.max(1, Math.ceil(secondsLeft(grant) / 60))}m left`
                    : grant.revoked
                      ? "Revoked"
                      : "Expired"}
                </span>{" "}
                <span className="chip">
                  {grant.readCount} read{grant.readCount === 1 ? "" : "s"}
                </span>
                <div style={{ fontSize: 11.5, color: "var(--ink-muted)", marginTop: 3 }}>
                  Notes: {grant.noteTitles.join(", ")}
                </div>
              </div>
              {grant.active && secondsLeft(grant) > 0 ? (
                <button
                  type="button"
                  className="btn danger sm"
                  onClick={() => void revokeTemporaryShare(grant.id)}
                  data-testid={`lb-share-revoke-${grant.id}`}
                >
                  Revoke now
                </button>
              ) : null}
            </li>
          ))}
        </ul>
      ) : null}
    </section>
  );
}
