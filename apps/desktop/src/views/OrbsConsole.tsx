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
  const [inspectOrb, setInspectOrb] = useState<OrbItem | null>(null);
  const [runPrompt, setRunPrompt] = useState<Record<string, string>>({});
  const [busyId, setBusyId] = useState<string | null>(null);

  const toggleTool = (id: string) =>
    setTools((cur) => (cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id]));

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
      say(`Created Autonomous Orb in Orbs/${name.trim()}/.`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not create Orb.");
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
          ? `${orb.name}: HEARTBEAT_OK (quiet check logged to ${res.run.path}).`
          : `${orb.name} completed (${res.created_tasks.length} task(s), receipt ${res.run.path}).`,
      );
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Orb run failed.");
    } finally {
      setBusyId(null);
    }
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 16 }}>
      <div
        className="panel-card"
        style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap" }}
      >
        <div>
          <h1 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 21 }}>
            Autonomous Local Orbs
          </h1>
          <div style={{ fontSize: 12.5, color: "var(--ink-muted)" }}>
            Plain YAML+Markdown agents in <code>Orbs/&lt;Name&gt;/</code> with explicit allowlists,
            quiet heartbeats, bounded Memory.md, and immutable Run receipts.
          </div>
        </div>
        <button type="button" className="btn pousse" onClick={() => setShowCreate((v) => !v)}>
          <Plus size={14} aria-hidden /> {showCreate ? "Close Form" : "New Local Orb"}
        </button>
      </div>

      {showCreate ? (
        <form className="panel-card" onSubmit={create}>
          <div style={{ display: "grid", gridTemplateColumns: "1fr 160px 1fr", gap: 8 }}>
            <input
              type="text"
              className="input"
              placeholder="Orb Name (e.g. Client Risk Watch)"
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
            <select className="select" value={effort} onChange={(e) => setEffort(e.target.value)}>
              <option value="low">effort: low</option>
              <option value="medium">effort: medium</option>
              <option value="high">effort: high</option>
            </select>
            <input
              type="text"
              className="input"
              placeholder="Trigger (schedule >= 5m or event)"
              value={trigger}
              onChange={(e) => setTrigger(e.target.value)}
            />
          </div>
          <textarea
            className="textarea"
            rows={3}
            value={instructions}
            onChange={(e) => setInstructions(e.target.value)}
          />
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

      <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(330px, 1fr))", gap: 14 }}>
        {overview.orbs.map((orb) => (
          <article key={orb.id} className="panel-card">
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <Compass size={18} aria-hidden />
                <div>
                  <div style={{ fontWeight: 700, fontSize: 15 }}>{orb.name}</div>
                  <div style={{ fontSize: 11, fontFamily: "var(--font-mono)", color: "var(--ink-muted)" }}>
                    effort: {orb.effort} {orb.paused ? "· PAUSED" : ""}
                  </div>
                </div>
              </div>
              <button
                type="button"
                className="btn ghost sm"
                onClick={() => setInspectOrb(inspectOrb?.id === orb.id ? null : orb)}
              >
                <FileCode2 size={13} aria-hidden /> Inspect .md
              </button>
            </div>

            <p style={{ margin: 0, fontSize: 13, color: "var(--ink-muted)" }}>{orb.instructions}</p>

            <div style={{ display: "flex", gap: 5, flexWrap: "wrap" }}>
              {orb.tools.map((tl) => (
                <span key={tl} className="chip">
                  {tl}
                </span>
              ))}
            </div>

            <input
              type="text"
              className="input"
              placeholder="Optional action mission for this run..."
              value={runPrompt[orb.id] ?? ""}
              onChange={(e) => setRunPrompt((m) => ({ ...m, [orb.id]: e.target.value }))}
            />

            <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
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
                className="btn ghost sm"
                onClick={async () => {
                  await client.setOrbPaused(orb.id, !orb.paused);
                  onRefresh();
                }}
              >
                <Pause size={12} aria-hidden /> {orb.paused ? "Resume" : "Pause"}
              </button>
              <button
                type="button"
                className="btn ghost sm"
                style={{ marginLeft: "auto" }}
                onClick={async () => {
                  await client.deleteOrb(orb.id);
                  say(`Removed Orb ${orb.name}.`);
                  onRefresh();
                }}
                aria-label={`Delete ${orb.name}`}
              >
                <Trash2 size={13} aria-hidden />
              </button>
            </div>
          </article>
        ))}
      </div>

      {inspectOrb ? (
        <section className="panel-card" aria-label="Orb Markdown Inspector">
          <h2 style={{ margin: 0, fontSize: 15 }}>
            {inspectOrb.path} + Memory.md + Heartbeat.md
          </h2>
          <pre className="code-block">
            {`# ${inspectOrb.path}\n${inspectOrb.instructions}\n\n# Memory.md\n${inspectOrb.memory_md}\n\n# Heartbeat.md\n${inspectOrb.heartbeat_md}`}
          </pre>
        </section>
      ) : null}

      <section className="panel-card" aria-label="Immutable Orb Run Receipts">
        <h2 style={{ margin: 0, fontFamily: "var(--font-display)", fontSize: 16 }}>
          Immutable Run Receipts ({overview.runs.length})
        </h2>
        {overview.runs.length === 0 ? (
          <p style={{ margin: 0, fontSize: 13, color: "var(--ink-muted)" }}>
            Run any Orb above to write an immutable <code>Orbs/&lt;Name&gt;/Runs/YYYY-MM-DD/*.md</code> receipt.
          </p>
        ) : (
          <ul className="item-list">
            {overview.runs.slice(0, 12).map((rn) => (
              <li key={rn.id} className="item-row" style={{ flexDirection: "column", gap: 6 }}>
                <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                  <b>{rn.orb_name}</b>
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
