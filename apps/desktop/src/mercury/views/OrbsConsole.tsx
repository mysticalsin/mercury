import { Compass, FileCode2, Pause, Play, Plus, Trash2 } from "lucide-react";
import { type FormEvent, useState } from "react";
import { client, type OrbItem, type VaultOverview } from "../api/client";

const TOOL_IDS = [
  "notes__search",
  "links__scan_unlinked",
  "tasks__list",
  "tasks__create",
  "skills__list",
  "noura__remember",
];

interface OrbsConsoleProps {
  overview: VaultOverview;
  onRefresh: () => void;
  say: (msg: string) => void;
}

function cleanOrbInstructions(raw: string, orbName: string): string {
  const lines = raw
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => {
      if (!l) return false;
      if (l.startsWith("# ") && l.slice(2).trim().toLowerCase() === orbName.trim().toLowerCase()) {
        return false;
      }
      return true;
    })
    .map((l) => l.replace(/^#{1,6}\s+/, ""));
  return lines.join(" ");
}

export function OrbsConsole({ overview, onRefresh, say }: OrbsConsoleProps) {
  const [showCreate, setShowCreate] = useState(false);
  const [name, setName] = useState("");
  const [instructions, setInstructions] = useState(
    "Watch local notes, unlinked mentions, and open tasks. Log concrete follow-ups without noise.",
  );
  const [trigger, setTrigger] = useState("schedule */15 * * * *");
  const [effort, setEffort] = useState("medium");
  const [tools, setTools] = useState<string[]>([
    "notes__search",
    "links__scan_unlinked",
    "tasks__create",
    "noura__remember",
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
      say(ex instanceof Error ? ex.message : "Could not change the Orb");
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
      say(`Created Autonomous Orb in Orbs/${name.trim()}/`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not create Orb");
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
        res.run.quiet
          ? `${orb.name}: HEARTBEAT_OK (quiet check logged to ${res.run.path})`
          : `${orb.name} completed (${res.created_tasks.length} tasks, receipt ${res.run.path})`,
      );
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Orb run failed");
    } finally {
      setBusyId(null);
    }
  };

  return (
    <div className="lb-page">
      <header className="view-header">
        <div>
          <h1>Autonomous Local Orbs</h1>
          <p className="view-header-sub">
            Plain YAML+Markdown agents in <code>Orbs/&lt;Name&gt;/</code> with explicit tool
            allowlists, quiet heartbeats, bounded Memory.md, and immutable Run receipts.
          </p>
        </div>
        <div className="view-header-actions">
          <button type="button" className="btn pousse sm" onClick={() => setShowCreate((v) => !v)}>
            <Plus size={13} aria-hidden /> {showCreate ? "Close Form" : "New Local Orb"}
          </button>
        </div>
      </header>

      {showCreate ? (
        <form className="panel-card" onSubmit={create}>
          <div className="fields">
            <label className="field">
              <span className="field-label">Orb name</span>
              <input
                type="text"
                className="input"
                placeholder="e.g. Client Risk Watch"
                value={name}
                onChange={(e) => setName(e.target.value)}
              />
            </label>
            <label className="field">
              <span className="field-label">Reasoning effort</span>
              <select className="select" value={effort} onChange={(e) => setEffort(e.target.value)}>
                <option value="low">low</option>
                <option value="medium">medium</option>
                <option value="high">high</option>
              </select>
            </label>
            <label className="field">
              <span className="field-label">Trigger (cron ≥ 5m or event)</span>
              <input
                type="text"
                className="input"
                placeholder="schedule */15 * * * *"
                value={trigger}
                onChange={(e) => setTrigger(e.target.value)}
              />
            </label>
          </div>
          <label className="field">
            <span className="field-label">Instructions</span>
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
                onClick={() => toggleTool(id)}
              >
                {id}
              </button>
            ))}
          </div>
          <div>
            <button type="submit" className="btn primary" disabled={!name.trim() || !tools.length}>
              Save Orb to Disk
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
                    effort: {orb.effort} {orb.paused ? "· paused" : "· active"}
                  </div>
                </div>
              </div>
              <button
                type="button"
                className="btn ghost sm"
                onClick={() => setInspected(inspected === orb.id ? null : orb.id)}
              >
                <FileCode2 size={13} aria-hidden /> Inspect .md
              </button>
            </div>

            <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)", lineHeight: 1.5 }}>
              {cleanOrbInstructions(orb.instructions, orb.name)}
            </p>

            <div style={{ display: "flex", gap: 5, flexWrap: "wrap" }}>
              {orb.tools.map((tl) => (
                <span key={tl} className="chip">{tl}</span>
              ))}
            </div>

            <div className="orb-card-footer">
              <input
                type="text"
                className="input"
                placeholder="Optional mission for this run…"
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
                  <Play size={12} aria-hidden /> Run Orb
                </button>
                <button
                  type="button"
                  className="btn sm"
                  disabled={busyId === orb.id}
                  onClick={() => void run(orb, true)}
                >
                  Heartbeat
                </button>
                <button
                  type="button"
                  className="btn sm"
                  onClick={() => void change(client.setOrbPaused(orb.id, !orb.paused))}
                >
                  <Pause size={12} aria-hidden /> {orb.paused ? "Resume" : "Pause"}
                </button>
                <button
                  type="button"
                  className="btn ghost sm icon-only"
                  style={{ marginLeft: "auto" }}
                  onClick={() => void change(client.deleteOrb(orb.id), `Removed Orb ${orb.name}`)}
                  aria-label={`Delete ${orb.name}`}
                >
                  <Trash2 size={13} aria-hidden />
                </button>
              </div>
            </div>
          </article>
        ))}
      </div>

      {inspectOrb ? (
        <section className="panel-card" aria-label="Orb Markdown Inspector">
          <h2 className="panel-title">
            {inspectOrb.path} + Memory.md + Heartbeat.md
          </h2>
          <pre className="code-block">
            {`# ${inspectOrb.path}\n${inspectOrb.instructions}\n\n# Memory.md\n${inspectOrb.memory_md}\n\n# Heartbeat.md\n${inspectOrb.heartbeat_md}`}
          </pre>
        </section>
      ) : null}

      <section className="panel-card" aria-label="Immutable Orb Run Receipts">
        <h2 className="panel-title">Immutable Run Receipts ({overview.runs.length})</h2>
        {overview.runs.length === 0 ? (
          <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
            Run any Orb above to write an immutable{" "}
            <code>Orbs/&lt;Name&gt;/Runs/YYYY-MM-DD/*.md</code> receipt.
          </p>
        ) : (
          <ul className="item-list">
            {overview.runs.slice(0, 12).map((rn) => (
              <li key={rn.id} className="item-row" style={{ flexDirection: "column", gap: 6 }}>
                <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                  <strong>{rn.orb_name}</strong>
                  <span className={`chip ${rn.quiet ? "" : "pousse"}`}>
                    {rn.quiet ? "HEARTBEAT_OK" : rn.status}
                  </span>
                  <span className="chip">{rn.tool_calls.length} tools</span>
                  <span className="chip">{rn.latency_ms} ms</span>
                  <code style={{ fontSize: 11, color: "var(--ink-muted)" }}>{rn.path}</code>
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
