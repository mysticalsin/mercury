import { Plus, Trash2 } from "lucide-react";
import { type FormEvent, useMemo, useState } from "react";
import { client, type TaskItem, type VaultOverview } from "../api/client";
import { useKept } from "../kept";
import { preview } from "../words";

interface TasksBoardProps {
  overview: VaultOverview;
  onRefresh: () => void;
  say: (msg: string) => void;
}

const COLUMNS: { key: TaskItem["status"]; label: string }[] = [
  { key: "todo", label: "To do" },
  { key: "in-progress", label: "In progress" },
  { key: "done", label: "Completed" },
];

type TaskFilter = "all" | "urgent" | "orb" | "meeting";

export function TasksBoard({ overview, onRefresh, say }: TasksBoardProps) {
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
            Your tasks, reminders, meeting actions and tasks added by automations. Each one is a
            Markdown file in the Tasks folder.
          </p>
        </div>
        <div className="view-header-actions">
          <div className="seg-tabs" role="group" aria-label="Filter tasks">
            <button type="button" className={`seg-tab ${filter === "all" ? "active" : ""}`} aria-pressed={filter === "all"} onClick={() => setFilter("all")}>
              All ({overview.tasks.length})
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
          const items = visibleTasks.filter((t) => t.status === col.key);
          return (
            <section key={col.key} className="panel-card" aria-label={col.label}>
              <div className="panel-head">
                <h2 className="panel-title">{col.label}</h2>
                <span className="chip">{items.length}</span>
              </div>
              {items.length === 0 ? (
                <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
                  No tasks in {col.label.toLowerCase()}.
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
                        {tk.due ? <span className="chip">due {tk.due}</span> : null}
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
                </ul>
              )}
            </section>
          );
        })}
      </div>
    </div>
  );
}
