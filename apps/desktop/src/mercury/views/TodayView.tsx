import { useKept } from "../kept";
import {
  ArrowRight,
  CheckCircle2,
  Circle,
  FileText,
  Sparkles,
  Upload,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { client, type VaultOverview } from "../api/client";
import { NeuralBrainCanvas } from "../components/NeuralBrainCanvas";
import type { BrainMotionMode, Place } from "../places";
import type { Host } from "../Section";
import type { OneTask } from "./TasksBoard";

interface TodayViewProps {
  overview: VaultOverview;
  motionMode: BrainMotionMode;
  onOpenNote: (noteId: string) => void;
  onNavigate: (place: Place) => void;
  onAskMind: (prompt: string) => void;
  onRefresh: () => void;
  say: (msg: string) => void;
  host?: Host;
}

const CAPTURE_CHARS = 50_000;

function greeting(): string {
  const hour = new Date().getHours();
  if (hour < 12) return "Good morning";
  if (hour < 18) return "Good afternoon";
  return "Good evening";
}

export function TodayView({
  overview,
  motionMode,
  onOpenNote,
  onNavigate,
  onAskMind,
  onRefresh,
  say,
  host,
}: TodayViewProps) {
  const [capture, setCapture] = useKept("today.capture");
  const [captureKind, setCaptureKind] = useState<"note" | "task" | "ask">("note");
  const [busy, setBusy] = useState(false);

  // Task files, plus the checkboxes of notes, meeting actions and database to-dos that the Tasks tab shows.
  const fileTasks = useMemo<OneTask[]>(
    () =>
      overview.tasks.map((t) => ({
        key: t.id,
        from: "task",
        title: t.title,
        done: t.status === "done" || t.status === "cancelled",
        status: t.status,
        due: t.due ?? "",
        owner: "",
        source: t.id,
        sourceTitle: "",
        version: "",
      })),
    [overview.tasks],
  );
  const [elsewhere, setElsewhere] = useState<OneTask[]>([]);
  const [read, setRead] = useState(0);
  useEffect(() => {
    let current = true;
    host?.tasks?.().then(
      (all) => current && setElsewhere(all.filter((t) => t.from !== "task")),
      (ex) => say(ex instanceof Error ? ex.message : "Could not read every task"),
    );
    return () => void (current = false);
  }, [host, overview, read, say]);
  const openTasks = useMemo(
    () => (host?.tasks ? [...fileTasks, ...elsewhere] : fileTasks).filter((t) => !t.done && t.status !== "cancelled"),
    [fileTasks, elsewhere, host],
  );
  const recentNotes = useMemo(
    () =>
      overview.notes
        .filter((n) => !n.locked)
        .slice()
        .sort((a, b) => b.updated.localeCompare(a.updated))
        .slice(0, 6),
    [overview.notes],
  );

  const submitCapture = async (e: React.FormEvent) => {
    e.preventDefault();
    const text = capture.trim();
    if (!text || busy) return;
    if (captureKind === "ask") {
      setCapture("");
      onAskMind(text);
      return;
    }
    setBusy(true);
    try {
      if (captureKind === "task") {
        await client.createTask({ title: text, priority: "medium" });
        say("Added to To-dos");
      } else {
        const firstLine = text.split("\n")[0].slice(0, 72);
        await client.upsertNote({ title: firstLine, body: text, folder: "Notes", tags: ["today"] });
        say("Saved note to your vault");
      }
      setCapture("");
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save capture.");
    } finally {
      setBusy(false);
    }
  };

  const toggleTask = async (task: OneTask) => {
    // A promise made to you ends with a follow up, not with a tick, and the server refuses "done" for it.
    if (task.fixed) return;
    try {
      if (task.from === "task" || !host?.setTask) {
        await client.patchTask(task.source, { status: task.status === "done" ? "todo" : "done" });
      } else {
        await host.setTask({ key: task.key, version: task.version, status: "done" });
      }
      setRead((n) => n + 1);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not update task.");
    }
  };

  const handleDropFiles = useCallback(
    async (files: FileList) => {
      const all = Array.from(files);
      const batch = all.slice(0, 5);
      const skipped = all.length - batch.length;
      let count = 0;
      const failed: string[] = [];
      for (const file of batch) {
        // Only text becomes a note here. Other files go through the Drop Orb.
        if (!file.type.startsWith("text/") && !/\.(md|markdown|txt)$/i.test(file.name)) {
          failed.push(`"${file.name}" is not a text file (use Drop to keep it)`);
          continue;
        }
        try {
          const text = await file.text();
          if (text.length > CAPTURE_CHARS) {
            failed.push(`"${file.name}" is ${text.length.toLocaleString("en-US")} characters (Today saves up to ${CAPTURE_CHARS.toLocaleString("en-US")}, so nothing was saved; split it or add it in Notes Studio)`);
            continue;
          }
          await client.upsertNote({
            title: file.name.replace(/\.[^.]+$/, "") || "Captured note",
            body: text || `Dropped file: ${file.name}`,
            folder: "Notes",
            tags: ["captured"],
          });
          count += 1;
        } catch (ex) {
          const reason = ex instanceof Error && ex.message ? ex.message : "could not be saved";
          failed.push(`"${file.name}" (${reason})`);
        }
      }
      if (skipped > 0) {
        failed.push(`${skipped} extra ${skipped === 1 ? "file was" : "files were"} skipped (Today saves up to 5 files per drop)`);
      }
      if (count > 0 && failed.length > 0) {
        say(`Captured ${count} ${count === 1 ? "file" : "files"} into Mercury Brain, but failed: ${failed.join("; ")}.`);
        onRefresh();
      } else if (count > 0) {
        say(`Captured ${count} ${count === 1 ? "file" : "files"} into Mercury Brain`);
        onRefresh();
      } else if (failed.length > 0) {
        say(`Could not save dropped ${failed.length === 1 ? "file" : "files"}: ${failed.join("; ")}.`);
      }
    },
    [onRefresh, say],
  );

  const brief = overview.insights;

  return (
    <div className="today-stage" data-testid="lb-today-view">
      <div className="today-hero">
        <div
          className="today-orb-wrap"
          role="button"
          tabIndex={0}
          aria-label="Open Mercury Brain or drop files to capture"
          onClick={() => onNavigate("brain")}
          onDragOver={(e) => e.preventDefault()}
          onDrop={(e) => {
            e.preventDefault();
            void handleDropFiles(e.dataTransfer.files);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              onNavigate("brain");
            }
          }}
        >
          <NeuralBrainCanvas
            variant="orb"
            active={Boolean(capture.trim())}
            motionMode={motionMode}
          />
        </div>

        <div className="today-hero-copy">
          <h1>{greeting()}</h1>
          <p className="today-headline">
            {brief?.headline ||
              `${overview.notes.length} notes · ${openTasks.length} open to-dos${typeof overview.health?.score === "number" ? ` · Health ${overview.health.score}%` : ""}`}
          </p>

          <form className="today-capture" onSubmit={(e) => void submitCapture(e)}>
            <div className="today-capture-modes" role="tablist" aria-label="Capture mode">
              {(
                [
                  ["note", "Note"],
                  ["task", "To-do"],
                  ["ask", "Ask"],
                ] as const
              ).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  role="tab"
                  aria-selected={captureKind === id}
                  className={`today-mode-pill${captureKind === id ? " active" : ""}`}
                  onClick={() => setCaptureKind(id)}
                >
                  {label}
                </button>
              ))}
            </div>
            <div className="today-capture-row">
              <input
                type="text"
                value={capture}
                onChange={(e) => setCapture(e.target.value)}
                placeholder={
                  captureKind === "ask"
                    ? "Ask Mercury Brain anything from your notes…"
                    : captureKind === "task"
                      ? "Add a to-do for today…"
                      : "Capture a thought, decision, or drop a file on the brain…"
                }
                aria-label="Quick capture"
              />
              <button type="submit" className="cortex-btn-primary" disabled={!capture.trim() || busy}>
                {captureKind === "ask" ? "Ask" : "Save"} <ArrowRight size={13} />
              </button>
            </div>
          </form>
        </div>
      </div>

      <div className="today-grid">
        <section className="today-card">
          <header className="today-card-head">
            <span>FOCUS TO-DOS</span>
            <button type="button" className="link" onClick={() => onNavigate("tasks")}>
              Open all ({openTasks.length})
            </button>
          </header>
          {openTasks.length === 0 ? (
            <p className="today-empty">All caught up. Add a to-do above or from a meeting.</p>
          ) : (
            <div className="today-list">
              {openTasks.slice(0, 6).map((t) => (
                <button
                  key={t.key}
                  type="button"
                  className="today-row"
                  disabled={t.fixed}
                  title={t.fixed ? "A promise made to you. It ends with a follow up, not with a tick." : undefined}
                  onClick={() => void toggleTask(t)}
                >
                  {t.fixed ? <Circle size={15} aria-hidden /> : t.status === "done" ? <CheckCircle2 size={15} /> : <Circle size={15} />}
                  <span className="today-row-title">{t.title}</span>
                  {t.due ? <small>{t.due}</small> : null}
                </button>
              ))}
            </div>
          )}
        </section>

        <section className="today-card">
          <header className="today-card-head">
            <span>RECENT MEMORIES</span>
            <button type="button" className="link" onClick={() => onNavigate("notes")}>
              Notes Studio
            </button>
          </header>
          {recentNotes.length === 0 ? (
            <p className="today-empty">
              <Upload size={14} style={{ verticalAlign: "-2px", marginRight: 6 }} />
              Your vault is empty. Save a note or drop a Markdown file onto the brain.
            </p>
          ) : (
            <div className="today-list">
              {recentNotes.map((n) => (
                <button
                  key={n.id}
                  type="button"
                  className="today-row"
                  onClick={() => onOpenNote(n.id)}
                >
                  <FileText size={14} />
                  <span className="today-row-title">{n.title}</span>
                  <small>{n.folder}</small>
                </button>
              ))}
            </div>
          )}
        </section>

        <section className="today-card today-card-wide">
          <header className="today-card-head">
            <span>DAILY RECAP & SUGGESTIONS</span>
            <button type="button" className="link" onClick={() => onNavigate("brain")}>
              <Sparkles size={12} style={{ marginRight: 4 }} />
              Open Mercury Brain
            </button>
          </header>
          {brief && brief.insights.length > 0 ? (
            <div className="today-insights">
              {brief.insights.slice(0, 4).map((ins) => (
                <div key={ins.id} className="today-insight-item">
                  <strong>{ins.title}</strong>
                  <p>{ins.detail}</p>
                </div>
              ))}
            </div>
          ) : (
            <p className="today-empty">
              {overview.notes.length} notes, {overview.meetings.length} meetings, and{" "}
              {overview.graph.edges.length} connections indexed locally on this computer.
            </p>
          )}
        </section>
      </div>
    </div>
  );
}
