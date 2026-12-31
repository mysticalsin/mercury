// The meeting recording and the file transcriptions of this window. They carry on while the person is on other pages.

import { useSyncExternalStore } from "react";
import { can, hearComputer, onSignal, stopHearing } from "../native";
import { ApiError, client } from "./api/client";
import {
  Cancelled,
  Refused,
  type ComputerSound,
  type Meeting,
  type MeetingLine,
  nativeRecorder,
  type Recording,
  recordMeeting,
  speech,
  transcribeFile,
} from "./audio";
import { keep, keptText, openedFolder } from "./kept";
import { spokenLanguage } from "./views/SpeechChoice";
import { recordedPoints } from "./agenda";
import "./recorder.css";

export type Phase = "idle" | "starting" | "recording" | "paused" | "stopping" | "writing" | "saving";

export interface FileJob {
  key: number;
  name: string;
  status: "waiting" | "working" | "done" | "failed" | "cancelled";
  /** From 0 to 1. */
  done: number;
  error?: string;
  /** The vault folder where the file was added. Its words go there. */
  folder: string;
}

export interface State {
  phase: Phase;
  lines: MeetingLine[];
  /** A first version of what each side is saying now. */
  drafts: [string, string];
  /** Milliseconds recorded before `since`. */
  ran: number;
  since: number | null;
  /** True while the computer's sound is recorded too. */
  computer: boolean;
  /** Loudness of the microphone and of the computer. */
  levels: [number, number];
  /** A side that has been silent for 30 seconds. */
  quiet: [boolean, boolean];
  /** Things the person should know while the recording goes on. */
  warnings: string[];
  /** Why it did not end the usual way. */
  problem: string;
  /** The note made from the last recording, until the Meetings page has shown it. */
  saved: { id: string; message: string } | null;
  files: FileJob[];
}

const IDLE: State = {
  phase: "idle",
  lines: [],
  drafts: ["", ""],
  ran: 0,
  since: null,
  computer: false,
  levels: [0, 0],
  quiet: [false, false],
  warnings: [],
  problem: "",
  saved: null,
  files: [],
};
const POLL_MS = 1000;
/** A server on this computer that is silent for this many answers in a row is gone. */
const GONE_AFTER = 15;

let state = IDLE;
const watchers = new Set<() => void>();
function set(change: Partial<State>) {
  state = { ...state, ...change };
  watchers.forEach((tell) => tell());
  indicate();
}
const watch = (tell: () => void) => {
  watchers.add(tell);
  return () => void watchers.delete(tell);
};
export const useRecorder = () => useSyncExternalStore(watch, () => state);
export const snapshot = () => state;

export const elapsed = (s: State) => s.ran + (s.since === null ? 0 : Date.now() - s.since);
export function clock(ms: number): string {
  const s = Math.floor(ms / 1000);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${s >= 3600 ? `${Math.floor(s / 3600)}:` : ""}${two(Math.floor(s / 60) % 60)}:${two(s % 60)}`;
}

const reason = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** Moves to a phase and runs the elapsed time only while recording. */
function enter(phase: Phase) {
  const runs = phase === "recording";
  if (runs === (state.since !== null)) return set({ phase });
  set({ phase, ran: elapsed(state), since: runs ? Date.now() : null });
}

const warn = (text: string) => set({ warnings: [...state.warnings.filter((w) => w !== text), text] });

interface Session {
  /** Empty until the server has answered. */
  id: string;
  /** Made in the folder of this page, so what is filled in there belongs to it. */
  here: boolean;
  /** The vault folder that was open when it began, as the server had it. */
  folder: string;
  /** No longer listening, whatever a late answer says. */
  ended: boolean;
  /** Null for a recording this window did not start. */
  recording: Recording | null;
  abort: AbortController;
  silent: number;
  /** The last word about it from the server. */
  last?: Meeting;
  /** What of the page the recording has, as JSON. */
  told: string;
  telling: Promise<void>;
  poll?: ReturnType<typeof setTimeout>;
  over: boolean;
  /** Mercury records by itself, and these are the warnings it gave last. */
  native?: string[];
}
let session: Session | null = null;

function open(here: boolean): Session {
  session = { id: "", here, folder: openedFolder(), ended: false, recording: null, abort: new AbortController(), silent: 0, told: "{}", telling: Promise.resolve(), over: false };
  set({ ...IDLE, files: state.files, phase: "starting" });
  return session;
}

function close(mine: Session, change: Partial<State> = {}) {
  clearTimeout(mine.poll);
  mine.over = true;
  if (session === mine) session = null;
  set({ ...change, phase: "idle", since: null, computer: false });
}

function computerSound(): ComputerSound | undefined {
  if (!can("computerSound")) return undefined;
  return {
    async start(heard, ended) {
      await hearComputer(heard, ended);
      return () => stopHearing();
    },
    missing(why) {
      set({ computer: false });
      warn(`Only your microphone is being recorded. ${why}`);
    },
  };
}

const NO_MICROPHONE = "No microphone. Mercury takes the next one it finds, and ends the recording after two minutes without any.";
const unwarn = (text: string) => set({ warnings: state.warnings.filter((w) => w !== text) });

/** What is filled in on the page, for the folder the recording began in. */
function filled(folder: string) {
  const text = (key: string) => keptText(`meeting.${key}`, folder).trim();
  const attendees = text("attendees").split(",").map((name) => name.trim()).filter(Boolean);
  const agenda = recordedPoints(text("agenda"));
  return {
    ...(text("title") ? { title: text("title") } : {}),
    ...(attendees.length ? { attendees } : {}),
    ...(text("department") ? { department: text("department") } : {}),
    ...(agenda.length ? { agenda } : {}),
  };
}

async function send(mine: Session) {
  if (!mine.here || !mine.id) return;
  const now = filled(mine.folder);
  const next = JSON.stringify(now);
  const had = mine.told;
  if (next === had) return;
  const emptied = Object.keys(JSON.parse(had))
    .filter((key) => !(key in now))
    .map((key) => [key, key === "attendees" || key === "agenda" ? [] : ""]);
  mine.told = next;
  // Sent again with the next look if it did not arrive.
  await speech.describe(mine.id, { ...Object.fromEntries(emptied), ...now }).catch(() => (mine.told = had));
}

/**
 * The program writes the note, and can do so before this window sees the end, so what is filled in goes
 * to the recording as it changes. One request at a time, so that an older one never overtakes.
 */
const tell = (mine: Session) => (mine.telling = mine.telling.then(() => send(mine)));

function follow(mine: Session, meeting: Meeting) {
  if (mine.over) return;
  mine.last = meeting;
  set({ drafts: meeting.drafts ?? ["", ""], levels: meeting.levels ?? [0, 0], quiet: meeting.quiet ?? [false, false] });
  if (meeting.lowDisk) warn("Less than 2 GB is free on this computer. Make room, or the recording may stop.");
  if (meeting.crashed) warn("Mercury closed during this recording. It is being finished now.");
  if (!mine.id) {
    mine.id = meeting.id;
    poll(mine);
  }
  if (meeting.error) warn(meeting.error);
  if (meeting.status === "recording" || meeting.status === "paused") {
    if (!mine.ended && state.phase !== "stopping") enter(meeting.status);
  } else if (meeting.status === "transcribing") {
    mine.ended = true;
    mine.recording = null;
    void tell(mine);
    if (meeting.endedBy === "silence") warn("Recording stopped by itself after a long silence.");
    if (state.phase !== "saving") enter("writing");
  } else void finish(mine, meeting);
}

/** Fetches the new words, and notices a recording that ended without this window asking. */
function poll(mine: Session) {
  clearTimeout(mine.poll);
  mine.poll = setTimeout(async () => {
    // Typed since the last look.
    if (!mine.ended) void tell(mine);
    try {
      const had = state.lines.length;
      const answer = await speech.meeting(mine.id, had);
      if (mine.over || state.phase === "saving") return;
      mine.silent = 0;
      if (answer.lines.length && state.lines.length === had) set({ lines: [...state.lines, ...answer.lines] });
      if (mine.native && !mine.ended) await heed(mine);
      follow(mine, answer.meeting);
    } catch (error) {
      if (mine.over) return;
      // The note is made and the recording is gone, before this window saw it end.
      if (error instanceof Refused && mine.ended && mine.last) return void finish(mine, { ...mine.last, status: "done" });
      if (++mine.silent >= GONE_AFTER && !mine.recording) {
        return close(mine, {
          problem: `Mercury stopped answering (${reason(error)}). What was heard is shown here, and the recording can be finished from this page later.`,
        });
      }
    }
    if (!mine.over && state.phase !== "saving") poll(mine);
  }, POLL_MS);
}

/** Takes over what Mercury says about the recording it makes. */
async function heed(mine: Session) {
  const now = await nativeRecorder.status().catch(() => null);
  if (!now?.meeting || now.meeting.id !== mine.id || mine.over) return;
  const others = state.warnings.filter((warning) => !mine.native?.includes(warning));
  mine.native = now.warnings;
  set({ computer: now.computer, warnings: [...others, ...now.warnings] });
}

/** The handle the window has on a recording Mercury makes. */
function own(mine: Session, id: string): Recording {
  const told = async (action: "pause" | "resume") => {
    const meeting = await nativeRecorder.act(action);
    follow(mine, meeting);
    return meeting;
  };
  return { id, pause: () => told("pause"), resume: () => told("resume"), stop: () => nativeRecorder.act("stop") };
}

/** Mercury records by itself where it can reach the microphone, which is in the Mac app. */
const byItself = async () => (can("computerSound") ? (await nativeRecorder.status().catch(() => null))?.available === true : false);

const wordsOf = (text: string) => text.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);

/** How many words both have, in the same order. */
function sharedInOrder(a: string[], b: string[]): number {
  const row = new Array<number>(b.length + 1).fill(0);
  for (const word of a) {
    let before = 0;
    b.forEach((other, at) => {
      const above = row[at + 1];
      row[at + 1] = word === other ? before + 1 : Math.max(above, row[at]);
      before = above;
    });
  }
  return row[b.length];
}

/** Words that turn a sentence into its opposite. The same list as in the note. */
const NOT = new Set(["not", "no", "never", "nor", "neither", "cannot", "t", "pas", "jamais", "non", "não", "nunca", "nicht", "kein"]);
const nots = (words: string[]) => words.filter((word) => NOT.has(word)).length;

/** What the computer plays can reach the microphone too. That copy of a sentence is left out, as in the note. */
function echo(line: MeetingLine, lines: MeetingLine[]): boolean {
  if (line.speaker !== "you") return false;
  const mine = wordsOf(line.text);
  return (
    mine.length >= 3 &&
    lines.some((other) => {
      if (other.speaker !== "others") return false;
      if (2 * (Math.min(line.end, other.end) - Math.max(line.start, other.start)) < line.end - line.start) return false;
      const theirs = wordsOf(other.text);
      // A recogniser may miss one word in ten of a copy. A short line has to match in every word.
      return mine.length - sharedInOrder(mine, theirs) <= Math.floor(mine.length / 10) && nots(mine) === nots(theirs);
    })
  );
}

/** Both sides in the order said, one line each, so that a decision stays a sentence. */
export const inOrder = (lines: MeetingLine[]) =>
  lines.filter((line) => !echo(line, lines)).sort((a, b) => a.start - b.start || a.seq - b.seq);
export const speaker = (line: MeetingLine) => (line.speaker === "you" ? "You" : "Others");

/** Empties the fields whose words are on the note. True when something typed is not. */
function clearForm(folder: string, note: { title: string; department?: string | null; attendees?: string[]; questions?: string[] }): boolean {
  const typed = filled(folder);
  const there = new Set(note.attendees?.map((name) => name.toLowerCase()));
  const carried = {
    title: !typed.title || typed.title === note.title,
    department: !typed.department || typed.department === note.department,
    attendees: !typed.attendees || typed.attendees.every((name) => there.has(name.toLowerCase())),
    agenda: !typed.agenda || typed.agenda.every((point) => note.questions?.some((q) => q.toLowerCase() === point.toLowerCase())),
  };
  for (const [key, is] of Object.entries(carried)) if (is) keep(`meeting.${key}`, "", folder);
  return Object.values(carried).includes(false);
}

/** Shows the note the program made of the recording. It is made with or without this window. */
async function finish(mine: Session, meeting: Meeting) {
  if (mine.over) return;
  mine.over = true;
  clearTimeout(mine.poll);
  mine.recording = null;
  set({ drafts: ["", ""] });
  enter("saving");
  try {
    await tell(mine);
    // The recording may be gone already, with its note written.
    const all = await speech.meeting(mine.id).catch((error) => {
      if (error instanceof Refused) return null;
      throw error;
    });
    if (all && all.lines.length >= state.lines.length) set({ lines: all.lines });
    if (meeting.status !== "done") {
      const why = meeting.error ?? "The transcript is not complete.";
      return close(mine, { problem: `${why} The recording is kept under Unfinished recordings.`, warnings: [] });
    }
    const { meeting: note } = await client.noteOfRecording(mine.id);
    if (!note) return close(mine, { problem: state.problem || "No words were heard, so no note was made.", warnings: [] });
    const left = mine.here ? clearForm(mine.folder, note) : false;
    const message = `Saved “${note.title}” (${note.decisions.length} decisions, ${note.actionItems.length} actions, ${note.risks.length} risks)`;
    const silence = meeting.endedBy === "silence" ? "Recording stopped by itself after a long silence." : "";
    const unsent = left ? "Some of what you typed is not on the note. It is still in the form." : "";
    const problem = [meeting.error ?? (state.problem || silence), unsent].filter(Boolean).join(" ");
    close(mine, { saved: { id: note.id, message }, lines: [], warnings: [], problem });
  } catch (error) {
    // A note that belongs to another folder: nothing of it stays on this page.
    if (error instanceof ApiError && error.status === 409) return close(mine, { problem: error.message, lines: [], warnings: [] });
    close(mine, { problem: `The note could not be saved: ${reason(error)} The recording is kept under Unfinished recordings.` });
  }
}

export const recorder = {
  /** Starts only with `agreed`, which the person gives anew for each recording. Says if a speech model is needed first. */
  async start(agreed: boolean): Promise<"no-model" | void> {
    if (!agreed || session) return;
    const mine = open(true);
    try {
      // The page may not have seen a switch of folders yet, so the server is asked.
      const [models, vault] = await Promise.all([speech.models(), client.overview().catch(() => null)]);
      if (mine.over) return;
      if (vault) mine.folder = vault.workspace_path;
      const language = spokenLanguage(keptText("meeting.language", mine.folder), models);
      const model = keptText("meeting.model", mine.folder);
      const installed = models.filter((one) => one.status === "installed");
      if (!installed.length) {
        close(mine);
        return "no-model";
      }
      const native = await byItself();
      if (mine.over) return;
      const given = filled(mine.folder);
      mine.told = JSON.stringify(given);
      const options = {
        title: "",
        ...given,
        keepAudio: false,
        consent: true,
        ...(language && language !== "auto" ? { language } : {}),
        ...(installed.some((one) => one.id === model) ? { model } : {}),
      };
      if (native) {
        const meeting = await nativeRecorder.start(options);
        // Stop was pressed while it was starting.
        if (mine.over) return void (await nativeRecorder.act("stop").catch(() => {}));
        mine.native = [];
        mine.recording = own(mine, meeting.id);
        follow(mine, meeting);
        return void (await heed(mine));
      }
      const computer = computerSound();
      set({ computer: !!computer });
      const recording = await recordMeeting(
        options,
        (meeting) => follow(mine, meeting),
        (error) => {
          mine.ended = true;
          set({ problem: `${error.message} What was heard is kept.`, computer: false });
          if (mine.id) enter("writing");
          else close(mine);
        },
        {
          computer,
          signal: mine.abort.signal,
          microphone: {
            away: () => warn(NO_MICROPHONE),
            back: () => unwarn(NO_MICROPHONE),
          },
        },
      );
      if (!mine.ended) mine.recording = recording;
    } catch (error) {
      if (!mine.over) close(mine, { problem: error instanceof Cancelled ? "" : reason(error) });
    }
  },
  async pause() {
    await session?.recording?.pause().catch((error) => warn(reason(error)));
  },
  async resume() {
    await session?.recording?.resume().catch((error) => warn(reason(error)));
  },
  async stop() {
    const mine = session;
    if (!mine) return;
    const { recording } = mine;
    if (!recording) {
      // Still opening the microphone or the server.
      if (state.phase === "starting") {
        mine.abort.abort();
        close(mine);
      }
      return;
    }
    mine.recording = null;
    enter("stopping");
    try {
      await tell(mine);
      follow(mine, await recording.stop());
    } catch (error) {
      if (!mine.over) close(mine, { problem: `${reason(error)} What was heard is shown here.`, warnings: [] });
    }
  },
  /** Shows a recording Mercury is making already: started from the menu bar, or before a reload. */
  async adopt() {
    if (session || !can("computerSound")) return;
    const now = await nativeRecorder.status().catch(() => null);
    if (session || !now?.meeting) return;
    const meeting = now.meeting;
    const vault = await client.overview().catch(() => null);
    if (session) return;
    // What is typed on this page belongs to it, unless it began in another vault folder.
    const mine = open(!!vault && (!meeting.folder || meeting.folder === vault.manifest?.id));
    if (vault) mine.folder = vault.workspace_path;
    mine.native = [];
    mine.recording = own(mine, meeting.id);
    set({ ran: meeting.recorded });
    follow(mine, meeting);
    await heed(mine);
    // The words said so far.
    const all = await speech.meeting(meeting.id, 0).catch(() => null);
    if (all && !mine.over && all.lines.length > state.lines.length) set({ lines: all.lines });
  },
  /** Finishes a recording left over from earlier, or one that could not be saved. */
  async takeUp(meeting: Meeting) {
    if (session) return;
    const mine = open(false);
    mine.id = meeting.id;
    try {
      if (meeting.status === "recording" || meeting.status === "paused") follow(mine, await speech.stopMeeting(meeting.id));
      else if (meeting.status === "interrupted" || meeting.status === "failed") follow(mine, await speech.recover(meeting.id));
      else follow(mine, meeting);
      if (!mine.over) poll(mine);
    } catch (error) {
      close(mine, { problem: reason(error) });
    }
  },
  /** The id of the recording in hand. */
  current: () => session?.id,
  dismiss: () => set({ problem: "", warnings: [], lines: [] }),
  seen: () => set({ saved: null }),
};

// A recording started from the menu bar or the notch shows here too.
onSignal((signal) => {
  if (signal.type === "recording" && signal.on) void recorder.adopt();
});

// ---- Sound and video files ----

const MEDIA = /\.(aac|aiff?|avi|caf|flac|m4a|m4v|mka|mkv|mov|mp3|mp4|oga|ogg|opus|wav|webm|wma)$/i;
const LARGEST = 1 << 30;
const waiting: { key: number; file: File; folder: string; abort: AbortController }[] = [];
let keys = 0;
let working = false;

const change = (key: number, patch: Partial<FileJob>) =>
  set({ files: state.files.map((job) => (job.key === key ? { ...job, ...patch } : job)) });

function refusal(file: File): string {
  if (!/^(audio|video)\//.test(file.type) && !MEDIA.test(file.name)) return "This is not a sound or video file.";
  if (!file.size) return "This file is empty.";
  return file.size > LARGEST ? "This file is larger than 1 GB. Cut it into smaller parts first." : "";
}

async function work() {
  if (working) return;
  working = true;
  while (waiting.length) {
    const { key, file, folder, abort } = waiting[0];
    change(key, { status: "working" });
    try {
      const stored = keptText("meeting.language", folder);
      const chosen = keptText("meeting.model", folder);
      // The chosen model may have been deleted since, and so may the pack that offered the stored language.
      const models = chosen || (stored && stored !== "auto") ? await speech.models().catch(() => undefined) : [];
      const language = spokenLanguage(stored, models);
      const model = models?.find((one) => one.id === chosen && one.status === "installed")?.id;
      const words = await transcribeFile(file, {
        signal: abort.signal,
        progress: (done) => change(key, { done }),
        ...(language && language !== "auto" ? { language } : {}),
        ...(model ? { model } : {}),
      });
      if (!words) throw new Error("No speech was found in this file.");
      const before = keptText("meeting.transcript", folder);
      keep("meeting.transcript", `${before}${before && !before.endsWith("\n") ? "\n" : ""}${words}\n`, folder);
      if (!keptText("meeting.title", folder).trim()) keep("meeting.title", file.name.replace(/\.[^.]+$/, ""), folder);
      keep("meeting.form", "open", folder);
      change(key, { status: "done", done: 1 });
    } catch (error) {
      if (!abort.signal.aborted) change(key, { status: "failed", error: reason(error) });
    }
    if (waiting[0]?.key === key) waiting.shift();
  }
  working = false;
}

export const files = {
  /** Says if a speech model is needed first. */
  async add(chosen: File[]): Promise<"no-model" | void> {
    const folder = openedFolder();
    const jobs = chosen.map((file) => {
      const key = ++keys;
      const error = refusal(file);
      return { file, job: { key, name: file.name, status: error ? "failed" : "waiting", done: 0, error, folder } as FileJob };
    });
    const good = jobs.filter(({ job }) => !job.error);
    if (good.length) {
      const models = await speech.models().catch(() => null);
      if (models && !models.some((model) => model.status === "installed")) return "no-model";
    }
    set({ files: [...state.files, ...jobs.map(({ job }) => job)] });
    waiting.push(...good.map(({ file, job }) => ({ key: job.key, file, folder, abort: new AbortController() })));
    void work();
  },
  cancel(key: number) {
    const at = waiting.findIndex((job) => job.key === key);
    if (at < 0) return;
    waiting[at].abort.abort();
    // The one in hand is taken off by the worker.
    if (at > 0) waiting.splice(at, 1);
    change(key, { status: "cancelled" });
  },
  clear: (key: number) => set({ files: state.files.filter((job) => job.key !== key) }),
};

// ---- The indicator on other pages ----

let watching = 0;
let badge: HTMLElement | null = null;
let ticking: ReturnType<typeof setInterval> | undefined;

/** The Meetings page shows the recording itself. */
export function onPage() {
  watching++;
  indicate();
  return () => {
    watching--;
    indicate();
  };
}

const SAYS: Record<Phase, string> = {
  idle: "",
  starting: "Starting the recording",
  recording: "Recording meeting",
  paused: "Recording paused",
  stopping: "Stopping the recording",
  writing: "Writing the transcript",
  saving: "Saving the meeting note",
};

function control(label: string, run: () => void) {
  const button = document.createElement("button");
  button.type = "button";
  button.textContent = label;
  button.onclick = run;
  return button;
}

function indicate() {
  const text =
    SAYS[state.phase] ||
    (state.problem ? "The recording stopped" : state.saved ? "Meeting note saved" : "");
  if (watching || !text) {
    clearInterval(ticking);
    ticking = undefined;
    badge?.remove();
    badge = null;
    return;
  }
  const listening = state.phase === "recording" || state.phase === "paused";
  const shown = `${state.phase} ${text}`;
  if (badge?.dataset.shown !== shown) {
    badge?.remove();
    badge = document.createElement("div");
    badge.className = "meeting-badge";
    badge.dataset.shown = shown;
    badge.setAttribute("role", "region");
    badge.setAttribute("aria-label", "Meeting recording");
    const status = document.createElement("span");
    status.setAttribute("role", "status");
    status.textContent = text;
    badge.append(status, document.createElement("time"));
    badge.append(control("Open Meetings", () => (location.hash = "#mind/meetings")));
    if (listening || state.phase === "starting") badge.append(control("Stop recording", () => void recorder.stop()));
    document.body.append(badge);
  }
  badge.querySelector("time")!.textContent = listening ? clock(elapsed(state)) : "";
  if (state.phase === "recording") ticking ??= setInterval(indicate, 1000);
  else {
    clearInterval(ticking);
    ticking = undefined;
  }
}

/** Tests start each case from nothing. */
export function reset() {
  if (session) {
    session.over = true;
    clearTimeout(session.poll);
    session.abort.abort();
    session = null;
  }
  waiting.splice(0).forEach((job) => job.abort.abort());
  working = false;
  state = IDLE;
  indicate();
}
