// What the Meetings page shows across meetings: filters, open promises and repeating series.

import { type ReactNode, useState } from "react";
import type { MeetingRecord } from "../api/client";
import { count } from "../words";

export interface Filters {
  person: string;
  day: string;
  series: string;
  speaker: string;
}

export const NO_FILTERS: Filters = { person: "", day: "", series: "", speaker: "" };

/** A part that is folded away. What is in it is made only while it is open. */
function Fold({ title, children }: { title: string; children: () => ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <details className="meeting-fold" onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary>{title}</summary>
      {open ? children() : null}
    </details>
  );
}

const SAID = /^(?:\[[\d:]+\]\s*)?([^:[\]]{2,40}): /;
const speakerOf = (line: string) => SAID.exec(line)?.[1] ?? "";
const timed = (meeting: MeetingRecord) => (meeting.transcript ?? "").split("\n").filter((line) => line.startsWith("["));
const speakers = (meeting: MeetingRecord) => timed(meeting).map(speakerOf).filter(Boolean);
const sorted = (names: string[]) => [...new Set(names)].sort((a, b) => a.localeCompare(b));
const oldestFirst = (meetings: MeetingRecord[]) => [...meetings].sort((a, b) => a.date.localeCompare(b.date));

export function filtered(meetings: MeetingRecord[], { person, day, series, speaker }: Filters): MeetingRecord[] {
  const wanted = person.trim().toLowerCase();
  return meetings.filter((m) => {
    const names = [...m.attendees, ...m.actionItems.map((a) => a.owner ?? "")];
    return (
      (!wanted || names.some((name) => name.toLowerCase().includes(wanted))) &&
      (!day || m.date === day) &&
      (!series || m.series === series) &&
      (!speaker || speakers(m).includes(speaker))
    );
  });
}

export function MeetingFilters({ meetings, filters, onChange }: { meetings: MeetingRecord[]; filters: Filters; onChange: (next: Filters) => void }) {
  const set = (patch: Partial<Filters>) => onChange({ ...filters, ...patch });
  const choice = (label: string, key: "series" | "speaker", names: string[]) =>
    names.length ? (
      <label className="field">
        <span className="field-label">{label}</span>
        <select className="input" value={filters[key]} onChange={(e) => set({ [key]: e.target.value })}>
          <option value="">All</option>
          {names.map((name) => (
            <option key={name}>{name}</option>
          ))}
        </select>
      </label>
    ) : null;
  return (
    <details className="meeting-fold">
      <summary>Filter</summary>
      <label className="field">
        <span className="field-label">Person</span>
        <input className="input" value={filters.person} onChange={(e) => set({ person: e.target.value })} />
      </label>
      <label className="field">
        <span className="field-label">Day</span>
        <input className="input" type="date" value={filters.day} onChange={(e) => set({ day: e.target.value })} />
      </label>
      {choice("Series", "series", sorted(meetings.flatMap((m) => m.series ?? [])))}
      {choice("Speaker", "speaker", sorted(meetings.flatMap(speakers)))}
    </details>
  );
}

const MINE = ["you", "me", "i"];

/** Who an open action waits on. "I will" said by a named voice is that person. */
export function promiser(meeting: MeetingRecord, action: MeetingRecord["actionItems"][number]): string {
  let who = action.owner ?? "";
  if (!who && /^(i|i'll|je|j'vais)\b/i.test(action.text)) {
    who = speakerOf(timed(meeting).find((line) => line.includes(action.text)) ?? "");
  }
  return MINE.includes(who.toLowerCase()) ? "Yours" : who;
}

export function Promises({ meetings, onOpen }: { meetings: MeetingRecord[]; onOpen: (id: string) => void }) {
  const open = oldestFirst(meetings).flatMap((meeting) =>
    meeting.actionItems.filter((a) => !a.done).map((action) => ({ meeting, action, who: promiser(meeting, action) })),
  );
  if (!open.length) return null;
  // Yours first, then theirs by name, then what nobody was named for.
  const rank = (who: string) => (who === "Yours" ? 0 : who ? 1 : 2);
  const people = [...new Set(open.map((p) => p.who))].sort((a, b) => rank(a) - rank(b) || a.localeCompare(b));
  return (
    <Fold title={`Open promises (${open.length})`}>
      {() => people.map((who) => (
        <div key={who} role="group" aria-label={who || "Nobody named"}>
          <strong>{who || "Nobody named"}</strong>
          <ul className="item-list">
            {open
              .filter((p) => p.who === who)
              .map((p, i) => (
                <li key={i}>
                  <button type="button" className="meeting-line" onClick={() => onOpen(p.meeting.id)}>
                    {p.action.text}
                    <small>
                      {p.meeting.title} · {p.meeting.date}
                    </small>
                  </button>
                </li>
              ))}
          </ul>
        </div>
      ))}
    </Fold>
  );
}

interface SeriesProps {
  meeting: MeetingRecord;
  meetings: MeetingRecord[];
  onOpen: (id: string) => void;
  /** A name, `-` for no series, or empty to leave it to Mercury. */
  onCorrect: (series: string) => void;
}

/** The meetings that repeat with this one: what was decided over time and what is still open. */
export function Series({ meeting, meetings, onOpen, onCorrect }: SeriesProps) {
  const [name, setName] = useState(meeting.series ?? "");
  const all = oldestFirst(meetings.filter((m) => meeting.series && m.series === meeting.series));
  const decided = all.flatMap((m) => m.decisions.map((text) => ({ m, text })));
  const carried = all
    .filter((m) => m.id !== meeting.id && m.date <= meeting.date)
    .flatMap((m) => m.actionItems.filter((a) => !a.done).map((a) => ({ m, text: a.text })));
  const list = (title: string, lines: { m: MeetingRecord; text: string }[]) =>
    lines.length ? (
      <div role="group" aria-label={title}>
        <strong>{title}</strong>
        <ul className="item-list">
          {lines.map(({ m, text }, i) => (
            <li key={i}>
              <button type="button" className="meeting-line" onClick={() => onOpen(m.id)}>
                {text}
                <small>{m.date}</small>
              </button>
            </li>
          ))}
        </ul>
      </div>
    ) : null;
  return (
    <Fold title={meeting.series ? `Series: ${meeting.series} · ${count(all.length, "meeting")}` : "Not part of a series"}>
      {() => <>
      {list("Decisions over time", decided)}
      {list("Carried over", carried)}
      <form
        className="meeting-series"
        onSubmit={(e) => {
          e.preventDefault();
          onCorrect(name.trim());
        }}
      >
        <label className="field">
          <span className="field-label">Series of this meeting</span>
          <input className="input" list="meeting-series-names" value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        <datalist id="meeting-series-names">
          {sorted(meetings.flatMap((m) => m.series ?? [])).map((s) => (
            <option key={s} value={s} />
          ))}
        </datalist>
        <button type="submit" className="btn sm">
          Save series
        </button>
        {meeting.series ? (
          <button type="button" className="btn ghost sm" onClick={() => onCorrect("-")}>
            Not part of this series
          </button>
        ) : null}
      </form>
      </>}
    </Fold>
  );
}
