import { Pause, Play, Square, Volume2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { offered } from "../../place";
import { client, type Reading } from "../api/client";

/** Reads a note with a voice of this Mac. Shown only where there is one. Leaving the note stops it. */
export function ReadAloud({ text, say }: { text: string; say: (message: string) => void }) {
  const [now, setNow] = useState<Reading>({ available: false });
  const reading = useRef(false);
  reading.current = !!now.reading;
  const can = offered("talk");

  useEffect(() => {
    if (can) client.reading().then(setNow, () => {});
    return () => {
      if (reading.current) void client.read("stop").catch(() => {});
    };
  }, [can]);
  // The voice ends by itself, so the buttons are asked to follow.
  useEffect(() => {
    if (!now.reading || now.paused) return;
    const timer = window.setInterval(() => client.reading().then(setNow, () => {}), 1000);
    return () => window.clearInterval(timer);
  }, [now.reading, now.paused]);

  if (!can || !now.available) return null;
  const step = (what: "start" | "pause" | "resume" | "stop") =>
    client.read(what, what === "start" ? text : "").then(setNow, (ex) => say(ex instanceof Error ? ex.message : "Could not read this aloud"));

  if (!now.reading)
    return (
      <button type="button" className="btn ghost sm" disabled={!text.trim()} onClick={() => void step("start")}>
        <Volume2 size={13} aria-hidden /> Read aloud
      </button>
    );
  return (
    <>
      <button type="button" className="btn sm" onClick={() => void step(now.paused ? "resume" : "pause")}>
        {now.paused ? <Play size={13} aria-hidden /> : <Pause size={13} aria-hidden />} {now.paused ? "Go on reading" : "Pause reading"}
      </button>
      <button type="button" className="btn sm" onClick={() => void step("stop")}>
        <Square size={13} aria-hidden /> Stop reading
      </button>
    </>
  );
}
