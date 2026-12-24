import { Bot, Compass, FileCode2, Pause, Play, Plus, Repeat, Trash2 } from "lucide-react";
import { type FormEvent, useState } from "react";
import { client, type OrbItem, type VaultOverview } from "../api/client";
import type { Host } from "../Section";
import { count, plain, preview } from "../words";

const TOOL_IDS = [
  "notes__search",
  "links__scan_unlinked",
  "tasks__list",
  "tasks__create",
  "skills__list",
  "mercury__remember",
];

interface OrbsConsoleProps {
  overview: VaultOverview;
  onRefresh: () => void;
  say: (msg: string) => void;
  host?: Pick<Host, "schedules" | "openSchedule" | "handOver">;
}

export function OrbsConsole({ overview, onRefresh, say, host }: OrbsConsoleProps) {
  const schedules = host?.schedules?.() ?? [];
  // One word for each state, the same words as for schedules.
  const state = (orb: OrbItem) =>
    orb.paused ? "Paused" : overview.runs.find((r) => r.orb_id === orb.id)?.status === "failed" ? "Stuck" : "On";
  const handOver = (orb: OrbItem) =>
    host?.handOver?.({ name: orb.name, prompt: orb.instructions, timing: orb.triggers.join(", ") }, (enabled) =>
      enabled
        ? change(client.setOrbPaused(orb.id, true), `${orb.name} is paused. The agent's schedule does it now.`)
        : say(`${orb.name} keeps running, because the new schedule is switched off.`),
    );
  const [showCreate, setShowCreate] = useState(false);
  const [name, setName] = useState("");
  const [instructions, setInstructions] = useState(
    "Watch notes, missing links and open tasks. Add follow-up tasks.",
  );
  const [trigger, setTrigger] = useState("schedule */15 * * * *");
  const [effort, setEffort] = useState("medium");
  const [tools, setTools] = useState<string[]>([
    "notes__search",
    "links__scan_unlinked",
    "tasks__create",
    "mercury__remember",
  ]);
  const [inspected, setInspected] = useState<string | null>(null);
  const inspectOrb = overview.orbs.find((orb) => orb.id === inspected);
  const [runPrompt, setRunPrompt] = useState<Record<string, string>>({});
  const [busyId, setBusyId] = useState<string | null>(null);

  const toggleTool = (id: string) =>
    setTools((cur) => (cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id]));

  const change = async (call: Promise<unknown>, done?: string) => {
    try {
      await call;
      if (done) say(done);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not change the automation");
    }
  };

  const create = async (e: FormEvent) => {
    e.preventDefault();
    if (!name.trim() || !tools.length) return;
    try {
      await client.createOrb({
        name: name.trim(),
        instructions: instructions.trim(),
        effort,
        tools,
        triggers: trigger.trim() ? [trigger.trim()] : [],
      });
      setName("");
      setShowCreate(false);
      say(`Created the automation "${name.trim()}" in the Orbs folder`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not create the automation");
    }
  };

  const run = async (orb: OrbItem, heartbeat: boolean) => {
    setBusyId(orb.id);
    try {
      const res = await client.runOrb(orb.id, {
        prompt: runPrompt[orb.id]?.trim() || undefined,
        heartbeat,
        manual: !heartbeat,
      });
      say(
        res.run.status === "failed"
          ? `${orb.name} finished with a problem. See Run history below.`
          : res.run.quiet
            ? `${orb.name}: nothing to do. The run is in Run history.`
            : `${orb.name} finished and added ${count(res.created_tasks.length, "task")}`,
      );
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "The run failed");
    } finally {
      setBusyId(null);
    }
  };

  return (
    <div className="lb-page">
      <header className="view-header">
        <div>
          <h1>Automations</h1>
          <p className="view-header-sub">
            An automation searches notes, finds missing links or adds tasks, using only the tools you pick.
            Each one is a folder of text files in Orbs, and every run is recorded there. It asks no model:
            give it to an agent when it needs one. The agents' schedules are listed here too.
          </p>
        </div>
        <div className="view-header-actions">
          <button type="button" className="btn pousse sm" onClick={() => setShowCreate((v) => !v)}>
            <Plus size={13} aria-hidden /> {showCreate ? "Close form" : "New automation"}
          </button>
        </div>
      </header>

      {showCreate ? (
        <form className="panel-card" onSubmit={create}>
          <div className="fields">
            <label className="field">
              <span className="field-label">Automation name</span>
              <input
                type="text"
                className="input"
                placeholder="e.g. Weekly check"
                value={name}
                onChange={(e) => setName(e.target.value)}
              />
            </label>
            <label className="field">
              <span className="field-label">Effort (saved, not used yet)</span>
              <select className="select" value={effort} onChange={(e) => setEffort(e.target.value)}>
                <option value="low">Low</option>
                <option value="medium">Medium</option>
                <option value="high">High</option>
              </select>
            </label>
            <label className="field">
              <span className="field-label">When to run</span>
              <input
                type="text"
                className="input"
                placeholder="schedule */15 * * * *"
                value={trigger}
                onChange={(e) => setTrigger(e.target.value)}
              />
            </label>
          </div>
          <p style={{ margin: 0, fontSize: 12, color: "var(--ink-muted)" }}>
            "schedule */15 * * * *" runs every 15 minutes. "event note.created" runs when a note is added.
          </p>
          <label className="field">
            <span className="field-label">Description (for you, a run does not read it)</span>
            <textarea
              className="textarea"
              rows={3}
              value={instructions}
              onChange={(e) => setInstructions(e.target.value)}
            />
          </label>
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
            {TOOL_IDS.map((id) => (
              <button
                key={id}
                type="button"
                className={`btn sm ${tools.includes(id) ? "primary" : ""}`}
                aria-pressed={tools.includes(id)}
                onClick={() => toggleTool(id)}
              >
                {plain(id)}
              </button>
            ))}
          </div>
          <div>
            <button type="submit" className="btn primary" disabled={!name.trim() || !tools.length}>
              Create automation
            </button>
          </div>
        </form>
      ) : null}

      <div className="orbs-grid">
        {overview.orbs.map((orb) => (
          <article key={orb.id} className="panel-card orb-card">
            <div className="panel-head">
              <div style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0 }}>
                <Compass size={16} aria-hidden style={{ flexShrink: 0, color: "var(--ink-secondary)" }} />
                <div style={{ minWidth: 0 }}>
                  <div style={{ fontWeight: 600, fontSize: 14.5, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                    {orb.name}
                  </div>
                  <div style={{ fontSize: 11, fontFamily: "var(--font-mono)", color: "var(--ink-muted)" }}>
                    {state(orb)}
                  </div>
                </div>
              </div>
              <button
                type="button"
                className="btn ghost sm"
                onClick={() => setInspected(inspected === orb.id ? null : orb.id)}
                aria-expanded={inspected === orb.id}
              >
                <FileCode2 size={13} aria-hidden /> Show files
              </button>
            </div>

            <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)", lineHeight: 1.5 }}>
              {preview(orb.instructions, orb.name)}
            </p>

            <div style={{ display: "flex", gap: 5, flexWrap: "wrap" }}>
              {orb.tools.map((tl) => (
                <span key={tl} className="chip">{plain(tl)}</span>
              ))}
            </div>

            <div className="orb-card-footer">
              <input
                type="text"
                className="input"
                placeholder="Words to search for or a task to add (optional)"
                aria-label={`Words or task for ${orb.name}`}
                value={runPrompt[orb.id] ?? ""}
                onChange={(e) => setRunPrompt((m) => ({ ...m, [orb.id]: e.target.value }))}
              />

              <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                <button
                  type="button"
                  className="btn primary sm"
                  disabled={busyId === orb.id}
                  onClick={() => void run(orb, false)}
                >
                  <Play size={12} aria-hidden /> Run now
                </button>
                <button
                  type="button"
                  className="btn sm"
                  disabled={busyId === orb.id}
                  onClick={() => void run(orb, true)}
                  title="Runs it the way a schedule would. A paused automation does not run."
                >
                  Test schedule
                </button>
                <button
                  type="button"
                  className="btn sm"
                  onClick={() => void change(client.setOrbPaused(orb.id, !orb.paused))}
                >
                  <Pause size={12} aria-hidden /> {orb.paused ? "Resume" : "Pause"}
                </button>
                {host?.handOver && !orb.triggers.some((t) => t.startsWith("event ")) ? (
                  <button type="button" className="btn sm" onClick={() => handOver(orb)} title="Makes it a schedule of an agent, which asks its model. This automation is then paused.">
                    <Bot size={12} aria-hidden /> Give to an agent
                  </button>
                ) : null}
                <button
                  type="button"
                  className="btn ghost sm icon-only"
                  style={{ marginLeft: "auto" }}
                  onClick={() => void change(client.deleteOrb(orb.id), `Moved "${orb.name}" to the trash`)}
                  aria-label={`Delete ${orb.name}`}
                >
                  <Trash2 size={13} aria-hidden />
                </button>
              </div>
            </div>
          </article>
        ))}
        {schedules.map((item) => (
          <article key={item.id} className="panel-card orb-card" aria-label={`Schedule ${item.name}`}>
            <div style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0 }}>
              <Repeat size={16} aria-hidden style={{ flexShrink: 0, color: "var(--ink-secondary)" }} />
              <div style={{ minWidth: 0 }}>
                <div style={{ fontWeight: 600, fontSize: 14.5, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{item.name}</div>
                <div style={{ fontSize: 11, fontFamily: "var(--font-mono)", color: "var(--ink-muted)" }}>{item.state}</div>
              </div>
            </div>
            <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>A schedule of {item.who}.</p>
            <div>
              <button type="button" className="btn sm" aria-label={`Open ${item.name}`} onClick={() => host?.openSchedule?.(item.id)}>
                Open
              </button>
            </div>
          </article>
        ))}
      </div>

      {inspectOrb ? (
        <section className="panel-card" aria-label="Automation files">
          <h2 className="panel-title">
            Files of {inspectOrb.name}
          </h2>
          <pre className="code-block">
            {`# ${inspectOrb.path}\n${inspectOrb.instructions}\n\n# Memory.md\n${inspectOrb.memory_md}\n\n# Heartbeat.md\n${inspectOrb.heartbeat_md}`}
          </pre>
        </section>
      ) : null}

      <section className="panel-card" aria-label="Run history">
        <h2 className="panel-title">Run history ({overview.runs.length})</h2>
        {overview.runs.length === 0 ? (
          <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
            No runs yet. Press Run now on an automation above.
          </p>
        ) : (
          <ul className="item-list">
            {overview.runs.slice(0, 12).map((rn) => (
              <li key={rn.id} className="item-row" style={{ flexDirection: "column", gap: 6 }}>
                <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                  <strong>{rn.orb_name}</strong>
                  <span className={`chip ${rn.quiet ? "" : "pousse"}`}>
                    {rn.status === "failed" ? "Failed" : rn.quiet ? "Nothing to do" : plain(rn.status)}
                  </span>
                  <span className="chip">{count(rn.tool_calls.length, "step")}</span>
                  <span style={{ fontSize: 11, color: "var(--ink-muted)" }} title={rn.path}>
                    {new Date(rn.created).toLocaleString()}
                  </span>
                </div>
                <div style={{ fontSize: 12.5 }}>{rn.summary}</div>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
