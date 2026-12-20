import { Plus, Trash2 } from "lucide-react";
import { type FormEvent, useState } from "react";
import { client, type TaskItem, type VaultOverview } from "../api/client";

interface TasksBoardProps {
  overview: VaultOverview;
  onRefresh: () => void;
  say: (msg: string) => void;
}

const COLUMNS: { key: TaskItem["status"]; label: string }[] = [
  { key: "todo", label: "To Do" },
  { key: "in-progress", label: "In Progress" },
  { key: "done", label: "Completed" },
];

export function TasksBoard({ overview, onRefresh, say }: TasksBoardProps) {
  const [title, setTitle] = useState("");
  const [priority, setPriority] = useState<TaskItem["priority"]>("medium");
  const [assignee, setAssignee] = useState("");
  const [due, setDue] = useState("");
  const [busy, setBusy] = useState(false);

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
      say("Created task in Tasks/*.md on disk.");
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not create task.");
    } finally {
      setBusy(false);
    }
  };

  const move = async (tk: TaskItem, status: TaskItem["status"]) => {
    try {
      await client.patchTask(tk.id, { status });
      say(`Moved "${tk.title.slice(0, 36)}" -> ${status}.`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not move task.");
    }
  };

  const remove = async (tk: TaskItem) => {
    try {
      await client.deleteTask(tk.id);
      say(`Deleted ${tk.path}.`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not delete task.");
    }
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 16 }}>
      <form
        className="panel-card"
        onSubmit={add}
        style={{ display: "grid", gridTemplateColumns: "minmax(200px, 1fr) 120px 150px 140px auto", gap: 8 }}
      >
        <input
          type="text"
          className="input"
          placeholder="Add a local commitment (stored as plain Tasks/*.md)..."
          value={title}
          onChange={(e) => setTitle(e.target.value)}
        />
        <select
          className="select"
          aria-label="Task priority"
          value={priority}
          onChange={(e) => setPriority(e.target.value as TaskItem["priority"])}
        >
          <option value="low">low</option>
          <option value="medium">medium</option>
          <option value="high">high</option>
          <option value="urgent">urgent</option>
        </select>
        <input
          type="text"
          className="input"
          placeholder="Owner / Rainmaker"
          value={assignee}
          onChange={(e) => setAssignee(e.target.value)}
        />
        <input
          type="date"
          className="input"
          aria-label="Due date"
          value={due}
          onChange={(e) => setDue(e.target.value)}
        />
        <button type="submit" className="btn pousse" disabled={busy || !title.trim()}>
          <Plus size={14} aria-hidden /> Add Task
        </button>
      </form>

      <div className="kanban-grid">
        {COLUMNS.map((col) => {
          const items = overview.tasks.filter((t) => t.status === col.key);
          return (
            <section key={col.key} className="panel-card" aria-label={col.label}>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 16 }}>
                  {col.label}
                </h2>
                <span className="chip">{items.length}</span>
              </div>
              <ul className="item-list">
                {items.map((tk) => (
                  <li key={tk.id} className="item-row" style={{ flexDirection: "column", gap: 8 }}>
                    <div style={{ fontWeight: 600, fontSize: 13.5 }}>{tk.title}</div>
                    {tk.body ? (
                      <div style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                        {tk.body.slice(0, 120)}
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
                      {tk.orb ? <span className="chip pousse">Orb</span> : null}
                    </div>
                    <div style={{ display: "flex", gap: 6, flexWrap: "wrap", width: "100%" }}>
                      {COLUMNS.filter((c) => c.key !== col.key).map((dest) => (
                        <button
                          key={dest.key}
                          type="button"
                          className="btn sm"
                          onClick={() => void move(tk, dest.key)}
                        >
                          -&gt; {dest.label}
                        </button>
                      ))}
                      <button
                        type="button"
                        className="btn ghost sm"
                        style={{ marginLeft: "auto" }}
                        onClick={() => void remove(tk)}
                        aria-label={`Delete ${tk.title}`}
                      >
                        <Trash2 size={13} aria-hidden />
                      </button>
                    </div>
                  </li>
                ))}
              </ul>
            </section>
          );
        })}
      </div>
    </div>
  );
}
