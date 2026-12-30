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

function languageName(code: string): string {
  try {
    return new Intl.DisplayNames(["en"], { type: "language" }).of(code) ?? code;
  } catch {
    return code;
  }
}

type Installed = { id: string; name?: string; englishOnly?: boolean; status?: string };

/** The languages of installed TinyASR packs, besides the six above. */
function packLanguages(installed: Installed[]): string[] {
  return [
    ...new Set(
      installed
        .filter((one) => one.id.startsWith("tinyasr-"))
        .flatMap((one) => one.id.slice("tinyasr-".length).split("-")),
    ),
  ].filter((code) => !LANGUAGES.some(([known]) => known === code));
}

/**
 * The language to show and to submit for a stored choice. A language that only a deleted pack offered, such as
 * Kurdish, goes back to Automatic, so the list never shows one language while recording or transcription uses another.
 * `models` is undefined while the list is not known yet; then the stored choice is kept.
 */
export function spokenLanguage(stored: string, models: Installed[] | undefined): string {
  const language = stored || "auto";
  if (!models || LANGUAGES.some(([known]) => known === language)) return language;
  const installed = models.filter((one) => one.status === undefined || one.status === "installed");
  return packLanguages(installed).includes(language) ? language : "auto";
}

/** Which language is spoken and which model writes it, for recordings and files. */
export function SpeechChoice() {
  const [language, setLanguage] = useKept("meeting.language");
  const [model, setModel] = useKept("meeting.model");
  const [installed, setInstalled] = useState<Installed[]>([]);
  useEffect(() => {
    speech.models().then(
      (all) => {
        setInstalled((all ?? []).filter((one) => one.status === "installed"));
        setKnown(true);
      },
      () => {},
    );
  }, []);
  const [known, setKnown] = useState(false);
  // The languages of installed TinyASR packs, besides the six above, so those packs can be asked for by language.
  const extra = packLanguages(installed).map((code) => [code, languageName(code)] as const);
  const shown = spokenLanguage(language, known ? installed : undefined);
  const chosen = installed.filter((one) => one.id === model);
  const usable = chosen.length ? chosen : installed;
  // Such a model cannot tell which language is spoken, so a recording would be refused.
  const ask = shown === "auto" && usable.length > 0 && usable.every((one) => one.englishOnly);
  return (
    <div className="recorder-row">
      <label>
        Language spoken{" "}
        <select className="input" value={shown} onChange={(e) => setLanguage(e.target.value)}>
          {[...LANGUAGES, ...extra].map(([code, name]) => (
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
