// Before a meeting: what comes up, what Mercury knows about it, and the agenda. Everything here
// works with no calendar and no invitation.
import { useEffect, useState } from "react";
import { cover, LONGEST, points, tooLong } from "../agenda";
import { client, type Brief, type BriefLine, type Coming, type Upcoming } from "../api/client";
import { useKept } from "../kept";
import { sourceRoute } from "../places";
import type { Host } from "../Section";

interface Props {
  title: string;
  /** The attendees filled in. */
  people: string[];
  onTitle: (title: string) => void;
  onPerson: (name: string) => void;
  onMeeting: (id: string) => void;
  host?: Host;
  say: (message: string) => void;
}

const base64 = (bytes: Uint8Array) => {
  let binary = "";
  for (let at = 0; at < bytes.length; at += 32768) binary += String.fromCharCode(...bytes.subarray(at, at + 32768));
  return btoa(binary);
};

const why = (ex: unknown, or: string) => (ex instanceof Error ? ex.message : or);

const when = (event: Upcoming) =>
  new Date(event.start).toLocaleString(undefined, {
    weekday: "short",
    day: "numeric",
    month: "short",
    ...(event.allDay ? {} : { hour: "2-digit", minute: "2-digit" }),
  });

const notes = (count: number) => `${count} ${count === 1 ? "note" : "notes"}`;
/** How many notes the brief did not use, and why. Which ones is not said. */
const leftOut = ({ closed, locked }: NonNullable<Brief["leftOut"]>) => {
  const parts = [closed ? `${notes(closed)} closed to agents` : "", locked ? `${notes(locked)} that are locked` : ""].filter(Boolean);
  return parts.length ? <small>Left out: {parts.join(" and ")}.</small> : null;
};

export function BeforeCall({ title, people, onTitle, onPerson, onMeeting, host, say }: Props) {
  const [coming, setComing] = useState<Coming | null>(null);
  const [agenda, setAgenda] = useKept("meeting.agenda");
  // Who was invited to the event the person picked. A hint, so they are not attendees until added.
  const [invited, setInvited] = useState<string[]>([]);
  const [brief, setBrief] = useState<{ title: string; found: Brief } | null>(null);
  const [worded, setWorded] = useState<{ text: string; model: string } | null>(null);
  const [busy, setBusy] = useState(false);

  const look = () =>
    client.upcoming().then(
      (answer) => setComing(Array.isArray(answer?.events) ? answer : null),
      () => setComing(null),
    );
  useEffect(() => void look(), []);

  const addCalendar = async (input: HTMLInputElement) => {
    const file = input.files?.[0];
    if (!file) return;
    try {
      const saved = await client.captureFile(file.name, base64(new Uint8Array(await file.arrayBuffer())));
      say(saved.refused?.[0] ?? saved.message);
      await look();
    } catch (ex) {
      say(why(ex, "Could not add the calendar file"));
    }
    input.value = "";
  };

  const added = new Set(people.map((name) => name.toLowerCase()));
  const offered = invited.filter((name) => !added.has(name.toLowerCase()));

  const prepare = async () => {
    setBusy(true);
    try {
      const found = (await host!.meeting!("brief", { title: title.trim(), people: [...people, ...offered] })) as Brief;
      setBrief({ title: title.trim(), found });
      setWorded(null);
    } catch (ex) {
      say(why(ex, "Could not prepare the brief"));
    } finally {
      setBusy(false);
    }
  };

  const found = brief?.found;
  const lines = found
    ? [
        ...found.earlier.map((m) => `Earlier meeting: ${m.title}, ${m.date}`),
        ...found.mine.map((l) => `I still owe: ${l.text}`),
        ...found.theirs.map((l) => `${l.who} still owes: ${l.text}`),
        ...found.decisions.map((l) => `Decided: ${l.text}`),
        ...found.notes.map((n) => `Related note: ${n.title}`),
      ]
    : [];

  const word = async () => {
    setBusy(true);
    try {
      setWorded(await client.briefWords(brief!.title, lines));
    } catch (ex) {
      say(why(ex, "Could not word the brief"));
    } finally {
      setBusy(false);
    }
  };

  const open = (store: BriefLine["store"], source: string) => {
    if (store === "meeting") return onMeeting(source);
    if (store === "note") return host?.go(sourceRoute("note", source)!);
    host?.openKnowledge?.(source);
  };

  const list = (heading: string, items: BriefLine[]) =>
    items.length ? (
      <div>
        <strong style={{ fontSize: 12.5 }}>{heading}</strong>
        <ul className="item-list">
          {items.map((line, i) => (
            <li key={i} className="item-row" style={{ fontSize: 12.5 }}>
              <span>{line.text}</span>
              <button type="button" className="btn ghost sm" onClick={() => open(line.store, line.source)}>
                {line.title}
              </button>
            </li>
          ))}
        </ul>
      </div>
    ) : null;

  const agendaPoints = points(agenda);

  return (
    <section className="panel-card" aria-label="Before the meeting" style={{ padding: 12, gap: 10 }}>
      {coming?.events.length ? (
        <div>
          <strong style={{ fontSize: 12.5 }}>Coming up in your calendar</strong>
          <ul className="item-list">
            {coming.events.slice(0, 5).map((event) => (
              <li key={`${event.start} ${event.title}`} className="item-row" style={{ fontSize: 12.5 }}>
                <span>
                  {when(event)} · {event.title} <small>({event.from})</small>
                </span>
                <button
                  type="button"
                  className="btn sm"
                  aria-label={`Prepare for ${event.title}`}
                  onClick={() => {
                    onTitle(event.title);
                    setInvited(event.invited);
                    setBrief(null);
                  }}
                >
                  Use
                </button>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      {coming?.problem ? <p role="alert">{coming.problem}</p> : null}
      {coming && (!coming.mac || coming.problem) ? (
        <div>
          <label className="btn sm" style={{ cursor: "pointer" }}>
            Add a calendar file
            <input type="file" accept=".ics" className="file-input" onChange={(e) => void addCalendar(e.target)} />
          </label>
        </div>
      ) : null}

      {offered.length ? (
        <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center", fontSize: 12.5 }}>
          <span>Invited, add who is there:</span>
          {offered.map((name) => (
            <button key={name} type="button" className="btn ghost sm" onClick={() => onPerson(name)}>
              Add {name}
            </button>
          ))}
        </div>
      ) : null}

      <label className="field">
        <span className="field-label">Agenda, one point per line</span>
        <textarea className="input" rows={3} value={agenda} onChange={(e) => setAgenda(e.target.value)} />
      </label>
      {agendaPoints.length ? (
        <div role="group" aria-label="Agenda points">
          {agendaPoints.map((point, i) => (
            <label key={i} className="recorder-row">
              <input type="checkbox" checked={point.covered} onChange={(e) => setAgenda(cover(agenda, i, e.target.checked))} />
              {point.text}
            </label>
          ))}
          <small>Points not ticked become the meeting's open questions.</small>
          {agendaPoints.some((point) => tooLong(point.text)) ? (
            <small>A point is very long. Only its first {LONGEST} characters go into a recorded meeting's note.</small>
          ) : null}
        </div>
      ) : null}

      {host?.meeting ? (
        <div>
          <button type="button" className="btn sm" disabled={busy || (!title.trim() && !people.length && !offered.length)} onClick={() => void prepare()}>
            Prepare the brief
          </button>
        </div>
      ) : null}

      {found ? (
        <div role="region" aria-label="Brief" style={{ display: "flex", flexDirection: "column", gap: 8 }}>
          {lines.length ? <small>Found by Mercury's rules in your records.</small> : <p>Nothing is known about this meeting yet.</p>}
          {found.leftOut ? leftOut(found.leftOut) : null}
          {found.earlier.length ? (
            <div>
              <strong style={{ fontSize: 12.5 }}>Earlier meetings</strong>
              <ul className="item-list">
                {found.earlier.map((m) => (
                  <li key={m.id} className="item-row" style={{ fontSize: 12.5 }}>
                    <button type="button" className="btn ghost sm" onClick={() => onMeeting(m.id)}>
                      {m.title}
                    </button>
                    <small>
                      {m.date}, {m.why === "series" ? "same series" : "same people"}
                    </small>
                  </li>
                ))}
              </ul>
            </div>
          ) : null}
          {list("You still owe", found.mine)}
          {list("They still owe", found.theirs)}
          {list("Decisions", found.decisions)}
          {found.notes.length ? (
            <div>
              <strong style={{ fontSize: 12.5 }}>Related notes</strong>
              <ul className="item-list">
                {found.notes.map((n) => (
                  <li key={n.id} className="item-row">
                    <button type="button" className="btn ghost sm" onClick={() => open("note", n.id)}>
                      {n.title}
                    </button>
                  </li>
                ))}
              </ul>
            </div>
          ) : null}
          {lines.length && coming?.model ? (
            <div>
              <button type="button" className="btn sm" disabled={busy} onClick={() => void word()}>
                Word it with {coming.model}
              </button>
            </div>
          ) : null}
          {worded ? (
            <blockquote>
              <p>{worded.text}</p>
              <small>A draft by {worded.model} from the lines above.</small>
            </blockquote>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}
