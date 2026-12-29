import { useEffect, useState } from "react";
import { speech } from "../audio";
import { useKept } from "../kept";

const LANGUAGES = [
  ["auto", "Automatic"],
  ["en", "English"],
  ["fr", "French"],
  ["it", "Italian"],
  ["pt", "Portuguese"],
  ["es", "Spanish"],
  ["de", "German"],
] as const;

/** Which language is spoken and which model writes it, for recordings and files. */
export function SpeechChoice() {
  const [language, setLanguage] = useKept("meeting.language");
  const [model, setModel] = useKept("meeting.model");
  const [installed, setInstalled] = useState<{ id: string; name?: string; englishOnly?: boolean }[]>([]);
  useEffect(() => {
    speech.models().then(
      (all) => setInstalled((all ?? []).filter((one) => one.status === "installed")),
      () => {},
    );
  }, []);
  const chosen = installed.filter((one) => one.id === model);
  const usable = chosen.length ? chosen : installed;
  // Such a model cannot tell which language is spoken, so a recording would be refused.
  const ask = (language || "auto") === "auto" && usable.length > 0 && usable.every((one) => one.englishOnly);
  return (
    <div className="recorder-row">
      <label>
        Language spoken{" "}
        <select className="input" value={language || "auto"} onChange={(e) => setLanguage(e.target.value)}>
          {LANGUAGES.map(([code, name]) => (
            <option key={code} value={code}>
              {name}
            </option>
          ))}
        </select>
      </label>
      <label>
        Speech model{" "}
        <select
          className="input"
          value={installed.some((one) => one.id === model) ? model : ""}
          onChange={(e) => setModel(e.target.value)}
        >
          <option value="">Best installed</option>
          {installed.map((one) => (
            <option key={one.id} value={one.id}>
              {one.name ?? one.id}
            </option>
          ))}
        </select>
      </label>
      {ask ? (
        <span className="recorder-row">
          Your speech model only knows English.
          <button type="button" className="btn sm" onClick={() => setLanguage("en")}>
            We speak English
          </button>
        </span>
      ) : null}
    </div>
  );
}
