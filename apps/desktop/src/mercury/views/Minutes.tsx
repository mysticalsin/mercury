import { useCallback, useEffect, useState } from "react";
import { client, type MeetingRecord, type MinutesDraft, type MinutesList, type MinutesLook, type MinutesPoint } from "../api/client";
import { count } from "../words";
import { runsTheCompany } from "../../place";

const PARTS: [MinutesList, string][] = [
  ["summary", "Summary"],
  ["decisions", "Decisions"],
  ["actions", "Actions"],
  ["questions", "Open questions"],
  ["risks", "Risks"],
];

interface Row extends MinutesPoint {
  keep: boolean;
}

interface Group {
  list: MinutesList | null;
  title: string;
  rows: Row[];
}

const groupsOf = ({ minutes }: MinutesDraft): Group[] => {
  const rows = (points: MinutesPoint[] = []) => points.map((point) => ({ ...point, keep: true }));
  return [
    ...PARTS.map(([list, title]) => ({ list, title, rows: rows(minutes[list]) })),
    ...(minutes.sections ?? []).map((section) => ({ list: null, title: section.title, rows: rows(section.points) })),
  ].filter((group) => group.rows.length);
};

const kept = (rows: Row[]): MinutesPoint[] =>
  rows.filter((row) => row.keep && row.text.trim()).map(({ keep: _, ...point }) => point);

/** The sheet where the person accepts, changes or skips what a model found. */
function Sheet({ meeting, draft, say, onChanged, onDone }: { meeting: MeetingRecord; draft: MinutesDraft; say: (message: string) => void; onChanged: () => void; onDone: () => void }) {
  const [groups, setGroups] = useState(() => groupsOf(draft));
  const [toTasks, setToTasks] = useState(true);
  const [saving, setSaving] = useState(false);
  const change = (group: number, row: number, patch: Partial<Row>) => {
    onChanged();
    setGroups((all) => all.map((g, i) => (i === group ? { ...g, rows: g.rows.map((r, j) => (j === row ? { ...r, ...patch } : r)) } : g)));
  };
  const list = (name: MinutesList) => kept(groups.find((g) => g.list === name)?.rows ?? []);
  const actions = list("actions").length;

  const finish = async (work: () => Promise<string>) => {
    setSaving(true);
    try {
      say(await work());
      onDone();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save the minutes");
      setSaving(false);
    }
  };
  const save = () =>
    finish(async () => {
      const { tasks } = await client.acceptMinutes(meeting.id, {
        summary: list("summary"),
        decisions: list("decisions"),
        actions: list("actions"),
        questions: list("questions"),
        risks: list("risks"),
        sections: groups.filter((g) => !g.list).map((g) => ({ title: g.title, points: kept(g.rows) })),
        toTasks,
        version: meeting.version,
      });
      return tasks ? `Saved the minutes and added ${count(tasks, "task")}` : "Saved the minutes";
    });

  return (
    <form
      aria-label="Review the minutes"
      style={{ display: "flex", flexDirection: "column", gap: 10 }}
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
        A draft by {draft.model}. Untick what is wrong and change what is nearly right. Saving replaces each part of the note
        in which you keep something.
      </p>
      {groups.map((group, i) => (
        <fieldset key={`${group.title}-${i}`} style={{ display: "flex", flexDirection: "column", gap: 8, minWidth: 0 }}>
          <legend>{group.title}</legend>
          {group.rows.map((row, j) => (
            <div key={j} style={{ display: "flex", gap: 8, alignItems: "flex-start" }}>
              <input
                type="checkbox"
                aria-label={`Keep: ${row.text}`}
                checked={row.keep}
                onChange={(e) => change(i, j, { keep: e.target.checked })}
              />
              <div style={{ flex: 1, display: "flex", flexDirection: "column", gap: 4, minWidth: 0 }}>
                <input
                  className="input"
                  aria-label={`${group.title} ${j + 1}`}
                  value={row.text}
                  onChange={(e) => change(i, j, { text: e.target.value })}
                />
                {group.list === "actions" ? (
                  <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                    <input
                      className="input"
                      aria-label={`Who does action ${j + 1}`}
                      placeholder="Who"
                      value={row.owner ?? ""}
                      onChange={(e) => change(i, j, { owner: e.target.value })}
                    />
                    <input
                      className="input"
                      type="date"
                      aria-label={`Day of action ${j + 1}`}
                      value={row.due ?? ""}
                      onChange={(e) => change(i, j, { due: e.target.value })}
                    />
                  </div>
                ) : null}
                <small style={{ color: "var(--ink-muted)", overflowWrap: "anywhere" }}>
                  {row.at ? `${row.at} · ` : ""}
                  {row.quote}
                </small>
              </div>
            </div>
          ))}
        </fieldset>
      ))}
      {actions ? (
        <label className="recorder-row">
          <input type="checkbox" checked={toTasks} onChange={(e) => setToTasks(e.target.checked)} />
          Add the kept actions to Tasks
        </label>
      ) : null}
      <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
        <button
          type="button"
          className="btn ghost sm"
          disabled={saving}
          onClick={() => void finish(async () => (await client.skipMinutes(meeting.id), "Skipped the draft. The note is as it was."))}
        >
          Skip all
        </button>
        <button type="submit" className="btn primary sm" disabled={saving || !groups.some((g) => kept(g.rows).length)}>
          Save what is ticked
        </button>
      </div>
    </form>
  );
}

interface Props {
  meeting: MeetingRecord;
  say: (message: string) => void;
  onSaved: () => void;
  onModels?: () => void;
  /** Whether a draft waits for the person's yes. */
  onWaits?: (waits: boolean) => void;
}

/** Who wrote the page, the button that has a model write it up, and the draft that waits. */
export function Minutes({ meeting, say, onSaved, onModels, onWaits }: Props) {
  const [look, setLook] = useState<MinutesLook | null>(null);
  const [template, setTemplate] = useState("");
  const [writing, setWriting] = useState(false);
  /** The draft whose sheet the person changed, and whether they were asked about losing that. */
  const [changed, setChanged] = useState("");
  const [asking, setAsking] = useState(false);
  const load = useCallback(
    () =>
      client.minutes(meeting.id).then(
        (found) => setLook(found?.templates ? found : null),
        () => setLook(null),
      ),
    [meeting.id],
  );
  useEffect(() => {
    void load();
  }, [load, meeting.version]);
  // Written right after the recording, while the page is already open.
  useEffect(() => {
    if (!look?.busy || writing) return;
    const timer = window.setTimeout(() => void load(), 3000);
    return () => window.clearTimeout(timer);
  }, [look, writing, load]);

  const waits = !!look?.draft && !look.draft.problem && groupsOf(look.draft).length > 0;
  useEffect(() => onWaits?.(waits), [waits]);

  const write = async () => {
    setAsking(false);
    setWriting(true);
    try {
      const { draft } = await client.writeMinutes(meeting.id, template || look?.template || "General");
      if (draft?.problem) say(draft.problem);
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not write the minutes");
    }
    setWriting(false);
  };

  const by = meeting.writtenBy
    ? `Written by ${meeting.writtenBy} and accepted by you.`
    : "Written by Mercury's own rules, or by you. No model wrote this page.";
  if (!look) return null;
  const draft = look.draft;
  const found = draft && !draft.problem ? groupsOf(draft).length : 0;
  const busy = writing || look.busy;
  const sheet = draft ? JSON.stringify(draft) : "";
  const edited = !!found && changed === sheet;

  return (
    <div className="panel-card" style={{ padding: 12, gap: 8 }} role="group" aria-label="Minutes">
      <span style={{ fontSize: 12.5, color: "var(--ink-secondary)" }}>{by}</span>
      <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
        <select className="input" aria-label="Template" value={template || look.template} onChange={(e) => setTemplate(e.target.value)}>
          {look.templates.map((name) => (
            <option key={name}>{name}</option>
          ))}
        </select>
        <button type="button" className="btn sm" disabled={busy || !look.model} onClick={() => (edited ? setAsking(true) : void write())}>
          {busy ? "Writing…" : draft || meeting.writtenBy ? "Write the summary again" : "Write the summary"}
        </button>
      </div>
      {asking && edited ? (
        <div role="alert" style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
          <span>Your changes on the sheet would be lost.</span>
          <button type="button" className="btn sm" onClick={() => void write()}>
            Write it anyway
          </button>
          <button type="button" className="btn ghost sm" onClick={() => setAsking(false)}>
            Keep my changes
          </button>
        </div>
      ) : null}
      <small style={{ color: "var(--ink-muted)" }}>
        {!look.model
          ? look.unavailable ||
            (runsTheCompany()
              ? "No model is chosen for your second brain, and the agents' model is a separate choice. Choose one under Connections, Models, to have it write the summary."
              : "No model is chosen for the second brain. The owner of this server chooses it under Connections, Models.")
          : look.leaves
            ? `Writing sends the transcript to ${look.model}, outside this computer.`
            : `${look.model} writes it on this computer.`}
      </small>
      {!look.model && onModels && runsTheCompany() ? (
        <button type="button" className="btn ghost sm" style={{ alignSelf: "flex-start" }} onClick={onModels}>
          Open Models
        </button>
      ) : null}
      {draft?.problem ? <span role="alert" className="recorder-problem">{draft.problem}</span> : null}
      {draft && !draft.problem && draft.dropped ? (
        <small>{count(draft.dropped, "entry", "entries")} left out because the transcript does not say them.</small>
      ) : null}
      {draft?.cut ? <small>This meeting is very long. Only its first part was read.</small> : null}
      {draft && !draft.problem && !found ? <span>The model found nothing that the transcript says.</span> : null}
      {draft && found ? (
        <Sheet
          key={sheet}
          meeting={meeting}
          draft={draft}
          say={say}
          onChanged={() => setChanged(sheet)}
          onDone={() => {
            onSaved();
            void load();
          }}
        />
      ) : null}
    </div>
  );
}
