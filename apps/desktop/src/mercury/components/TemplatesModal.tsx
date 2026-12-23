import { useEffect, useState } from "react";
import { client } from "../api/client";
import { Modal } from "./Modal";

interface Props {
  /** The open note, when its text can be made into a template. */
  note: { id: string; title: string } | null;
  onClose: () => void;
  onUse: (body: string) => void;
  say: (message: string) => void;
}

export function TemplatesModal({ note, onClose, onUse, say }: Props) {
  const [names, setNames] = useState<string[] | null>(null);
  const [name, setName] = useState(note?.title ?? "");
  const [problem, setProblem] = useState("");

  const load = () =>
    client
      .templates()
      .then((found) => setNames(found.templates))
      .catch((ex: Error) => setProblem(ex.message));
  useEffect(() => void load(), []);

  const run = async (work: () => Promise<unknown>) => {
    setProblem("");
    try {
      await work();
    } catch (ex) {
      setProblem(ex instanceof Error ? ex.message : "Mercury could not do that.");
    }
  };
  const use = (template: string) => run(async () => onUse((await client.template(template)).body));
  const remove = (template: string) =>
    run(async () => {
      await client.deleteTemplate(template);
      say(`Moved the template “${template}” to the trash`);
      await load();
    });
  const add = () =>
    run(async () => {
      if (!note) return;
      await client.saveTemplate(note.id, name.trim());
      say(`Saved the template “${name.trim()}”`);
      await load();
    });

  return (
    <Modal label="Templates" onClose={onClose}>
      <h3 className="panel-title">Templates</h3>
      {problem ? <p role="alert">{problem}</p> : null}
      {names === null && !problem ? <p role="status">Reading your templates…</p> : null}
      {names === null && problem ? (
        <button type="button" className="btn sm" onClick={() => (setProblem(""), void load())}>
          Try again
        </button>
      ) : null}
      {names?.length === 0 ? <p>No templates yet. Open a note and save it as one.</p> : null}
      {names?.map((template) => (
        <div key={template} className="item-row" style={{ gap: 8, flexWrap: "wrap" }}>
          <span style={{ flex: "1 1 140px", minWidth: 0, overflowWrap: "anywhere" }}>{template}</span>
          <button type="button" className="btn sm" aria-label={`New note from ${template}`} onClick={() => void use(template)}>
            New note
          </button>
          <button
            type="button"
            className="btn ghost sm"
            aria-label={`Remove the template ${template}`}
            onClick={() => void remove(template)}
          >
            Remove
          </button>
        </div>
      ))}
      {note ? (
        <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
          <input className="input" style={{ flex: "1 1 160px" }} aria-label="Template name" value={name} onChange={(e) => setName(e.target.value)} />
          <button type="button" className="btn pousse sm" disabled={!name.trim()} onClick={() => void add()}>
            Save as template
          </button>
        </div>
      ) : null}
      <div style={{ display: "flex", justifyContent: "flex-end" }}>
        <button type="button" className="btn ghost sm" onClick={onClose}>
          Close
        </button>
      </div>
    </Modal>
  );
}
