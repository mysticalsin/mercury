import {
  CheckSquare,
  CloudUpload,
  Mic,
  MicOff,
  Plus,
  Trash2,
  Upload,
  Users,
} from "lucide-react";
import { type ChangeEvent, useEffect, useRef, useState } from "react";
import {
  client,
  type EnterpriseStatus,
  type MeetingRecord,
  type VaultOverview,
} from "../api/client";
import { EnterprisePushModal } from "./EnterprisePushModal";

interface MeetingsViewProps {
  overview: VaultOverview;
  enterprise: EnterpriseStatus | null;
  onRefresh: () => void;
  say: (msg: string) => void;
}

interface SpeechRecognitionLike {
  continuous: boolean;
  interimResults: boolean;
  lang: string;
  onresult: ((ev: { results: ArrayLike<{ 0: { transcript: string }; isFinal: boolean }> }) => void) | null;
  onerror: ((ev: { error: string }) => void) | null;
  onend: (() => void) | null;
  start: () => void;
  stop: () => void;
}

export function MeetingsView({ overview, enterprise, onRefresh, say }: MeetingsViewProps) {
  const [selectedId, setSelectedId] = useState<string | null>(overview.meetings[0]?.id ?? null);
  const [creating, setCreating] = useState(overview.meetings.length === 0);

  const [title, setTitle] = useState("");
  const [department, setDepartment] = useState("");
  const [attendeesText, setAttendeesText] = useState("");
  const [transcript, setTranscript] = useState("");
  const [recording, setRecording] = useState(false);
  const [elapsedSec, setElapsedSec] = useState(0);
  const [saving, setSaving] = useState(false);
  const [pushTarget, setPushTarget] = useState<MeetingRecord | null>(null);

  const recRef = useRef<SpeechRecognitionLike | null>(null);
  const timerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      recRef.current?.stop();
      if (timerRef.current) window.clearInterval(timerRef.current);
    };
  }, []);

  const active = overview.meetings.find((m) => m.id === selectedId) ?? overview.meetings[0] ?? null;

  const toggleRecording = () => {
    if (recording) {
      recRef.current?.stop();
      setRecording(false);
      if (timerRef.current) window.clearInterval(timerRef.current);
      say("Stopped live dictation.");
      return;
    }
    const w = window as unknown as {
      SpeechRecognition?: new () => SpeechRecognitionLike;
      webkitSpeechRecognition?: new () => SpeechRecognitionLike;
    };
    const Ctor = w.SpeechRecognition ?? w.webkitSpeechRecognition;
    if (!Ctor) {
      say("Live microphone speech recognition is unavailable in this webview; paste or upload a transcript instead.");
      return;
    }
    const rec = new Ctor();
    rec.continuous = true;
    rec.interimResults = false;
    rec.lang = "en-US";
    rec.onresult = (ev) => {
      let chunk = "";
      for (let i = 0; i < ev.results.length; i++) {
        if (ev.results[i].isFinal) {
          chunk += `${ev.results[i][0].transcript.trim()}\n`;
        }
      }
      if (chunk) {
        setTranscript((prev) => `${prev}${prev && !prev.endsWith("\n") ? "\n" : ""}${chunk}`);
      }
    };
    rec.onerror = (ev) => {
      setRecording(false);
      if (timerRef.current) window.clearInterval(timerRef.current);
      say(`Microphone note: ${ev.error}`);
    };
    rec.onend = () => {
      setRecording(false);
      if (timerRef.current) window.clearInterval(timerRef.current);
    };
    recRef.current = rec;
    setElapsedSec(0);
    setRecording(true);
    timerRef.current = window.setInterval(() => setElapsedSec((s) => s + 1), 1000);
    rec.start();
    say("Recording live meeting transcript locally...");
  };

  const uploadTranscriptFile = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      const text = await file.text();
      setTranscript(text);
      if (!title.trim()) setTitle(file.name.replace(/\.[^.]+$/, ""));
      say(`Loaded transcript from ${file.name}.`);
    } catch {
      say("Could not read transcript file.");
    } finally {
      e.target.value = "";
    }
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
        durationMinutes: Math.max(5, Math.round(elapsedSec / 60) || 30),
      });
      setTitle("");
      setDepartment("");
      setAttendeesText("");
      setTranscript("");
      setCreating(false);
      setSelectedId(res.meeting.id);
      say(
        `Saved meeting "${res.meeting.title}" (${res.meeting.decisions.length} decisions, ${res.meeting.actionItems.length} action items).`,
      );
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save meeting.");
    } finally {
      setSaving(false);
    }
  };

  const actionsToTasks = async (id: string) => {
    try {
      const res = await client.meetingActionsToTasks(id);
      say(`Created ${res.createdCount} local task(s) from meeting action items.`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not convert action items.");
    }
  };

  const deleteMeeting = async (id: string) => {
    try {
      await client.deleteMeeting(id);
      setSelectedId(null);
      say("Deleted meeting note.");
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not delete meeting.");
    }
  };

  return (
    <div className="notes-split" style={{ gridTemplateColumns: "280px minmax(0, 1fr)" }} data-testid="lb-meetings-view">
      {/* Left list of meetings */}
      <aside className="panel-card">
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
          <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 16 }}>
            Meetings ({overview.meetings.length})
          </h2>
          <button
            type="button"
            className="btn pousse sm"
            onClick={() => setCreating(true)}
            data-testid="lb-new-meeting-btn"
          >
            <Plus size={13} /> Record / New
          </button>
        </div>

        <ul className="item-list" style={{ overflowY: "auto" }}>
          {overview.meetings.map((m) => (
            <li key={m.id}>
              <button
                type="button"
                className="item-row"
                style={{
                  width: "100%",
                  textAlign: "left",
                  cursor: "pointer",
                  flexDirection: "column",
                  gap: 4,
                  borderColor: !creating && active?.id === m.id ? "var(--averse)" : undefined,
                }}
                onClick={() => {
                  setCreating(false);
                  setSelectedId(m.id);
                }}
              >
                <strong style={{ fontSize: 13 }}>{m.title}</strong>
                <div style={{ fontSize: 11, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
                  {m.date} · {m.decisions.length} dec · {m.actionItems.length} actions
                </div>
              </button>
            </li>
          ))}
        </ul>
      </aside>

      {/* Right pane: Recorder / Composer OR Structured Meeting View */}
      <section className="panel-card">
        {creating || !active ? (
          <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: 8 }}>
              <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 18 }}>
                Record or Analyze Meeting
              </h2>
              <div style={{ display: "flex", gap: 8 }}>
                <button
                  type="button"
                  className={`btn sm ${recording ? "danger" : "pousse"}`}
                  onClick={toggleRecording}
                >
                  {recording ? <MicOff size={13} /> : <Mic size={13} />}
                  {recording ? `Stop (${elapsedSec}s)` : "Live Mic Dictate"}
                </button>
                <label className="btn sm" style={{ cursor: "pointer" }}>
                  <Upload size={13} /> Upload .txt / .vtt / .md
                  <input type="file" accept=".txt,.md,.vtt,.srt" onChange={uploadTranscriptFile} hidden />
                </label>
              </div>
            </div>

            <div style={{ display: "grid", gridTemplateColumns: "1.4fr 1fr 1fr", gap: 8 }}>
              <input
                type="text"
                className="input"
                placeholder="Meeting title (e.g. Solara Wind Bid Review)"
                value={title}
                onChange={(e) => setTitle(e.target.value)}
                data-testid="lb-meeting-title-input"
              />
              <input
                type="text"
                className="input"
                placeholder="Department (Bid, Engineering...)"
                value={department}
                onChange={(e) => setDepartment(e.target.value)}
              />
              <input
                type="text"
                className="input"
                placeholder="Attendees (comma separated)"
                value={attendeesText}
                onChange={(e) => setAttendeesText(e.target.value)}
              />
            </div>

            <textarea
              className="textarea"
              style={{ minHeight: 280, fontFamily: "var(--font-mono)", fontSize: 13 }}
              placeholder={
                "Paste meeting transcript or dictate live...\nExample:\nAccount: Solara Wind BV\nDecision: Approve 48h DORA incident SLA.\nAction: @claire will send the final redline by 2026-12-28.\nRisk: German legal review could delay signing."
              }
              value={transcript}
              onChange={(e) => setTranscript(e.target.value)}
              data-testid="lb-meeting-transcript-input"
            />

            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
              {active ? (
                <button type="button" className="btn ghost sm" onClick={() => setCreating(false)}>
                  Cancel
                </button>
              ) : null}
              <button
                type="button"
                className="btn primary"
                disabled={saving || !title.trim() || !transcript.trim()}
                onClick={() => void saveMeeting()}
                data-testid="lb-meeting-save-btn"
              >
                {saving ? "Extracting..." : "Extract Summary, Decisions & Actions"}
              </button>
            </div>
          </div>
        ) : (
          <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-start", gap: 10, flexWrap: "wrap" }}>
              <div>
                <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 20 }}>
                  {active.title}
                </h2>
                <div style={{ fontSize: 12, color: "var(--ink-muted)", fontFamily: "var(--font-mono)", marginTop: 3 }}>
                  {active.date} · {active.durationMinutes} min{active.department ? ` · ${active.department}` : ""}
                </div>
              </div>
              <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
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
                      say("Sign in to Rain Enterprise from Enterprise Gateway first.");
                      return;
                    }
                    setPushTarget(active);
                  }}
                >
                  <CloudUpload size={13} /> Push to Department Brain
                </button>
                <button type="button" className="btn ghost sm" onClick={() => void deleteMeeting(active.id)}>
                  <Trash2 size={13} />
                </button>
              </div>
            </div>

            <div className="item-row" style={{ flexDirection: "column", gap: 6 }}>
              <strong style={{ fontSize: 12.5 }}>Executive Summary</strong>
              <p style={{ margin: 0, fontSize: 13.5 }}>{active.summary}</p>
            </div>

            {active.attendees.length > 0 ? (
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                <Users size={14} />
                {active.attendees.map((a) => (
                  <span key={a} className="chip">{a}</span>
                ))}
              </div>
            ) : null}

            <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 12 }}>
              <div className="panel-card" style={{ padding: 12 }}>
                <strong style={{ fontSize: 13 }}>Decisions ({active.decisions.length})</strong>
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

              <div className="panel-card" style={{ padding: 12 }}>
                <strong style={{ fontSize: 13 }}>Action Items ({active.actionItems.length})</strong>
                {active.actionItems.length === 0 ? (
                  <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>None extracted.</span>
                ) : (
                  <ul className="item-list">
                    {active.actionItems.map((a, i) => (
                      <li key={i} className="item-row" style={{ fontSize: 12.5, flexDirection: "column", gap: 4 }}>
                        <span>{a.text}</span>
                        <div style={{ display: "flex", gap: 6 }}>
                          {a.owner ? <span className="chip pousse">@{a.owner}</span> : null}
                          {a.due ? <span className="chip">{a.due}</span> : null}
                        </div>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            </div>

            {active.ontologyCandidates.length > 0 ? (
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                <strong style={{ fontSize: 12 }}>Enterprise Ontology Candidates:</strong>
                {active.ontologyCandidates.map((c, i) => (
                  <span key={i} className="chip pousse">{c.typeId}: {c.title}</span>
                ))}
              </div>
            ) : null}

            <div>
              <strong style={{ fontSize: 12.5, display: "block", marginBottom: 6 }}>Raw Transcript</strong>
              <pre className="code-block" style={{ maxHeight: 220 }}>{active.transcript}</pre>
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
