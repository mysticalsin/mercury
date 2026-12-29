import { useState } from "react";
import { type OwnWords as Words, speech } from "../audio";

const lines = (text: string) =>
  text
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);

/** Names to expect and words to put right, for meetings and dictation. */
export function OwnWords({ say }: { say: (message: string) => void }) {
  const [words, setWords] = useState("");
  const [pairs, setPairs] = useState("");
  const [loaded, setLoaded] = useState(false);

  const show = (all: Words) => {
    setWords(all.words.join("\n"));
    setPairs(all.pairs.map((p) => `${p.heard} = ${p.write}`).join("\n"));
    setLoaded(true);
  };
  const failed = (ex: unknown) => say(ex instanceof Error ? ex.message : "Your words could not be saved");
  const save = () => {
    const wrong = lines(pairs).find((line) => !/^[^=]+=[^=]+$/.test(line));
    if (wrong) return say(`Write each correction as heard = write. This line is not: ${wrong}`);
    const all = {
      words: lines(words),
      pairs: lines(pairs).map((line) => {
        const [heard, write] = line.split("=");
        return { heard: heard.trim(), write: write.trim() };
      }),
    };
    speech.setWords(all).then((kept) => {
      show(kept);
      say("Saved your words");
    }, failed);
  };

  return (
    <details onToggle={(e) => e.currentTarget.open && !loaded && void speech.words().then(show, failed)}>
      <summary>Your words</summary>
      <label className="field">
        <span className="field-label">Names and words to expect, one per line</span>
        <textarea className="input" rows={3} value={words} disabled={!loaded} onChange={(e) => setWords(e.target.value)} />
      </label>
      <label className="field">
        <span className="field-label">Corrections, one per line, as heard = write</span>
        <textarea className="input" rows={3} value={pairs} disabled={!loaded} onChange={(e) => setPairs(e.target.value)} />
      </label>
      <button type="button" className="btn sm" disabled={!loaded} onClick={save}>
        Save words
      </button>
    </details>
  );
}
