// The agenda of a meeting: one point per line, "[x] " in front once covered.
import { client, type MeetingRecord } from "./api/client";

const COVERED = /^\s*\[x\]\s*/i;

export const points = (agenda: string) =>
  agenda
    .split("\n")
    .map((line) => ({ text: line.replace(COVERED, "").trim(), covered: COVERED.test(line) }))
    .filter((point) => point.text);

export const openPoints = (agenda: string) => points(agenda).filter((p) => !p.covered).map((p) => p.text);

/** The most a recording takes: points, and characters in one of them. */
export const MOST_POINTS = 200;
export const LONGEST = 500;

export const tooLong = (point: string) => Array.from(point).length > LONGEST;

/** The open points as a recording takes them, so that a long one stops nothing else from arriving. */
export const recordedPoints = (agenda: string) =>
  openPoints(agenda)
    .slice(0, MOST_POINTS)
    .map((point) => Array.from(point).slice(0, LONGEST).join(""));

export const cover = (agenda: string, at: number, covered: boolean) =>
  points(agenda)
    .map((p, i) => `${(i === at ? covered : p.covered) ? "[x] " : ""}${p.text}`)
    .join("\n");

/** Points still open become open questions of a meeting that was typed in. */
export async function keepOpen(meeting: MeetingRecord, agenda: string): Promise<MeetingRecord> {
  const stillOpen = openPoints(agenda);
  if (!stillOpen.length) return meeting;
  return (await client.updateMeeting(meeting.id, { stillOpen, version: meeting.version })).meeting;
}
