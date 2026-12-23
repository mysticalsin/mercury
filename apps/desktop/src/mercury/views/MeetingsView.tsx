import {
  AlertTriangle,
  CheckSquare,
  CloudUpload,
  FileText,
  Mic,
  MicOff,
  Plus,
  Trash2,
  Upload,
  Users,
} from "lucide-react";
import { type ChangeEvent, type DragEvent, useEffect, useRef, useState } from "react";
import {
  client,
  type EnterpriseStatus,
  type MeetingRecord,
  type VaultOverview,
} from "../api/client";
import { listen, type Listening } from "../audio";
import { useKept } from "../kept";
import { files, recorder, useRecorder } from "../recorder";
import { EnterprisePushModal } from "./EnterprisePushModal";
import { Recorder } from "./Recorder";

const TEXT_FILE = /\.(txt|md|vtt|srt)$/i;

interface MeetingsViewProps {
  overview: VaultOverview;
  enterprise: EnterpriseStatus | null;
  onSetupSpeech: () => void;
  openId?: string | null;
  onRefresh: () => void;
  say: (msg: string) => void;
}

const SAMPLE_TRANSCRIPT = `Attendees: Claire Martin, Marc Dupont, Sarah Chen
Account: Solara Wind BV
Claire Martin: Reviewed the European grid RFP timeline and pricing rules ahead of final submission.
Decision: Standardize 48-hour DORA incident response SLA across all Tier-1 bids.
Decision: Keep gross margin above the 28% floor with phased fixed-price milestones.
Action: @claire will send the final DORA redline addendum by 2026-12-28.
Action: @marc will prepare the air-gapped Rust architecture briefing for CTO review.
Risk: German legal review of data sub-processors could slip Q1 signature by 10 days.`;

function formatTimer(sec: number): string {
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

export function MeetingsView({ overview, enterprise, onSetupSpeech, openId = null, onRefresh, say }: MeetingsViewProps) {
  const [selectedId, setSelectedId] = useState<string | null>(openId ?? overview.meetings[0]?.id ?? null);
  const [title, setTitle] = useKept("meeting.title");
  const [department, setDepartment] = useKept("meeting.department");
  const [attendeesText, setAttendeesText] = useKept("meeting.attendees");
  const [transcript, setTranscript] = useKept("meeting.transcript");
  const [form, setForm] = useKept("meeting.form");
  const creating = form === "open" || overview.meetings.length === 0;
  const setCreating = (on: boolean) => setForm(on ? "open" : "");
  const [recording, setRecording] = useState(false);
  const [elapsedSec, setElapsedSec] = useState(0);
  const [saving, setSaving] = useState(false);
  const [showTranscript, setShowTranscript] = useState(true);
  const [pushTarget, setPushTarget] = useState<MeetingRecord | null>(null);

  const dictation = useRef<Listening | null>(null);
  const starting = useRef(false);
  const alive = useRef(true);
  const timerRef = useRef<number | null>(null);
  // Sending the words stays possible after the person left: kept text is written at once.
  const finish = () => {
    const current = dictation.current;
    dictation.current = null;
    if (timerRef.current) window.clearInterval(timerRef.current);
    setRecording(false);
    return current?.stop();
  };

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      void finish()?.catch(() => {});
    };
  }, []);

  useEffect(() => {
    if (!openId) return;
    setSelectedId(openId);
    setCreating(false);
  }, [openId]);

  const meeting = useRecorder();
  const { saved } = meeting;
  useEffect(() => {
    if (!saved) return;
    recorder.seen();
    setSelectedId(saved.id);
    setCreating(false);
    say(saved.message);
    onRefresh();
  }, [saved]);

  const active = overview.meetings.find((m) => m.id === selectedId) ?? overview.meetings[0] ?? null;

  const addWords = (words: string) =>
    setTranscript((prev) => `${prev}${prev && !prev.endsWith("\n") ? "\n" : ""}${words}\n`);

  const toggleRecording = async () => {
    try {
      if (recording) {
        await finish();
        say("Stopped live dictation");
        return;
      }
      if (starting.current) return;
      starting.current = true;
      const next = await listen(addWords, (error) => {
        dictation.current = null;
        void finish();
        say(error.message);
      });
      if (!next) return onSetupSpeech();
      if (!alive.current) return void next.cancel();
      dictation.current = next;
      setElapsedSec(0);
      setRecording(true);
      timerRef.current = window.setInterval(() => setElapsedSec((s) => s + 1), 1000);
      say("Listening. Speech is turned into text on this computer.");
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not start dictation");
    } finally {
      starting.current = false;
    }
  };

  const loadTranscriptFile = async (file: File) => {
    try {
      const text = await file.text();
      setTranscript(text);
      if (!title.trim()) setTitle(file.name.replace(/\.[^.]+$/, ""));
      say(`Loaded transcript from ${file.name}`);
    } catch {
      say("Could not read transcript file");
    }
  };

  const uploadTranscriptFile = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (file) await loadTranscriptFile(file);
    e.target.value = "";
  };

  const dragged = (e: DragEvent) => e.dataTransfer.types.includes("Files");
  const dropFiles = async (e: DragEvent) => {
    if (!dragged(e)) return;
    e.preventDefault();
    const dropped = Array.from(e.dataTransfer.files);
    const text = dropped.find((file) => TEXT_FILE.test(file.name));
    if (text) {
      setCreating(true);
      await loadTranscriptFile(text);
    }
    const media = dropped.filter((file) => !TEXT_FILE.test(file.name));
    if (media.length && (await files.add(media)) === "no-model") onSetupSpeech();
  };

  const loadSample = () => {
    setTitle("Solara Wind Bid Review");
    setDepartment("Bid & Pre-sales");
    setAttendeesText("Claire Martin, Marc Dupont, Sarah Chen");
    setTranscript(SAMPLE_TRANSCRIPT);
  };

  const saveMeeting = async () => {
    if (!title.trim() || !transcript.trim() || saving) return;
    setSaving(true);
    try {
      const res = await client.createMeeting({
        title: title.trim(),
        transcript: transcript.trim(),
        department: department.trim() || undefined,
        attendees: attendeesText
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean),
        durationMinutes: elapsedSec ? Math.max(1, Math.round(elapsedSec / 60)) : undefined,
      });
      setTitle("");
      setDepartment("");
      setAttendeesText("");
      setTranscript("");
      setCreating(false);
      setSelectedId(res.meeting.id);
      say(
        `Extracted "${res.meeting.title}" (${res.meeting.decisions.length} decisions, ${res.meeting.actionItems.length} actions, ${res.meeting.risks.length} risks)`,
      );
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save meeting");
    } finally {
      setSaving(false);
    }
  };

  const actionsToTasks = async (id: string) => {
    try {
      const res = await client.meetingActionsToTasks(id);
      say(`Created ${res.createdCount} local task${res.createdCount === 1 ? "" : "s"} from meeting actions`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not convert action items");
    }
  };

  const deleteMeeting = async (id: string) => {
    try {
      await client.deleteMeeting(id);
      setSelectedId(null);
      say("Deleted meeting note");
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not delete meeting");
    }
  };

  return (
    <div
      className="meetings-split"
      data-testid="lb-meetings-view"
      onDragOver={(e) => dragged(e) && e.preventDefault()}
      onDrop={(e) => void dropFiles(e)}
    >
      {/* Left pane: Meetings Library */}
      <aside className="panel-card" style={{ padding: 12 }}>
        <div className="panel-head">
          <h2 className="panel-title">Meetings ({overview.meetings.length})</h2>
          {!creating ? (
            <button
              type="button"
              className="btn pousse sm"
              onClick={() => setCreating(true)}
              data-testid="lb-new-meeting-btn"
            >
              <Plus size={13} /> New
            </button>
          ) : (
            <span className="chip pousse">{recording ? "Recording" : "New meeting"}</span>
          )}
        </div>

        {overview.meetings.length === 0 ? (
          <div className="empty-state" style={{ padding: "28px 12px" }}>
            <Mic size={22} />
            <h3>No meetings saved yet</h3>
            <p>
              Record a meeting, transcribe a sound file, upload a `.vtt`/`.txt` transcript, or load a sample to extract
              decisions, owners, due dates, and risks offline.
            </p>
            {transcript.trim() ? null : (
              <button type="button" className="btn sm" onClick={loadSample}>
                <FileText size={12} /> Try sample transcript
              </button>
            )}
          </div>
        ) : (
          <div style={{ display: "flex", flexDirection: "column", gap: 6, overflowY: "auto", flex: 1 }}>
            {overview.meetings.map((m) => (
              <button
                key={m.id}
                type="button"
                className={`note-list-card ${!creating && active?.id === m.id ? "selected" : ""}`}
                onClick={() => {
                  setCreating(false);
                  setSelectedId(m.id);
                }}
              >
                <span className="note-list-title">{m.title}</span>
                <span className="note-list-excerpt">{m.summary}</span>
                <span className="note-list-meta">
                  <span>{m.date}</span>
                  <span>·</span>
                  <span>{m.decisions.length} dec</span>
                  <span>·</span>
                  <span>{m.actionItems.length} act</span>
                  {m.risks.length > 0 ? (
                    <>
                      <span>·</span>
                      <span>{m.risks.length} risk</span>
                    </>
                  ) : null}
                </span>
              </button>
            ))}
          </div>
        )}
      </aside>

      {/* Right pane: Composer OR Structured Intelligence Detail */}
      <section className="panel-card" style={{ padding: 18 }}>
        <Recorder dictating={recording} onSetupSpeech={onSetupSpeech} say={say} />
        {creating || !active ? (
          <div style={{ display: "flex", flexDirection: "column", gap: 14, flex: "1 0 auto" }}>
            <div className="panel-head">
              <div>
                <h1 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 19, fontWeight: 600 }}>
                  Record or Analyze Meeting
                </h1>
                <p style={{ margin: "3px 0 0", fontSize: 12.5, color: "var(--ink-muted)" }}>
                  Decisions, actions and risks are found on this computer. Secrets are removed before saving.
                </p>
              </div>
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                <button
                  type="button"
                  className={`btn sm ${recording ? "danger" : "pousse"}`}
                  onClick={() => void toggleRecording()}
                  disabled={meeting.phase !== "idle"}
                >
                  {recording ? <MicOff size={13} /> : <Mic size={13} />}
                  {recording ? `Stop (${formatTimer(elapsedSec)})` : "Live Dictate"}
                </button>
                <label className="btn sm" style={{ cursor: "pointer" }}>
                  <Upload size={13} /> Upload .txt / .vtt
                  <input type="file" accept=".txt,.md,.vtt,.srt" onChange={uploadTranscriptFile} hidden />
                </label>
                {transcript.trim() ? null : (
                  <button type="button" className="btn sm" onClick={loadSample}>
                    Sample
                  </button>
                )}
              </div>
            </div>

            <div className="fields">
              <label className="field">
                <span className="field-label">Meeting title</span>
                <input
                  type="text"
                  className="input"
                  placeholder="e.g. Solara Wind Bid Review"
                  value={title}
                  onChange={(e) => setTitle(e.target.value)}
                  data-testid="lb-meeting-title-input"
                />
              </label>
              <label className="field">
                <span className="field-label">Department</span>
                <input
                  type="text"
                  className="input"
                  placeholder="e.g. Bid & Pre-sales"
                  value={department}
                  onChange={(e) => setDepartment(e.target.value)}
                />
              </label>
              <label className="field">
                <span className="field-label">Attendees</span>
                <input
                  type="text"
                  className="input"
                  placeholder="Comma separated names"
                  value={attendeesText}
                  onChange={(e) => setAttendeesText(e.target.value)}
                />
              </label>
            </div>

            <label className="field" style={{ flex: 1, display: "flex", flexDirection: "column" }}>
              <span className="field-label">Transcript or live notes</span>
              <textarea
                className="note-sheet-textarea"
                style={{ flex: 1, minHeight: 260 }}
                placeholder={
                  "Paste meeting transcript or dictate live…\nExample:\nAccount: Solara Wind BV\nDecision: Approve 48h DORA incident SLA.\nAction: @claire will send the final redline by 2026-12-28.\nRisk: German legal review could delay signing."
                }
                value={transcript}
                onChange={(e) => setTranscript(e.target.value)}
                data-testid="lb-meeting-transcript-input"
              />
            </label>

            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
              {active ? (
                <button
                  type="button"
                  className="btn ghost"
                  onClick={() => {
                    void finish()?.catch(() => {});
                    setCreating(false);
                  }}
                >
                  Cancel
                </button>
              ) : null}
              <button
                type="button"
                className="btn primary"
                disabled={saving || recording || !title.trim() || !transcript.trim()}
                onClick={() => void saveMeeting()}
                data-testid="lb-meeting-save-btn"
              >
                {saving ? "Extracting…" : "Extract Summary, Decisions & Actions"}
              </button>
            </div>
          </div>
        ) : (
          <div style={{ display: "flex", flexDirection: "column", gap: 16 }}>
            <div className="panel-head" style={{ alignItems: "flex-start" }}>
              <div>
                <h1 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 20, fontWeight: 600 }}>
                  {active.title}
                </h1>
                <div style={{ fontSize: 12, color: "var(--ink-muted)", fontFamily: "var(--font-mono)", marginTop: 4 }}>
                  {active.date}{active.durationMinutes ? ` · ${active.durationMinutes} min` : ""}{active.department ? ` · ${active.department}` : ""}
                </div>
              </div>
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                {active.actionItems.length > 0 ? (
                  <button
                    type="button"
                    className="btn sm"
                    onClick={() => void actionsToTasks(active.id)}
                  >
                    <CheckSquare size={13} /> Send Actions to Tasks
                  </button>
                ) : null}
                <button
                  type="button"
                  className="btn pousse sm"
                  onClick={() => {
                    if (!enterprise?.connected) {
                      say("Sign in to Enterprise Brain first");
                      return;
                    }
                    setPushTarget(active);
                  }}
                >
                  <CloudUpload size={13} /> Push to Department Brain
                </button>
                <button
                  type="button"
                  className="btn ghost sm icon-only"
                  onClick={() => void deleteMeeting(active.id)}
                  aria-label="Delete meeting"
                >
                  <Trash2 size={13} />
                </button>
              </div>
            </div>

            <div className="item-row" style={{ flexDirection: "column", gap: 6, padding: "12px 14px" }}>
              <span style={{ fontSize: 12, fontWeight: 600, color: "var(--ink-secondary)" }}>
                Executive Summary
              </span>
              <p style={{ margin: 0, fontSize: 13.5, lineHeight: 1.55 }}>{active.summary}</p>
            </div>

            {active.attendees.length > 0 ? (
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                <Users size={14} style={{ color: "var(--ink-muted)" }} />
                {active.attendees.map((a) => (
                  <span key={a} className="chip">{a}</span>
                ))}
              </div>
            ) : null}

            <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(260px, 1fr))", gap: 12 }}>
              <div className="panel-card" style={{ padding: 12, gap: 8 }}>
                <span style={{ fontSize: 13, fontWeight: 600 }}>Decisions ({active.decisions.length})</span>
                {active.decisions.length === 0 ? (
                  <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>None extracted.</span>
                ) : (
                  <ul className="item-list">
                    {active.decisions.map((d, i) => (
                      <li key={i} className="item-row" style={{ fontSize: 12.5 }}>{d}</li>
                    ))}
                  </ul>
                )}
              </div>

              <div className="panel-card" style={{ padding: 12, gap: 8 }}>
                <span style={{ fontSize: 13, fontWeight: 600 }}>Action Items ({active.actionItems.length})</span>
                {active.actionItems.length === 0 ? (
                  <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>None extracted.</span>
                ) : (
                  <ul className="item-list">
                    {active.actionItems.map((a, i) => (
                      <li key={i} className="item-row" style={{ fontSize: 12.5, flexDirection: "column", gap: 5 }}>
                        <span>{a.text}</span>
                        <div style={{ display: "flex", gap: 6 }}>
                          {a.owner ? <span className="chip pousse">@{a.owner}</span> : null}
                          {a.due ? <span className="chip">due {a.due}</span> : null}
                        </div>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            </div>

            {active.risks.length > 0 ? (
              <div className="panel-card" style={{ padding: 12, gap: 8, borderColor: "var(--eclaircie-border)" }}>
                <span style={{ fontSize: 13, fontWeight: 600, display: "inline-flex", alignItems: "center", gap: 6, color: "var(--eclaircie-ink)" }}>
                  <AlertTriangle size={14} /> Risks &amp; Blockers ({active.risks.length})
                </span>
                <ul className="item-list">
                  {active.risks.map((r, i) => (
                    <li key={i} className="item-row" style={{ fontSize: 12.5 }}>{r}</li>
                  ))}
                </ul>
              </div>
            ) : null}

            {active.ontologyCandidates.length > 0 ? (
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                <span style={{ fontSize: 12, fontWeight: 500, color: "var(--ink-muted)" }}>
                  Ontology candidates:
                </span>
                {active.ontologyCandidates.map((c, i) => (
                  <span
                    key={i}
                    className="chip pousse"
                    style={{ whiteSpace: "normal", maxWidth: "100%" }}
                    title={`${c.typeId}: ${c.title}`}
                  >
                    {c.typeId}: {c.title}
                  </span>
                ))}
              </div>
            ) : null}

            <div>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 6 }}>
                <span style={{ fontSize: 12.5, fontWeight: 600, color: "var(--ink-secondary)" }}>
                  Raw Transcript
                </span>
                <button
                  type="button"
                  className="btn ghost sm"
                  onClick={() => setShowTranscript((v) => !v)}
                >
                  {showTranscript ? "Hide" : "Show"}
                </button>
              </div>
              {showTranscript ? (
                <pre className="code-block" style={{ maxHeight: 220 }}>{active.transcript}</pre>
              ) : null}
            </div>
          </div>
        )}
      </section>

      {pushTarget && enterprise?.connected ? (
        <EnterprisePushModal
          noteTitle={pushTarget.title}
          noteBody={`# ${pushTarget.title}\n\nSummary: ${pushTarget.summary}\n\n${pushTarget.decisions.map((d) => `Decision: ${d}`).join("\n")}\n\n${pushTarget.transcript}`}
          enterprise={enterprise}
          onClose={() => setPushTarget(null)}
          onPushed={onRefresh}
          say={say}
        />
      ) : null}
    </div>
  );
}
