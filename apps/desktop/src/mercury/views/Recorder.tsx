import { FileAudio, Mic, Pause, Play, Square } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { can } from "../../native";
import { client } from "../api/client";
import { count } from "../words";
import { openedFolder } from "../kept";
import { type Meeting, speech } from "../audio";
import { OwnWords } from "./OwnWords";
import { SpeechChoice } from "./SpeechChoice";
import { clock, elapsed, files, inOrder, onPage, recorder, speaker, useRecorder, type Phase } from "../recorder";

const HEADING: Record<Phase, string> = {
  idle: "",
  starting: "Starting…",
  recording: "● Recording",
  paused: "Paused. Nothing is being recorded.",
  stopping: "Stopping…",
  writing: "Microphone off. Writing the transcript…",
  saving: "Saving the meeting note…",
};

const NOTICE =
  "I would like to record this meeting to write its notes. The sound stays on my computer and is deleted once the words are written. Please tell me if you would rather I did not.";

const LEFT: Record<string, string> = {
  recording: "Stop and make note",
  paused: "Stop and make note",
  interrupted: "Recover",
  failed: "Try again",
  done: "Make note",
};

/** Recordings that never became a note: cut off, failed, or not saved. */
function Unfinished({ idle, say }: { idle: boolean; say: (message: string) => void }) {
  const [left, setLeft] = useState<Meeting[]>([]);
  const [doomed, setDoomed] = useState("");
  const load = () =>
    speech.meetings().then(
      (all) => setLeft((all ?? []).filter((m) => m.id !== recorder.current() && m.status !== "transcribing")),
      () => {},
    );
  useEffect(() => {
    if (idle) void load();
  }, [idle]);
  if (!idle || !left.length) return null;
  const remove = async (id: string) => {
    if (doomed !== id) return setDoomed(id);
    try {
      await speech.deleteMeeting(id);
      await load();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not delete the recording");
    }
  };
  return (
    <div aria-label="Unfinished recordings" role="group">
      <strong style={{ fontSize: 12.5 }}>Unfinished recordings</strong>
      {left.map((m) => {
        const name = m.title || new Date(m.started).toLocaleString();
        // Its note is made, so what is left to do is to put its sound away.
        const unkept = Boolean(m.note) && !m.keepAudio;
        const action = unkept ? "Keep the sound" : LEFT[m.status];
        return (
          <div key={m.id} className="recorder-row">
            <span>{name}</span>
            {unkept ? <span>The note is made. Its sound is not kept yet.</span> : null}
            <button type="button" className="btn sm" aria-label={`${action}: ${name}`} onClick={() => void recorder.takeUp(m)}>
              {action}
            </button>
            <button type="button" className="btn ghost sm" aria-label={`${doomed === m.id ? "Delete for good" : "Delete"}: ${name}`} onClick={() => void remove(m.id)}>
              {doomed === m.id ? "Delete for good" : "Delete"}
            </button>
          </div>
        );
      })}
    </div>
  );
}

interface Props {
  /** True while dictation has the microphone. */
  dictating: boolean;
  onSetupSpeech: () => void;
  say: (message: string) => void;
}

export function Recorder({ dictating, onSetupSpeech, say }: Props) {
  const state = useRecorder();
  const { phase } = state;
  const [asking, setAsking] = useState(false);
  const [agreed, setAgreed] = useState(false);
  const [soundDays, setSoundDays] = useState(0);
  useEffect(() => {
    client.meetingKeep().then(
      (keep) => setSoundDays(Number(keep?.soundDays) || 0),
      () => {},
    );
  }, []);
  const [, tick] = useState(0);
  const chooser = useRef<HTMLInputElement>(null);
  const both = can("computerSound");
  const listening = phase === "recording" || phase === "paused";
  // The microphone hears everybody in a room. Only beside the computer's side is it "You".
  const sides = state.computer || state.lines.some((line) => line.speaker === "others");

  useEffect(() => onPage(), []);
  useEffect(() => void recorder.adopt(), []);
  useEffect(() => {
    if (phase !== "recording") return;
    const timer = window.setInterval(() => tick((n) => n + 1), 1000);
    return () => window.clearInterval(timer);
  }, [phase]);

  const ask = (on: boolean) => {
    // Agreed anew for every recording.
    setAgreed(false);
    setAsking(on);
  };
  const start = async () => {
    const answer = recorder.start(agreed);
    ask(false);
    if ((await answer) === "no-model") onSetupSpeech();
  };
  const transcribe = async (chosen: File[]) => {
    if (chosen.length && (await files.add(chosen)) === "no-model") onSetupSpeech();
  };

  return (
    <div className="recorder">
      {phase === "idle" && !asking ? (
        <div className="recorder-row">
          <button type="button" className="btn pousse sm" disabled={dictating} onClick={() => ask(true)}>
            <Mic size={13} aria-hidden /> Record meeting
          </button>
          <button type="button" className="btn sm" onClick={() => chooser.current?.click()}>
            <FileAudio size={13} aria-hidden /> Transcribe audio or video
          </button>
          <span>or drop a file on this page</span>
          <input
            ref={chooser}
            type="file"
            accept="audio/*,video/*"
            multiple
            hidden
            data-testid="lb-audio-file"
            onChange={(e) => {
              void transcribe(Array.from(e.target.files ?? []));
              e.target.value = "";
            }}
          />
        </div>
      ) : null}

      {phase === "idle" ? (
        <>
          <SpeechChoice />
          <OwnWords say={say} />
        </>
      ) : null}

      {phase === "idle" && asking ? (
        <fieldset onKeyDown={(e) => e.key === "Escape" && ask(false)}>
          <legend>Before recording</legend>
          <span>
            {both
              ? "Mercury records your microphone and the sound this computer plays."
              : "Microphone only: a browser cannot hear what the computer plays. Use the Mac app to record both sides."}{" "}
            {soundDays > 0
              ? `The sound stays on this computer, locked away, and is deleted after ${count(soundDays, "day")}.`
              : "The sound stays on this computer and is deleted once the transcript is written."}
          </span>
          <div className="recorder-row">
            <button
              type="button"
              className="btn ghost sm"
              onClick={() =>
                void navigator.clipboard.writeText(NOTICE).then(
                  () => say("Copied. Send it to the others yourself."),
                  () => say(NOTICE),
                )
              }
            >
              Copy a notice for the others
            </button>
          </div>
          <label className="recorder-row">
            <input type="checkbox" autoFocus checked={agreed} onChange={(e) => setAgreed(e.target.checked)} />
            Everyone in this meeting knows it is being recorded
          </label>
          <div className="recorder-row">
            <button type="button" className="btn primary sm" disabled={!agreed} onClick={() => void start()}>
              Start recording
            </button>
            <button type="button" className="btn ghost sm" onClick={() => ask(false)}>
              Not now
            </button>
          </div>
        </fieldset>
      ) : null}

      {phase !== "idle" ? (
        <div className="recorder-row">
          <strong role="status">{HEADING[phase]}</strong>
          {listening ? <time aria-label="Elapsed time">{clock(elapsed(state))}</time> : null}
          {listening ? <span>{state.computer ? "Microphone and computer sound" : "Microphone only"}</span> : null}
          {phase === "recording" ? (
            <button type="button" className="btn sm" onClick={() => void recorder.pause()}>
              <Pause size={13} aria-hidden /> Pause
            </button>
          ) : null}
          {phase === "paused" ? (
            <button type="button" className="btn sm" onClick={() => void recorder.resume()}>
              <Play size={13} aria-hidden /> Resume
            </button>
          ) : null}
          {listening || phase === "starting" ? (
            <button type="button" className="btn danger sm" autoFocus onClick={() => void recorder.stop()}>
              <Square size={13} aria-hidden /> Stop recording
            </button>
          ) : null}
        </div>
      ) : null}

      {listening ? (
        <div className="recorder-row">
          {(state.computer ? (["Your microphone", "The computer"] as const) : (["Your microphone"] as const)).map((side, i) => (
            <label key={side} className="recorder-row">
              {side}
              <meter aria-label={`Level of ${side.toLowerCase()}`} min={0} max={1} value={state.levels[i]} />
            </label>
          ))}
        </div>
      ) : null}
      {phase === "recording"
        ? ["your microphone", "the computer"].map((side, i) =>
            state.quiet[i] ? (
              <div key={side} role="alert" className="recorder-row recorder-problem">
                Nothing heard from {side} for 30 seconds.
              </div>
            ) : null,
          )
        : null}
      {state.warnings.map((warning) => (
        <div key={warning} role="alert" className="recorder-row recorder-problem">
          {warning}
        </div>
      ))}
      {state.problem ? (
        <div className="recorder-row">
          <span role="alert" className="recorder-problem">{state.problem}</span>
          {phase === "idle" ? (
            <button type="button" className="btn ghost sm" onClick={recorder.dismiss}>
              Dismiss
            </button>
          ) : null}
        </div>
      ) : null}

      {phase !== "idle" || state.lines.length ? (
        <ol className="recorder-lines" role="log" aria-label="Live transcript" tabIndex={0}>
          {inOrder(state.lines).map((line) => (
            <li key={line.seq}>
              {sides ? <strong>{speaker(line)}:</strong> : null} {line.text}
            </li>
          ))}
          {/* The sentence still being said. Its final words take this place. */}
          {state.drafts.map((draft, side) =>
            draft ? (
              <li key={`draft-${side}`}>
                <em>
                  {sides ? <strong>{side ? "Others" : "You"}:</strong> : null} {draft}…
                </em>
              </li>
            ) : null,
          )}
          {!state.lines.length && !state.drafts.some(Boolean) ? <li>Words appear here as they are recognized.</li> : null}
        </ol>
      ) : null}

      {state.files.map((job) => {
        const busy = job.status === "waiting" || job.status === "working";
        return (
          <div key={job.key} className="recorder-row">
            <span>{job.name}</span>
            {busy ? (
              <>
                <progress aria-label={`Transcribing ${job.name}`} max={1} value={job.done} />
                <span>{job.status === "waiting" ? "Waiting" : `${Math.round(job.done * 100)}%`}</span>
              </>
            ) : (
              <span role={job.error ? "alert" : "status"} className={job.error ? "recorder-problem" : undefined}>
                {job.error || (job.status !== "done"
                  ? "Cancelled"
                  : job.folder === openedFolder()
                    ? "Added to the transcript below"
                    : "Added to the transcript in the other vault folder")}
              </span>
            )}
            <button
              type="button"
              className="btn ghost sm"
              aria-label={`${busy ? "Cancel" : "Clear"} ${job.name}`}
              onClick={() => (busy ? files.cancel(job.key) : files.clear(job.key))}
            >
              {busy ? "Cancel" : "Clear"}
            </button>
          </div>
        );
      })}

      <Unfinished idle={phase === "idle"} say={say} />
    </div>
  );
}
