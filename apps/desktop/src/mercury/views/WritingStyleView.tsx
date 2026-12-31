import {
  Check,
  Copy,
  FilePlus2,
  Lock,
  PenTool,
  RefreshCw,
  Sparkles,
  Square,
  Volume2,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { useKept } from "../kept";
import {
  client,
  type AdaptedDraft,
  type VaultOverview,
  type WritingStyleProfile,
} from "../api/client";
import { isSpeechSupported, speakText, stopSpeaking } from "../speech";

const MAX_SAMPLES = 12;

const SAMPLE_DRAFT = `I am writing to inform you that we do not have final confirmation on the vendor architecture yet, and we will not be able to lock the milestone schedule until legal finishes reviewing the local security addendum, which is taking longer than expected because of the extra compliance clauses.`;

interface WritingStyleViewProps {
  overview: VaultOverview;
  onRefresh: () => void;
  onOpenNote: (id: string) => void;
  say: (msg: string) => void;
}

export function WritingStyleView({ overview, onRefresh, onOpenNote, say }: WritingStyleViewProps) {
  const unlockedNotes = useMemo(
    () => overview.notes.filter((n) => !n.locked && (n.partial || n.body.trim().length > 0)),
    [overview.notes],
  );
  const lockedCount = useMemo(
    () => overview.notes.filter((n) => n.locked).length,
    [overview.notes],
  );

  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [profile, setProfile] = useState<WritingStyleProfile | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const [draft, setDraft] = useKept("style.draft");
  const [adapting, setAdapting] = useState(false);
  const [keptResult, setKeptResult] = useKept("style.result");
  const result = useMemo<AdaptedDraft | null>(() => {
    if (!keptResult) return null;
    try {
      return JSON.parse(keptResult) as AdaptedDraft;
    } catch {
      return null;
    }
  }, [keptResult]);
  const setResult = (next: AdaptedDraft | null) => setKeptResult(next ? JSON.stringify(next) : "");
  const [copied, setCopied] = useState(false);
  const [speaking, setSpeaking] = useState(false);
  const [savingNote, setSavingNote] = useState(false);
  const [noteQuery, setNoteQuery] = useState("");
  const [showAllNotes, setShowAllNotes] = useState(false);

  const loadProfile = useCallback(async (ids: string[]) => {
    setLoading(true);
    try {
      const res = await client.styleProfile(ids.length > 0 ? ids : undefined);
      setProfile(res.profile);
      setError(null);
    } catch (ex) {
      setError(ex instanceof Error ? ex.message : "Could not measure writing style.");
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadProfile(selectedIds);
  }, [loadProfile, selectedIds, overview.notes.length]);

  useEffect(() => {
    return () => stopSpeaking();
  }, []);

  const toggleNote = (id: string) => {
    setSelectedIds((prev) => {
      if (prev.includes(id)) return prev.filter((item) => item !== id);
      if (prev.length >= MAX_SAMPLES) {
        say(`Writing Style uses at most ${MAX_SAMPLES} unlocked notes.`);
        return prev;
      }
      return [...prev, id];
    });
  };

  const runAdapt = async () => {
    if (!draft.trim() || adapting) return;
    setAdapting(true);
    try {
      const res = await client.styleAdapt(draft, selectedIds.length > 0 ? selectedIds : undefined);
      setProfile(res.profile);
      setResult(res.result);
      say(`Adapted draft to match your "${res.profile.tone}" writing profile.`);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not adapt draft.");
    } finally {
      setAdapting(false);
    }
  };

  const copyAdapted = async () => {
    if (!result) return;
    try {
      await navigator.clipboard.writeText(result.adapted);
      setCopied(true);
      say("Copied adapted draft");
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      say("Clipboard unavailable");
    }
  };

  const toggleSpeak = () => {
    if (!result) return;
    if (speaking) {
      stopSpeaking();
      setSpeaking(false);
      return;
    }
    const ok = speakText(result.adapted, {
      onEnd: () => setSpeaking(false),
      onError: (msg) => {
        setSpeaking(false);
        say(msg);
      },
    });
    if (ok) setSpeaking(true);
  };

  const saveAdaptedAsNote = async () => {
    if (!result || savingNote) return;
    setSavingNote(true);
    try {
      const firstLine = result.adapted.split("\n")[0]?.replace(/^[-*#>\s]+/, "").trim() || "Adapted Draft";
      const created = await client.upsertNote({
        title: firstLine.slice(0, 64),
        body: result.adapted,
        folder: "Drafts",
        category: "writing-style",
        tags: ["style-adapted"],
      });
      say(`Saved "${created.note.title}" to Drafts`);
      onRefresh();
      onOpenNote(created.note.id);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save draft note.");
    } finally {
      setSavingNote(false);
    }
  };

  const activeSourceSet = new Set(profile?.sourceNoteIds ?? []);

  return (
    <div className="style-shell" data-testid="lb-writing-style-view">
      <header className="style-header">
        <div>
          <span className="style-kicker">
            <PenTool size={12} /> Local Writing Voice
          </span>
          <h1>Writing Style Profile</h1>
          <p>
            Measured locally from up to {MAX_SAMPLES} of your own unlocked notes. Locked notes are
            strictly excluded and never read.
          </p>
        </div>
        <div className="style-header-actions">
          {lockedCount > 0 ? (
            <span className="chip" data-testid="lb-style-locked-badge">
              <Lock size={11} /> {lockedCount} locked note{lockedCount === 1 ? "" : "s"} excluded
            </span>
          ) : null}
          <button
            type="button"
            className="btn sm"
            disabled={loading}
            onClick={() => void loadProfile(selectedIds)}
          >
            <RefreshCw size={12} /> Refresh profile
          </button>
        </div>
      </header>

      {error ? (
        <div className="panel-card" role="alert">
          <p>{error}</p>
        </div>
      ) : null}

      <div className="style-grid">
        {/* Left: Measured Style Profile + Sample Note Selector */}
        <section className="panel-card style-profile-card" aria-label="Measured writing style">
          <div className="panel-head">
            <h2 className="panel-title">Your Voice Fingerprint</h2>
            <span className="chip" data-testid="lb-style-sample-count">
              {profile ? `${profile.sampleCount} / ${profile.maxSamples} notes` : "Measuring…"}
            </span>
          </div>

          {profile ? (
            <>
              <div className="style-metrics">
                <div className="style-metric">
                  <span>Tone</span>
                  <strong data-testid="lb-style-tone">{profile.tone}</strong>
                </div>
                <div className="style-metric">
                  <span>Words / sentence</span>
                  <strong>{profile.avgWordsPerSentence.toFixed(1)}</strong>
                </div>
                <div className="style-metric">
                  <span>Sentences / paragraph</span>
                  <strong>{profile.avgSentencesPerParagraph.toFixed(1)}</strong>
                </div>
              </div>

              <div className="style-traits">
                <span className={`chip ${profile.usesBullets ? "pousse" : ""}`}>
                  {profile.usesBullets ? "Uses bullets" : "Prose paragraphs"}
                </span>
                <span className={`chip ${profile.usesHeadings ? "pousse" : ""}`}>
                  {profile.usesHeadings ? "Section headings" : "Continuous flow"}
                </span>
                <span className={`chip ${profile.usesContractions ? "pousse" : ""}`}>
                  {profile.usesContractions ? "Natural contractions" : "Formal phrasing"}
                </span>
                <span className={`chip ${profile.usesFirstPerson ? "pousse" : ""}`}>
                  {profile.usesFirstPerson ? "Active first person" : "Neutral voice"}
                </span>
              </div>

              {profile.signatureWords.length > 0 ? (
                <div className="style-block">
                  <h3>Signature vocabulary</h3>
                  <div className="style-words">
                    {profile.signatureWords.map((word) => (
                      <span key={word} className="chip">
                        {word}
                      </span>
                    ))}
                  </div>
                </div>
              ) : null}

              <div className="style-block">
                <h3>Guidance applied when adapting</h3>
                <ul className="style-guidance">
                  {profile.guidance.map((line, i) => (
                    <li key={i}>{line}</li>
                  ))}
                </ul>
              </div>
            </>
          ) : (
            <p className="today-empty">Measuring your unlocked notes…</p>
          )}

          <div className="style-block">
            <div className="panel-head">
              <h3>Sample notes ({selectedIds.length > 0 ? `${selectedIds.length} chosen` : "Auto: latest 12"})</h3>
              {selectedIds.length > 0 ? (
                <button
                  type="button"
                  className="btn ghost sm"
                  onClick={() => setSelectedIds([])}
                >
                  Use latest 12
                </button>
              ) : null}
            </div>
            {unlockedNotes.length === 0 ? (
              <p className="today-empty">Write at least one unlocked note to build your style profile.</p>
            ) : (() => {
              const q = noteQuery.trim().toLowerCase();
              const filtered = q
                ? unlockedNotes.filter(
                    (n) =>
                      n.title.toLowerCase().includes(q) ||
                      (n.folder || "").toLowerCase().includes(q),
                  )
                : unlockedNotes;
              const visible = showAllNotes ? filtered : filtered.slice(0, 24);
              return (
                <>
                  <input
                    type="search"
                    className="input"
                    placeholder="Filter sample notes by title or folder…"
                    aria-label="Filter sample notes"
                    value={noteQuery}
                    onChange={(e) => setNoteQuery(e.target.value)}
                    data-testid="lb-style-note-filter"
                    style={{ marginBottom: 8 }}
                  />
                  {filtered.length === 0 ? (
                    <p className="today-empty">No unlocked notes match "{noteQuery.trim()}".</p>
                  ) : (
                    <>
                      <div className="style-note-picker" role="group" aria-label="Select unlocked sample notes">
                        {visible.map((note) => {
                  const explicitlyChosen = selectedIds.includes(note.id);
                  const usedInAuto = selectedIds.length === 0 && activeSourceSet.has(note.id);
                  return (
                    <label
                      key={note.id}
                      className={`style-note-row${explicitlyChosen || usedInAuto ? " active" : ""}`}
                    >
                      <input
                        type="checkbox"
                        checked={explicitlyChosen || usedInAuto}
                        onChange={() => {
                          if (selectedIds.length === 0) {
                            const seed = Array.from(activeSourceSet);
                            const next = seed.includes(note.id)
                              ? seed.filter((x) => x !== note.id)
                              : seed.length >= MAX_SAMPLES
                                ? [...seed.slice(0, MAX_SAMPLES - 1), note.id]
                                : [...seed, note.id];
                            setSelectedIds(next);
                          } else {
                            toggleNote(note.id);
                          }
                        }}
                        data-testid="lb-style-note-toggle"
                      />
                      <span className="style-note-title">{note.title}</span>
                      <span className="style-note-meta">{note.folder}</span>
                    </label>
                  );
                        })}
                      </div>
                      {filtered.length > visible.length ? (
                        <button
                          type="button"
                          className="btn ghost sm"
                          onClick={() => setShowAllNotes(true)}
                          data-testid="lb-style-show-all"
                          style={{ marginTop: 8 }}
                        >
                          Show all {filtered.length} unlocked notes
                        </button>
                      ) : null}
                    </>
                  )}
                </>
              );
            })()}
          </div>
        </section>

        {/* Right: Adapt Draft Workbench */}
        <section className="panel-card style-adapt-card" aria-label="Adapt a draft to your style">
          <div className="panel-head">
            <div>
              <h2 className="panel-title">Adapt Draft to Your Voice</h2>
              <p className="style-sub">
                Runs 100% locally in Rust with transparent, rule-based edits. Nothing leaves this computer.
              </p>
            </div>
            {!draft.trim() ? (
              <button
                type="button"
                className="btn sm"
                onClick={() => setDraft(SAMPLE_DRAFT)}
              >
                Load sample draft
              </button>
            ) : null}
          </div>

          <label className="field">
            <span className="field-label">Draft text</span>
            <textarea
              className="input style-draft-textarea"
              rows={7}
              placeholder="Paste an email, memo, or note draft you want adapted to your writing style…"
              value={draft}
              onChange={(ev) => setDraft(ev.target.value)}
              data-testid="lb-style-draft-input"
            />
          </label>

          <div className="style-adapt-bar">
            <span className="style-sub">
              {profile && profile.sampleCount > 0
                ? `Adapting with ${profile.sampleCount} unlocked note${profile.sampleCount === 1 ? "" : "s"} (${profile.tone})`
                : "Write an unlocked note first for personalized style guidance"}
            </span>
            <button
              type="button"
              className="btn primary"
              disabled={adapting || !draft.trim()}
              onClick={() => void runAdapt()}
              data-testid="lb-style-adapt-btn"
            >
              <Sparkles size={13} /> {adapting ? "Adapting…" : "Adapt to my style"}
            </button>
          </div>

          {result ? (
            <div className="style-result" data-testid="lb-style-adapted-result">
              <div className="panel-head">
                <h3>Adapted draft</h3>
                <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                  {isSpeechSupported() ? (
                    <button type="button" className="btn sm" onClick={toggleSpeak}>
                      {speaking ? <Square size={11} /> : <Volume2 size={12} />}
                      {speaking ? "Stop" : "Speak"}
                    </button>
                  ) : null}
                  <button type="button" className="btn sm" onClick={() => void copyAdapted()}>
                    {copied ? <Check size={12} /> : <Copy size={12} />} Copy
                  </button>
                  <button
                    type="button"
                    className="btn sm"
                    disabled={savingNote}
                    onClick={() => void saveAdaptedAsNote()}
                  >
                    <FilePlus2 size={12} /> {savingNote ? "Saving…" : "Save to Drafts"}
                  </button>
                </div>
              </div>

              <pre className="style-result-body">{result.adapted}</pre>

              {result.changes.length > 0 ? (
                <div className="style-changes">
                  <span className="field-label">Changes applied</span>
                  <ul>
                    {result.changes.map((c, idx) => (
                      <li key={idx}>{c}</li>
                    ))}
                  </ul>
                </div>
              ) : null}
            </div>
          ) : null}
        </section>
      </div>
    </div>
  );
}
