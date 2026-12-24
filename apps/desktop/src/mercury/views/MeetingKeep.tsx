// Locking a meeting, how long its sound and transcript live, playing from a line, and deleting a
// meeting from every place it is in.

import { Lock } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { client, type LockedMeeting, type MeetingPlaces, type MeetingRecord } from "../api/client";
import { offered } from "../../place";
import { SentToCompanies } from "../components/SendToCompany";
import type { Host } from "../Section";
import { count } from "../words";
import { SharedHere } from "./AfterCall";

type Say = (message: string) => void;
const reason = (ex: unknown, otherwise: string) => (ex instanceof Error ? ex.message : otherwise);

/** How long sound and transcripts live, for every meeting. */
export function KeepSettings({ say }: { say: Say }) {
  const [keep, setKeep] = useState<{ soundDays: number; transcriptDays: number } | null>(null);
  useEffect(() => {
    client.meetingKeep().then(
      (found) => typeof found?.soundDays === "number" && setKeep(found),
      () => {},
    );
  }, []);
  const [removes, setRemoves] = useState(0);
  if (!keep) return null;
  const save = (confirmed: boolean) =>
    client.setMeetingKeep({ ...keep, confirmed }).then(
      (saved) => {
        setRemoves(saved?.removes ?? 0);
        if (!saved?.removes) say("Saved how long meetings are kept");
      },
      (ex) => say(reason(ex, "Could not save")),
    );
  const field = (label: string, key: "soundDays" | "transcriptDays") => (
    <label className="field">
      <span className="field-label">{label}</span>
      <input
        className="input"
        type="number"
        min={0}
        max={3650}
        value={keep[key]}
        onChange={(e) => {
          setRemoves(0);
          setKeep({ ...keep, [key]: Math.max(0, Math.round(Number(e.target.value)) || 0) });
        }}
      />
    </label>
  );
  return (
    <details className="meeting-fold">
      <summary>How long to keep</summary>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void save(false);
        }}
      >
        {offered("dictation") ? field("Days to keep the sound (0 deletes it once the note is made)", "soundDays") : null}
        {field("Days to keep a transcript (0 keeps it)", "transcriptDays")}
        <button type="submit" className="btn sm">
          Save
        </button>
        {removes ? (
          <div role="alert">
            <p className="mind-note">
              Saving this removes the transcript of {count(removes, "meeting")} now. It cannot be brought back. Summaries and decisions stay.
            </p>
            <button type="button" className="btn sm danger" onClick={() => void save(true)}>
              Save and remove
            </button>
          </div>
        ) : null}
      </form>
    </details>
  );
}

interface PassphraseProps {
  label: string;
  action: string;
  /** A new passphrase is typed twice: one that is lost loses the meeting. */
  twice?: boolean;
  onSubmit: (passphrase: string) => Promise<void>;
  /** Closes the form, by the button or with Escape. */
  onCancel?: () => void;
  children?: ReactNode;
}

function Passphrase({ label, action, twice = false, onSubmit, onCancel, children }: PassphraseProps) {
  const [passphrase, setPassphrase] = useState("");
  const [repeated, setRepeated] = useState("");
  const ready = passphrase.length >= 12 && (!twice || passphrase === repeated);
  const [busy, setBusy] = useState(false);
  return (
    <form
      className="meeting-series"
      aria-label={label}
      onKeyDown={(e) => e.key === "Escape" && onCancel?.()}
      onSubmit={(e) => {
        e.preventDefault();
        if (!ready) return;
        setBusy(true);
        void onSubmit(passphrase).finally(() => setBusy(false));
      }}
    >
      {children}
      <label className="field">
        <span className="field-label">Passphrase</span>
        <input className="input" type="password" autoComplete="off" autoFocus={!!onCancel} value={passphrase} onChange={(e) => setPassphrase(e.target.value)} />
      </label>
      {twice ? <p className="mind-note">At least 12 characters.</p> : null}
      {twice ? (
        <>
          <label className="field">
            <span className="field-label">Type it again</span>
            <input className="input" type="password" autoComplete="off" value={repeated} onChange={(e) => setRepeated(e.target.value)} />
          </label>
          <p role="status" className="mind-note">
            {repeated && !passphrase.startsWith(repeated) ? "The two passphrases are different." : ""}
          </p>
        </>
      ) : null}
      <button type="submit" className="btn sm" disabled={busy || !ready}>
        {action}
      </button>
      {onCancel ? (
        <button type="button" className="btn ghost sm" onClick={onCancel}>
          Cancel
        </button>
      ) : null}
    </form>
  );
}

export function LockMeeting({ meeting, say, onDone }: { meeting: MeetingRecord; say: Say; onDone: () => void }) {
  const [open, setOpen] = useState(false);
  if (!open)
    return (
      <button type="button" className="btn sm" onClick={() => setOpen(true)}>
        <Lock size={13} /> Lock
      </button>
    );
  return (
    <Passphrase
      label="Lock this meeting"
      action="Lock meeting"
      twice
      onCancel={() => setOpen(false)}
      onSubmit={(passphrase) =>
        client.lockMeeting(meeting.id, passphrase).then(
          () => {
            say("Locked the meeting");
            onDone();
          },
          (ex) => say(reason(ex, "Could not lock the meeting")),
        )
      }
    >
      <p className="mind-note">
        The note, its transcript, its kept sound and the tasks made from it are locked together. What was already sent stays where it was sent.
        Nobody can recover a forgotten passphrase.
      </p>
    </Passphrase>
  );
}

/** Locked meetings show nothing about themselves but that they are there. */
export function LockedMeetings({ revision, say, onChanged }: { revision: unknown; say: Say; onChanged: () => void }) {
  const [locked, setLocked] = useState<LockedMeeting[]>([]);
  const [asked, setAsked] = useState("");
  const load = () =>
    client.meetings().then(
      (found) => setLocked(found?.locked ?? []),
      () => {},
    );
  useEffect(() => {
    void load();
  }, [revision]);
  if (!locked.length) return null;
  return (
    <div role="group" aria-label="Locked meetings">
      {locked.map((meeting) => (
        <div key={meeting.id} className="note-list-card">
          <span className="note-list-title">
            <Lock size={12} /> Locked meeting
          </span>
          <span className="note-list-meta">
            <span>locked {meeting.lockedAt.slice(0, 10)}</span>
          </span>
          {asked === meeting.id ? (
            <>
              <Passphrase
                label="Unlock this meeting"
                action="Unlock"
                onSubmit={(passphrase) =>
                  client.unlockMeeting(meeting.id, passphrase).then(
                    () => {
                      say("Unlocked the meeting");
                      void load();
                      onChanged();
                    },
                    (ex) => say(reason(ex, "Could not unlock the meeting")),
                  )
                }
              />
              <button
                type="button"
                className="btn ghost sm"
                onClick={() =>
                  client.deleteFromPlaces(meeting.id, { note: true }).then(
                    () => {
                      say("Moved the locked meeting to the trash. Its kept sound is deleted.");
                      void load();
                    },
                    (ex) => say(reason(ex, "Could not delete meeting")),
                  )
                }
              >
                Delete without opening
              </button>
            </>
          ) : (
            <button type="button" className="btn sm" onClick={() => setAsked(meeting.id)}>
              Open
            </button>
          )}
        </div>
      ))}
    </div>
  );
}

/** Lists every place the meeting is in, and does what is ticked. */
interface Deleting {
  meeting: MeetingRecord;
  host?: Host;
  say: Say;
  onDone: (gone: boolean) => void;
  onCancel: () => void;
}

export function DeleteMeeting({ meeting, host, say, onDone, onCancel }: Deleting) {
  const [places, setPlaces] = useState<MeetingPlaces | null>(null);
  const [ticked, setTicked] = useState({ note: true, transcript: false, sound: true, tasks: false });
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    client.meetingPlaces(meeting.id).then(setPlaces, (ex) => {
      say(reason(ex, "Could not look up where this meeting is"));
      onCancel();
    });
  }, [meeting.id]);
  if (!places) return <p role="status">Looking up where this meeting is…</p>;
  // Without its note nothing reaches the sound, so it goes with the note.
  const chosen = { ...ticked, sound: Boolean(places.sound) && (ticked.sound || ticked.note) };
  const box = (key: keyof typeof ticked, label: string, fixed = false) => (
    <label className="recorder-row">
      <input type="checkbox" checked={chosen[key] || fixed} disabled={fixed} onChange={(e) => setTicked({ ...ticked, [key]: e.target.checked })} />
      {label}
    </label>
  );
  return (
    <form
      aria-label="Delete meeting"
      className="panel-card"
      style={{ padding: 12, gap: 8 }}
      onSubmit={(e) => {
        e.preventDefault();
        setBusy(true);
        client.deleteFromPlaces(meeting.id, chosen).then(
          () => {
            say(chosen.note ? "Moved the meeting to the trash" : "Deleted what was ticked");
            onDone(chosen.note);
          },
          (ex) => {
            say(reason(ex, "Could not delete meeting"));
            setBusy(false);
          },
        );
      }}
    >
      <strong>This meeting is in these places</strong>
      {box("note", "The note, with its transcript. It goes to the trash and can be restored.")}
      {places.transcript && !chosen.note ? box("transcript", "Only the transcript. It is deleted for good; the summary and decisions stay.") : null}
      {places.sound
        ? box("sound", `The kept sound, ${count(Math.max(1, Math.round(places.sound.seconds / 60)), "minute")}. It is deleted for good.`, chosen.note)
        : null}
      {places.tasks.length ? box("tasks", `${count(places.tasks.length, "task")} made from it: ${places.tasks.map((t) => t.title).join(", ")}`) : null}
      {places.sentTo ? <p className="mind-note">It was also sent to {places.sentTo}. Deleting here does not take that back.</p> : null}
      <SentToCompanies kind="meeting" id={meeting.id} />
      <SharedHere id={meeting.id} host={host} say={say} />
      <div style={{ display: "flex", gap: 8 }}>
        <button type="submit" className="btn sm danger" disabled={busy || !(chosen.note || chosen.transcript || chosen.sound || chosen.tasks)}>
          Delete what is ticked
        </button>
        <button type="button" className="btn ghost sm" onClick={onCancel}>
          Cancel
        </button>
      </div>
    </form>
  );
}

const STAMP = /^\[(?:(\d+):)?(\d+):(\d\d)\]/;
/** Seconds of the sound asked for at a time. */
const PIECE = 30;

/** The transcript of a meeting whose sound is kept: a press on a line plays from there. */
export function Spoken({ meeting, passage, say, plain }: { meeting: MeetingRecord; passage: string; say: Say; plain: ReactNode }) {
  const [sound, setSound] = useState<MeetingPlaces["sound"]>(null);
  const [playing, setPlaying] = useState<number | null>(null);
  const player = useRef<HTMLAudioElement | null>(null);
  const turn = useRef(0);
  const stop = () => {
    turn.current += 1;
    player.current?.pause();
    player.current = null;
    setPlaying(null);
  };
  useEffect(() => {
    setSound(null);
    if (offered("dictation"))
      client.meetingPlaces(meeting.id).then(
        (found) => setSound(found?.sound ?? null),
        () => {},
      );
    return stop;
  }, [meeting.id, meeting.version]);
  const play = async (from: number, mine: number): Promise<void> => {
    try {
      const bytes = await client.meetingSound(meeting.id, from, PIECE);
      if (mine !== turn.current) return;
      const address = URL.createObjectURL(bytes);
      const audio = new Audio(address);
      player.current = audio;
      audio.onended = () => {
        URL.revokeObjectURL(address);
        if (sound && from + PIECE < sound.seconds) void play(from + PIECE, mine);
        else stop();
      };
      await audio.play();
    } catch (ex) {
      stop();
      say(reason(ex, "Could not play this"));
    }
  };
  if (!sound) return <pre className="code-block" style={{ maxHeight: 220 }}>{plain}</pre>;
  const marked = (line: string) => (passage && line.trim().length > 3 && passage.includes(line) ? <mark>{line}</mark> : line);
  return (
    <>
      {playing !== null ? (
        <button type="button" className="btn sm" onClick={stop}>
          Stop playing
        </button>
      ) : null}
      <pre className="code-block" style={{ maxHeight: 220 }}>
        {meeting.transcript.split("\n").map((line, i) => {
          const time = STAMP.exec(line);
          if (!time) return <span key={i}>{marked(line)}{"\n"}</span>;
          const from = Number(time[1] ?? 0) * 3600 + Number(time[2]) * 60 + Number(time[3]);
          return (
            <button
              key={i}
              type="button"
              className="meeting-said"
              aria-pressed={playing === i}
              onClick={() => {
                stop();
                setPlaying(i);
                void play(from, turn.current);
              }}
            >
              {marked(line)}
            </button>
          );
        })}
      </pre>
    </>
  );
}
