import { useState } from "react";
import { client, type MeetingRecord } from "../api/client";

const lines = (text: string) =>
  text
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);

const LISTS = [
  ["decisions", "Decisions, one per line"],
  ["actions", "Actions, one per line. Start a finished one with [x]"],
  ["risks", "Risks, one per line"],
  ["questions", "Open questions, one per line"],
] as const;

const formOf = (from: MeetingRecord) => ({
  title: from.title,
  date: from.date,
  department: from.department ?? "",
  attendees: from.attendees.join(", "),
  summary: from.summary,
  decisions: from.decisions.join("\n"),
  actions: from.actionItems.map((a) => `${a.done ? "[x] " : ""}${a.text}`).join("\n"),
  risks: from.risks.join("\n"),
  questions: (from.questions ?? []).join("\n"),
  transcript: from.transcript,
});

/** An editor just opened. It holds the meeting it was made from, so a later change is noticed. */
export const draftOf = (from: MeetingRecord) => JSON.stringify({ from, form: formOf(from) });

interface Props {
  meeting: MeetingRecord;
  /** What is typed, kept by the page until it is saved or thrown away. */
  draft: string;
  onDraft: (draft: string) => void;
  onSaved: () => void;
  onCancel: () => void;
  say: (message: string) => void;
}

/** Every part of a meeting note. A save names the version it was made from. */
export function MeetingEdit({ draft, onDraft, onSaved, onCancel, say }: Props) {
  const { from, form } = JSON.parse(draft) as { from: MeetingRecord; form: ReturnType<typeof formOf> };
  const [saving, setSaving] = useState(false);
  const field = (key: keyof typeof form) => ({
    value: form[key],
    onChange: (e: { target: { value: string } }) => {
      const value = e.target.value;
      onDraft(JSON.stringify({ from, form: { ...form, [key]: value } }));
    },
  });

  const save = async () => {
    setSaving(true);
    try {
      await client.updateMeeting(from.id, {
        title: form.title.trim(),
        date: form.date,
        department: form.department.trim(),
        attendees: form.attendees
          .split(",")
          .map((name) => name.trim())
          .filter(Boolean),
        summary: form.summary,
        decisions: lines(form.decisions),
        actionItems: lines(form.actions).map((line) => ({
          text: line.replace(/^\[[xX ]\]\s*/, ""),
          done: /^\[[xX]\]/.test(line),
        })),
        risks: lines(form.risks),
        questions: lines(form.questions),
        transcript: form.transcript,
        version: from.version,
      });
      say("Saved the meeting");
      onSaved();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save the meeting");
      setSaving(false);
    }
  };

  return (
    <form
      aria-label="Edit meeting"
      style={{ display: "flex", flexDirection: "column", gap: 12 }}
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <div className="fields">
        <label className="field">
          <span className="field-label">Title</span>
          <input className="input" {...field("title")} />
        </label>
        <label className="field">
          <span className="field-label">Day</span>
          <input className="input" type="date" {...field("date")} />
        </label>
        <label className="field">
          <span className="field-label">Department</span>
          <input className="input" {...field("department")} />
        </label>
        <label className="field">
          <span className="field-label">People, separated by commas</span>
          <input className="input" {...field("attendees")} />
        </label>
      </div>
      <label className="field">
        <span className="field-label">Summary</span>
        <textarea className="input" rows={3} {...field("summary")} />
      </label>
      {LISTS.map(([key, label]) => (
        <label className="field" key={key}>
          <span className="field-label">{label}</span>
          <textarea className="input" rows={3} {...field(key)} />
        </label>
      ))}
      <label className="field">
        <span className="field-label">What was said</span>
        <textarea className="input" rows={10} {...field("transcript")} />
      </label>
      <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
        <button type="button" className="btn ghost" onClick={onCancel}>
          Cancel
        </button>
        <button type="submit" className="btn primary" disabled={saving || !form.title.trim()}>
          Save changes
        </button>
      </div>
    </form>
  );
}
