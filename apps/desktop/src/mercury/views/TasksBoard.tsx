import { Plus, Trash2 } from "lucide-react";
import { type FormEvent, useEffect, useMemo, useState } from "react";
import { client, type TaskItem, type VaultOverview } from "../api/client";
import { dayTyped } from "../../typed";
import { useKept } from "../kept";
import { preview } from "../words";
import type { Host } from "../Section";

/** One line of the one list, as `tasks.list` answers it. */
export interface OneTask {
  key: string;
  from: "task" | "note" | "meeting" | "todo";
  title: string;
  done: boolean;
  status: string;
  due: string;
  owner: string;
  source: string;
  sourceTitle: string;
  version: string;
  /** A promise made to you: it ends with a follow up, not with a tick. */
  fixed?: boolean;
}

interface TasksBoardProps {
  overview: VaultOverview;
  onRefresh: () => void;
  say: (msg: string) => void;
  host?: Host;
}

const COLUMNS: { key: TaskItem["status"]; label: string }[] = [
  { key: "todo", label: "To do" },
  { key: "in-progress", label: "In progress" },
  { key: "done", label: "Completed" },
];

type TaskFilter = "all" | "urgent" | "orb" | "meeting";

const RANK = { urgent: 0, high: 1, medium: 2, low: 3 };
/** The earliest due first, those without a day last, and the more urgent of one day first. */
const byDay = (a: TaskItem, b: TaskItem) =>
  (a.due || "9999").localeCompare(b.due || "9999") || RANK[a.priority] - RANK[b.priority];

export function TasksBoard({ overview, onRefresh, say, host }: TasksBoardProps) {
  const [title, setTitle] = useKept("task");
  const [priority, setPriority] = useState<TaskItem["priority"]>("medium");
  const [assignee, setAssignee] = useKept("task.assignee");
  const [due, setDue] = useKept("task.due");
  const [filter, setFilter] = useState<TaskFilter>("all");
  const [busy, setBusy] = useState(false);

  const visibleTasks = useMemo(() => {
    return overview.tasks.filter((t) => {
      if (filter === "urgent") return t.priority === "urgent" || t.priority === "high";
      if (filter === "orb") return Boolean(t.orb);
      if (filter === "meeting") return t.tags.includes("meeting-action");
      return true;
    });
  }, [overview.tasks, filter]);

  // Checkboxes of notes, meeting actions and to-dos, read again whenever the folder was.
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
  const change = async (tk: OneTask, to: { status?: string; due?: string }) => {
    try {
      await host?.setTask?.({ key: tk.key, version: tk.version, ...to });
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not change the task");
    }
    setRead((n) => n + 1);
    onRefresh();
  };
  const open = (tk: OneTask) => {
    if (tk.from === "todo") host?.openTodo?.(tk.source);
    else host?.go(`${tk.from === "note" ? "notes" : "meetings"}/open:${encodeURIComponent(tk.source)}`);
  };

  const add = async (e: FormEvent) => {
    e.preventDefault();
    if (!title.trim() || busy) return;
    setBusy(true);
    try {
      await client.createTask({
        title: title.trim(),
        priority,
        assignee: assignee.trim() || undefined,
        due: due || undefined,
      });
      setTitle("");
      setAssignee("");
      setDue("");
      say("Task added");
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not add the task");
    } finally {
      setBusy(false);
    }
  };

  const move = async (tk: TaskItem, status: TaskItem["status"]) => {
    try {
      await client.patchTask(tk.id, { status });
      say(`Moved "${tk.title.slice(0, 36)}" to ${COLUMNS.find((c) => c.key === status)?.label ?? status}`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not move the task");
    }
  };

  const remove = async (tk: TaskItem) => {
    try {
      await client.deleteTask(tk.id);
      say(`Moved "${tk.title.slice(0, 36)}" to the trash`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not delete the task");
    }
  };

  return (
    <div className="lb-page">
      <header className="view-header">
        <div>
          <h1>Tasks and reminders</h1>
          <p className="view-header-sub">
            Every task in one place: task files, checkboxes in your notes, meeting actions and
            to-dos. A change is written where the task is.
          </p>
        </div>
        <div className="view-header-actions">
          <div className="seg-tabs" role="group" aria-label="Filter tasks">
            <button type="button" className={`seg-tab ${filter === "all" ? "active" : ""}`} aria-pressed={filter === "all"} onClick={() => setFilter("all")}>
              All ({overview.tasks.length + elsewhere.length})
            </button>
            <button type="button" className={`seg-tab ${filter === "urgent" ? "active" : ""}`} aria-pressed={filter === "urgent"} onClick={() => setFilter("urgent")}>
              High and urgent
            </button>
            <button type="button" className={`seg-tab ${filter === "orb" ? "active" : ""}`} aria-pressed={filter === "orb"} onClick={() => setFilter("orb")}>
              From automations
            </button>
            <button type="button" className={`seg-tab ${filter === "meeting" ? "active" : ""}`} aria-pressed={filter === "meeting"} onClick={() => setFilter("meeting")}>
              Meetings
            </button>
          </div>
        </div>
      </header>

      <form className="panel-card" onSubmit={add}>
        <div className="fields">
          <label className="field">
            <span className="field-label">Task</span>
            <input
              type="text"
              className="input"
              placeholder="What needs doing?"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
            />
          </label>
          <label className="field">
            <span className="field-label">Priority</span>
            <select
              className="select"
              aria-label="Task priority"
              value={priority}
              onChange={(e) => setPriority(e.target.value as TaskItem["priority"])}
            >
              <option value="low">Low</option>
              <option value="medium">Medium</option>
              <option value="high">High</option>
              <option value="urgent">Urgent</option>
            </select>
          </label>
          <label className="field">
            <span className="field-label">Owner</span>
            <input
              type="text"
              className="input"
              placeholder="Who does it"
              value={assignee}
              onChange={(e) => setAssignee(e.target.value)}
            />
          </label>
          <label className="field">
            <span className="field-label">Due date</span>
            <input
              type="date"
              className="input"
              aria-label="Due date"
              value={due}
              onChange={(e) => setDue(e.target.value)}
            />
          </label>
          <button type="submit" className="btn pousse" disabled={busy || !title.trim()}>
            <Plus size={14} aria-hidden /> Add task
          </button>
        </div>
      </form>

      <div className="kanban-grid">
        {COLUMNS.map((col) => {
          const items = visibleTasks.filter((t) => t.status === col.key).sort(byDay);
          const today = new Date().toLocaleDateString("en-CA");
          const others = elsewhere.filter(
            (t) => t.status === col.key && (filter === "all" || (filter === "meeting" && t.from === "meeting")),
          );
          return (
            <section key={col.key} className="panel-card" aria-label={col.label}>
              <div className="panel-head">
                <h2 className="panel-title">{col.label}</h2>
                <span className="chip">{items.length + others.length}</span>
              </div>
              {items.length + others.length === 0 ? (
                <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
                  No tasks here.
                </p>
              ) : (
                <ul className="item-list">
                  {items.map((tk) => {
                    const text = preview(tk.body, tk.title);
                    return (
                    <li key={tk.id} className="item-row" style={{ flexDirection: "column", gap: 8 }}>
                      <div style={{ fontWeight: 600, fontSize: 13.5, lineHeight: 1.35 }}>{tk.title}</div>
                      {text ? (
                        <div className="line-clamp-2" style={{ fontSize: 12, color: "var(--ink-muted)", lineHeight: 1.45 }}>
                          {text}
                        </div>
                      ) : null}
                      <div style={{ display: "flex", gap: 5, flexWrap: "wrap" }}>
                        <span
                          className={`chip ${tk.priority === "urgent" || tk.priority === "high" ? "eclaircie" : ""}`}
                        >
                          {tk.priority}
                        </span>
                        {!tk.due ? null : col.key !== "done" && tk.due < today ? (
                          <span className="chip eclaircie">overdue {tk.due}</span>
                        ) : (
                          <span className="chip">due {tk.due}</span>
                        )}
                        {tk.assignee ? (
                          <span className="chip">
                            <span className="rainmaker-dot" /> {tk.assignee}
                          </span>
                        ) : null}
                        {tk.orb ? <span className="chip">Automation</span> : null}
                      </div>
                      <div style={{ display: "flex", gap: 6, flexWrap: "wrap", width: "100%", paddingTop: 2 }}>
                        {COLUMNS.filter((c) => c.key !== col.key).map((dest) => (
                          <button
                            key={dest.key}
                            type="button"
                            className="btn sm"
                            onClick={() => void move(tk, dest.key)}
                          >
                            → {dest.label}
                          </button>
                        ))}
                        {host?.editTask ? (
                          <button
                            type="button"
                            className="btn sm"
                            aria-label={`Edit ${tk.title}`}
                            onClick={() =>
                              host.editTask!(
                                { id: tk.id, version: tk.version, title: tk.title, due: tk.due ?? "", owner: tk.assignee ?? "", priority: tk.priority },
                                onRefresh,
                              )
                            }
                          >
                            Edit
                          </button>
                        ) : null}
                        <button
                          type="button"
                          className="btn ghost sm icon-only"
                          style={{ marginLeft: "auto" }}
                          onClick={() => void remove(tk)}
                          aria-label={`Delete ${tk.title}`}
                        >
                          <Trash2 size={13} aria-hidden />
                        </button>
                      </div>
                    </li>
                    );
                  })}
                  {others.map((tk) => (
                    <li key={tk.key} className="item-row" style={{ flexDirection: "column", gap: 8 }}>
                      <label style={{ display: "flex", gap: 8, alignItems: "baseline", fontWeight: 600, fontSize: 13.5 }}>
                        {tk.fixed ? null : (
                          <input
                            type="checkbox"
                            checked={tk.done}
                            onChange={() => void change(tk, { status: tk.done ? "todo" : "done" })}
                          />
                        )}
                        {tk.title}
                      </label>
                      <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                        {/* Not controlled, and left alone while it has the focus: what is typed must stay in it. */}
                        <input
                          ref={(field) => {
                            if (field && field !== document.activeElement) field.value = field.defaultValue = tk.due;
                          }}
                          type="date"
                          className="input"
                          aria-label={`Due day: ${tk.title}`}
                          onKeyDown={(e) => dayTyped("keydown", e.currentTarget, e.key, (due) => void change(tk, { due }))}
                          onChange={(e) => dayTyped("change", e.currentTarget, undefined, (due) => void change(tk, { due }))}
                          onBlur={(e) => dayTyped("focusout", e.currentTarget, undefined, (due) => void change(tk, { due }))}
                        />
                        {tk.owner ? <span className="chip">{tk.owner}</span> : null}
                        <button type="button" className="btn ghost sm" onClick={() => open(tk)}>
                          {tk.sourceTitle}
                        </button>
                      </div>
                    </li>
                  ))}
                </ul>
              )}
            </section>
          );
        })}
      </div>
    </div>
  );
}
