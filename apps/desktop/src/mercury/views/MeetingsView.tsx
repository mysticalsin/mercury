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
import { offered } from "../../place";
import { keepOpen } from "../agenda";
import { listen, type Listening } from "../audio";
import { locate, takeMark } from "../../mark";
import { dropGone, useKept } from "../kept";
import { files, recorder, useRecorder } from "../recorder";
import { count, plain } from "../words";
import { EnterprisePushModal } from "./EnterprisePushModal";
import { hasDepartmentServer } from "../department";
import { SendToCompany } from "../components/SendToCompany";
import { draftOf, MeetingEdit } from "./MeetingEdit";
import { AfterCall, SharedLeft } from "./AfterCall";
import { BeforeCall } from "./BeforeCall";
import { filtered, MeetingFilters, NO_FILTERS, Promises, Series } from "./MeetingLists";
import { DeleteMeeting, KeepSettings, LockedMeetings, LockMeeting, Spoken } from "./MeetingKeep";
import type { Host } from "../Section";
import { Minutes } from "./Minutes";
import { ReadAloud } from "./ReadAloud";
import { Recorder } from "./Recorder";

const TEXT_FILE = /\.(txt|md|vtt|srt|docx)$/i;

interface MeetingsViewProps {
  overview: VaultOverview;
  enterprise: EnterpriseStatus | null;
  onSetupSpeech: () => void;
  openId?: string | null;
  /** Puts the chosen meeting in the address, or takes it out. */
  onOpen?: (id: string | null) => void;
  onRefresh: () => void;
  say: (msg: string) => void;
  /** Opens a conversation about one meeting. */
  onAsk?: (id: string) => void;
  /** Opens where the model of the second brain is chosen. */
  onModels?: () => void;
  host?: Host;
}

const SAMPLE_TRANSCRIPT = `Attendees: Alex, Sam, Robin
Alex: We looked at the plan and dates for the office move.
Decision: Move the team in two groups.
Decision: Keep the current meeting rooms until the second group has moved.
Action: @alex will send the new plan by Friday.
Action: @sam will book the movers.
Risk: The network may not be ready for the first group.`;

const show = (mark: HTMLElement | null) => mark?.scrollIntoView?.({ block: "nearest" });

/** `text` with the cited passage, or the first of its lines that stands here, marked. */
function Marked({ text, passage }: { text: string; passage: string }) {
  const lines = passage.split("\n").map((line) => line.trim()).filter((line) => line.length > 3);
  const at = passage ? [passage, ...lines].map((words) => locate(text, words)).find(Boolean) : null;
  if (!at) return <>{text}</>;
  return (
    <>
      {text.slice(0, at[0])}
      <mark ref={show}>{text.slice(at[0], at[1])}</mark>
      {text.slice(at[1])}
    </>
  );
}

function formatTimer(sec: number): string {
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

export function MeetingsView({ overview, enterprise, onSetupSpeech, openId = null, onOpen, onRefresh, say, onAsk, onModels, host }: MeetingsViewProps) {
  const [filters, setFilters] = useState(NO_FILTERS);
  const [deleting, setDeleting] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(openId ?? overview.meetings[0]?.id ?? null);
  const [title, setTitle] = useKept("meeting.title");
  const [department, setDepartment] = useKept("meeting.department");
  const [attendeesText, setAttendeesText] = useKept("meeting.attendees");
  const [transcript, setTranscript] = useKept("meeting.transcript");
  const [form, setForm] = useKept("meeting.form");
  const [agenda, setAgenda] = useKept("meeting.agenda");
  const creating = form === "open" || overview.meetings.length === 0;
  const setCreating = (on: boolean) => setForm(on ? "open" : "");
  const [recording, setRecording] = useState(false);
  const [elapsedSec, setElapsedSec] = useState(0);
  const [saving, setSaving] = useState(false);
  const [showTranscript, setShowTranscript] = useState(true);
  const [pushTarget, setPushTarget] = useState<MeetingRecord | null>(null);
  const detail = useRef<HTMLElement>(null);

  const dictation = useRef<Listening | null>(null);
  const starting = useRef(false);
  const alive = useRef(true);
  const timerRef = useRef<number | null>(null);
  // Seconds dictated into the words now in the form. It is the length of the note they become.
  const dictated = useRef(0);
  // A save that ends after the person left must not rewrite the address of another page.
  const address = (id: string | null) => {
    if (alive.current) onOpen?.(id);
  };
  const choose = (id: string | null) => {
    setSelectedId(id);
    address(id);
  };
  // An address that names a meeting would close the new form when the page is opened from it again.
  const startNew = () => {
    setCreating(true);
    address(null);
  };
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
    choose(saved.id);
    setCreating(false);
    say(saved.message);
    onRefresh();
  }, [saved]);

  const listed = filtered(overview.meetings, filters);
  const open = (id: string) => {
    setCreating(false);
    choose(id);
    // In a narrow window the note stands below the list.
    requestAnimationFrame(() => detail.current?.scrollIntoView?.({ block: "start" }));
  };
  const correctSeries = async (of: MeetingRecord, series: string) => {
    try {
      await client.updateMeeting(of.id, { series, version: of.version });
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save the series");
    }
  };

  const active = overview.meetings.find((m) => m.id === selectedId) ?? overview.meetings[0] ?? null;

  const [draft, setDraft] = useKept(`meeting.edit.${active?.id ?? ""}`);
  // What was typed for a meeting that is locked or gone is not kept.
  useEffect(() => {
    dropGone("meeting.edit.", overview.meetings.map((m) => m.id));
  }, [overview.meetings]);

  // A citation that opened this meeting: its passage is marked wherever its lines stand.
  const [cited, setCited] = useState<{ id: string; passage: string } | null>(null);
  useEffect(() => {
    const passage = active ? takeMark(active.id) : "";
    if (active && passage) setCited({ id: active.id, passage });
  }, [active?.id]);
  const passage = cited?.id === active?.id ? (cited?.passage ?? "") : "";
  // Decisions, actions and risks have their own lists above.
  const also = active?.ontologyCandidates.filter((c) => !["decision", "action", "risk"].includes(c.typeId)) ?? [];
  /** The meeting whose new minutes wait for a yes. They stand first then, and under the note otherwise. */
  const [waits, setWaits] = useState("");
  const minutes = active ? (
    <Minutes
      key={active.id}
      meeting={active}
      say={say}
      onSaved={onRefresh}
      onModels={onModels}
      onWaits={(there) => setWaits(there ? active.id : "")}
    />
  ) : null;
  const marked = (text: string) => <Marked text={text} passage={passage} />;

  const addWords = (words: string) =>
    setTranscript((prev) => `${prev}${prev && !prev.endsWith("\n") ? "\n" : ""}${words}\n`);

  const toggleRecording = async () => {
    try {
      if (recording) {
        await finish();
        say("Dictation stopped");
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
      timerRef.current = window.setInterval(() => {
        dictated.current += 1;
        setElapsedSec((s) => s + 1);
      }, 1000);
      say("Listening. Speech is turned into text on this computer.");
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not start dictation");
    } finally {
      starting.current = false;
    }
  };

  const loadTranscriptFile = async (file: File) => {
    try {
      const text = /\.docx$/i.test(file.name)
        ? (await client.wordsOfDocument(new Uint8Array(await file.arrayBuffer()))).text
        : await file.text();
      if (!text.trim()) return say(`${file.name} has no words in it`);
      // Captions are only read as captions at the top, so they cannot follow typed notes.
      if (transcript.trim() && /^\uFEFF?WEBVTT|-->/.test(text)) {
        return say("Save or empty your typed notes first. A caption file has to be added on its own.");
      }
      // Into an empty box it comes as it is. Otherwise it goes below what is there.
      if (transcript.trim()) addWords(text.trimEnd());
      else {
        dictated.current = 0;
        setTranscript(text);
      }
      if (!title.trim()) setTitle(file.name.replace(/\.[^.]+$/, ""));
      say(`Loaded transcript from ${file.name}`);
    } catch {
      say("Could not read the transcript file");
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
      startNew();
      await loadTranscriptFile(text);
    }
    const media = dropped.filter((file) => !TEXT_FILE.test(file.name));
    // Turning sound into text needs the computer Mercury runs on.
    if (media.length && !offered("dictation")) return say("A server cannot turn sound into text. Add a transcript instead.");
    if (media.length && (await files.add(media)) === "no-model") onSetupSpeech();
  };

  const loadSample = () => {
    if (transcript.trim()) return say("Save or empty your typed notes first, then try the sample.");
    dictated.current = 0;
    setTitle("Sample: office move");
    setDepartment("Operations");
    setAttendeesText("Alex, Sam, Robin");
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
        durationMinutes: dictated.current ? Math.max(1, Math.round(dictated.current / 60)) : undefined,
      });
      // The note is saved already. An agenda that could not be added to it stays here.
      await keepOpen(res.meeting, agenda).then(
        () => setAgenda(""),
        () => {},
      );
      setTitle("");
      setDepartment("");
      setAttendeesText("");
      setTranscript("");
      dictated.current = 0;
      setCreating(false);
      choose(res.meeting.id);
      say(
        `Saved "${res.meeting.title}" with ${count(res.meeting.decisions.length, "decision")}, ${count(res.meeting.actionItems.length, "action")} and ${count(res.meeting.risks.length, "risk")}`,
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
      say(`Added ${count(res.createdCount, "task")} from the meeting actions`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not add the tasks");
    }
  };

  /** The day a phrase such as "by Friday" means is written down only on the person's word. */
  const confirmDay = async (of: MeetingRecord, at: number) => {
    try {
      await client.updateMeeting(of.id, {
        actionItems: of.actionItems.map((a, i) => ({ text: i === at ? `${a.text} (due ${a.dueDay})` : a.text, done: a.done })),
        version: of.version,
      });
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save the day");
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
          <h2 className="panel-title">
            Meetings ({listed.length < overview.meetings.length ? `${listed.length} of ` : ""}
            {overview.meetings.length})
          </h2>
          {!creating ? (
            <button
              type="button"
              className="btn pousse sm"
              onClick={startNew}
              data-testid="lb-new-meeting-btn"
            >
              <Plus size={13} /> New
            </button>
          ) : (
            <span className="chip pousse">{recording ? "Recording" : "New meeting"}</span>
          )}
        </div>

        <LockedMeetings revision={overview} say={say} onChanged={onRefresh} />
        <KeepSettings say={say} />
        {overview.meetings.length === 0 ? (
          <div className="empty-state" style={{ padding: "28px 12px" }}>
            <Mic size={22} />
            <h3>No meetings saved yet</h3>
            <p>
              {offered("dictation") ? "Record a meeting, add a sound file or a transcript" : "Add a transcript"}, or try
              the sample. Mercury picks out decisions, actions and risks.
            </p>
            {transcript.trim() ? null : (
              <button type="button" className="btn sm" onClick={loadSample}>
                <FileText size={12} /> Try a sample
              </button>
            )}
          </div>
        ) : (
          <div style={{ display: "flex", flexDirection: "column", gap: 6, overflowY: "auto", flex: 1 }}>
            <MeetingFilters meetings={overview.meetings} filters={filters} onChange={setFilters} />
            <Promises meetings={listed} onOpen={open} />
            {listed.length === 0 ? <p className="mind-note">No meeting matches.</p> : null}
            {listed.map((m) => (
              <button
                key={m.id}
                type="button"
                className={`note-list-card ${!creating && active?.id === m.id ? "selected" : ""}`}
                onClick={() => open(m.id)}
              >
                <span className="note-list-title">{m.title}</span>
                {m.summary ? <span className="note-list-excerpt">{m.summary}</span> : null}
                <span className="note-list-meta">
                  <span>{m.date}</span>
                  <span>·</span>
                  <span>{count(m.decisions.length, "decision")}</span>
                  <span>·</span>
                  <span>{count(m.actionItems.length, "action")}</span>
                  {m.risks.length > 0 ? (
                    <>
                      <span>·</span>
                      <span>{count(m.risks.length, "risk")}</span>
                    </>
                  ) : null}
                </span>
              </button>
            ))}
          </div>
        )}
        <SharedLeft key={overview.meetings.length} host={host} say={say} />
      </aside>

      {/* Right pane: Composer OR Structured Intelligence Detail */}
      <section ref={detail} className="panel-card" style={{ padding: 18 }}>
        {offered("dictation") ? <Recorder dictating={recording} onSetupSpeech={onSetupSpeech} say={say} /> : null}
        {creating || !active ? (
          <div style={{ display: "flex", flexDirection: "column", gap: 14, flex: "1 0 auto" }}>
            <div className="panel-head">
              <div>
                <h1 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 19, fontWeight: 600 }}>
                  {offered("dictation") ? "Record or add a meeting" : "Add a meeting"}
                </h1>
                <p style={{ margin: "3px 0 0", fontSize: 12.5, color: "var(--ink-muted)" }}>
                  Decisions, actions and risks are found {offered("dictation") ? "on this computer" : "on the server"}. Secrets are removed before saving.
                </p>
              </div>
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                {offered("dictation") ? (
                  <button
                    type="button"
                    className={`btn sm ${recording ? "danger" : "pousse"}`}
                    onClick={() => void toggleRecording()}
                    disabled={meeting.phase !== "idle"}
                  >
                    {recording ? <MicOff size={13} /> : <Mic size={13} />}
                    {recording ? `Stop (${formatTimer(elapsedSec)})` : "Live Dictate"}
                  </button>
                ) : null}
                <label className="btn sm" style={{ cursor: "pointer" }}>
                  <Upload size={13} /> Add transcript file
                  <input type="file" accept=".txt,.md,.vtt,.srt,.docx" onChange={uploadTranscriptFile} className="file-input" />
                </label>
                {transcript.trim() ? null : (
                  <button type="button" className="btn sm" onClick={loadSample}>
                    Use sample
                  </button>
                )}
              </div>
            </div>

            <BeforeCall
              title={title}
              people={attendeesText.split(",").map((s) => s.trim()).filter(Boolean)}
              onTitle={setTitle}
              onPerson={(name) => setAttendeesText((now) => (now.trim() ? `${now.replace(/,\s*$/, "")}, ${name}` : name))}
              onMeeting={(id) => {
                setCreating(false);
                choose(id);
              }}
              host={host}
              say={say}
            />

            <div className="fields">
              <label className="field">
                <span className="field-label">Meeting title</span>
                <input
                  type="text"
                  className="input"
                  placeholder="e.g. Weekly team meeting"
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
                  placeholder="e.g. Operations"
                  value={department}
                  onChange={(e) => setDepartment(e.target.value)}
                />
              </label>
              <label className="field">
                <span className="field-label">Attendees</span>
                <input
                  type="text"
                  className="input"
                  placeholder="Names separated by commas"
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
                  "Paste a transcript or dictate your notes.\nLines like these are picked out:\nDecision: We start on Monday.\nAction: @alex will send the plan by Friday.\nRisk: The room may not be free."
                }
                value={transcript}
                onChange={(e) => {
                  if (!e.target.value.trim()) dictated.current = 0;
                  setTranscript(e.target.value);
                }}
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
                    if (active) choose(active.id);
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
                {saving ? "Saving…" : "Save and find decisions and actions"}
              </button>
            </div>
          </div>
        ) : draft ? (
          <MeetingEdit
            key={active.id}
            meeting={active}
            draft={draft}
            onDraft={setDraft}
            say={say}
            onCancel={() => setDraft("")}
            onSaved={() => {
              setDraft("");
              onRefresh();
            }}
          />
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
                    <CheckSquare size={13} /> Add actions to Tasks
                  </button>
                ) : null}
                {onAsk ? (
                  <button type="button" className="btn sm" onClick={() => onAsk(active.id)}>
                    Ask this meeting
                  </button>
                ) : null}
                <LockMeeting
                  key={`lock-${active.id}`}
                  meeting={active}
                  say={say}
                  onDone={() => {
                    choose(null);
                    onRefresh();
                  }}
                />
                <button type="button" className="btn sm" onClick={() => setDraft(draftOf(active))}>
                  Edit
                </button>
                <SendToCompany
                  kind="meeting"
                  id={active.id}
                  old={
                    hasDepartmentServer(enterprise) ? (
                      <button
                        type="button"
                        className="btn pousse sm"
                        onClick={() => {
                          if (!enterprise?.connected) {
                            say("Connect Enterprise Brain first");
                            return;
                          }
                          setPushTarget(active);
                        }}
                      >
                        <CloudUpload size={13} /> Send to department
                      </button>
                    ) : null
                  }
                />
                <ReadAloud
                  key={active.id}
                  say={say}
                  text={[active.title, active.summary, ...active.decisions.map((d) => `Decision: ${d}`), ...active.actionItems.map((a) => `${a.done ? "Done" : "To do"}: ${a.text}`)].join("\n")}
                />
                <button
                  type="button"
                  className="btn ghost sm icon-only"
                  onClick={() => setDeleting(active.id)}
                  aria-label="Delete meeting"
                >
                  <Trash2 size={13} />
                </button>
              </div>
            </div>

            {deleting === active.id ? (
              <DeleteMeeting
                meeting={active}
                host={host}
                say={say}
                onCancel={() => setDeleting("")}
                onDone={(gone) => {
                  setDeleting("");
                  if (gone) choose(null);
                  onRefresh();
                }}
              />
            ) : null}

            {waits === active.id ? minutes : null}

            {active.summary ? (
              <div className="item-row" style={{ flexDirection: "column", gap: 6, padding: "12px 14px" }}>
                <span style={{ fontSize: 12, fontWeight: 600, color: "var(--ink-secondary)" }}>
                  Summary
                </span>
                <p style={{ margin: 0, fontSize: 13.5, lineHeight: 1.55 }}>{marked(active.summary)}</p>
              </div>
            ) : null}

            {active.attendees.length > 0 ? (
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                <Users size={14} style={{ color: "var(--ink-muted)" }} />
                {active.attendees.map((a) => (
                  <span key={a} className="chip">{a}</span>
                ))}
              </div>
            ) : null}

            <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(min(260px, 100%), 1fr))", gap: 12 }}>
              <div className="panel-card" style={{ padding: 12, gap: 8 }}>
                <span style={{ fontSize: 13, fontWeight: 600 }}>Decisions ({active.decisions.length})</span>
                {active.decisions.length === 0 ? (
                  <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>None found.</span>
                ) : (
                  <ul className="item-list">
                    {active.decisions.map((d, i) => (
                      <li key={i} className="item-row" style={{ fontSize: 12.5 }}>{marked(d)}</li>
                    ))}
                  </ul>
                )}
              </div>

              <div className="panel-card" style={{ padding: 12, gap: 8 }}>
                <span style={{ fontSize: 13, fontWeight: 600 }}>Actions ({active.actionItems.length})</span>
                {active.actionItems.length === 0 ? (
                  <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>None found.</span>
                ) : (
                  <ul className="item-list">
                    {active.actionItems.map((a, i) => (
                      <li key={i} className="item-row" style={{ fontSize: 12.5, flexDirection: "column", gap: 5 }}>
                        <span>{marked(a.text)}</span>
                        <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                          {a.owner ? <span className="chip pousse">{a.owner === "You" ? "Yours" : `@${a.owner}`}</span> : null}
                          {a.due ? <span className="chip">due {a.due}</span> : null}
                          {a.done ? <span className="chip">done</span> : null}
                          {a.dueDay && !a.done ? (
                            <button type="button" className="btn ghost sm" onClick={() => void confirmDay(active, i)}>
                              Confirm {a.dueDay}
                            </button>
                          ) : null}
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
                  <AlertTriangle size={14} /> Risks ({active.risks.length})
                </span>
                <ul className="item-list">
                  {active.risks.map((r, i) => (
                    <li key={i} className="item-row" style={{ fontSize: 12.5 }}>{marked(r)}</li>
                  ))}
                </ul>
              </div>
            ) : null}

            {active.questions?.length ? (
              <div className="panel-card" style={{ padding: 12, gap: 8 }}>
                <span style={{ fontSize: 13, fontWeight: 600 }}>Open questions ({active.questions.length})</span>
                <ul className="item-list">
                  {active.questions.map((q, i) => (
                    <li key={i} className="item-row" style={{ fontSize: 12.5 }}>{q}</li>
                  ))}
                </ul>
              </div>
            ) : null}

            {active.templateSections?.map((section) => (
              <div key={section.title} className="panel-card" style={{ padding: 12, gap: 8 }} role="group" aria-label={section.title}>
                <span style={{ fontSize: 13, fontWeight: 600 }}>{section.title}</span>
                <ul className="item-list">
                  {section.lines.map((line, i) => (
                    <li key={i} className="item-row" style={{ fontSize: 12.5 }}>{line}</li>
                  ))}
                </ul>
              </div>
            ))}

            {also.length > 0 ? (
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                <span style={{ fontSize: 12, fontWeight: 500, color: "var(--ink-muted)" }}>
                  Also found:
                </span>
                {also.map((c, i) => (
                  <span
                    key={i}
                    className="chip pousse"
                    style={{ whiteSpace: "normal", maxWidth: "100%" }}
                    title={`${plain(c.typeId)}: ${c.title}`}
                  >
                    {plain(c.typeId)}: {c.title}
                  </span>
                ))}
              </div>
            ) : null}

            {waits === active.id ? null : minutes}
            <AfterCall key={`after ${active.id}`} meeting={active} host={host} say={say} />
            <Series
              key={`series-${active.id}-${active.series ?? ""}`}
              meeting={active}
              meetings={overview.meetings}
              onOpen={open}
              onCorrect={(series) => void correctSeries(active, series)}
            />

            <div>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 6 }}>
                <span style={{ fontSize: 12.5, fontWeight: 600, color: "var(--ink-secondary)" }}>
                  Transcript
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
                offered("dictation") ? (
                  <Spoken meeting={active} passage={passage} say={say} plain={marked(active.transcript)} />
                ) : (
                  <pre className="code-block" style={{ maxHeight: 220 }}>{marked(active.transcript)}</pre>
                )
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
