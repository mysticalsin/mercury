import { useRef, useState } from "react";
import { client, type SmartFolder } from "../api/client";
import { Modal } from "./Modal";

interface Props {
  folders: string[];
  onClose: () => void;
  onMade: (folder: SmartFolder) => void;
}

const days = (text: string) => (Number(text) >= 1 ? Math.floor(Number(text)) : null);

export function SmartFolderModal({ folders, onClose, onMade }: Props) {
  const [name, setName] = useState("");
  const [inFolder, setInFolder] = useState("");
  const [tag, setTag] = useState("");
  const [text, setText] = useState("");
  const [pinnedOnly, setPinnedOnly] = useState(false);
  const [within, setWithin] = useState("");
  const [older, setOlder] = useState("");
  const [problem, setProblem] = useState("");

  const tags = tag.split(",").map((t) => t.trim().replace(/^#/, "")).filter(Boolean);
  const chosen = Boolean(inFolder || tags.length || text.trim() || pinnedOnly || days(within) || days(older));
  const ready = Boolean(name.trim()) && chosen;

  const making = useRef(false);
  const make = async () => {
    if (!ready || making.current) return;
    making.current = true;
    const folder: SmartFolder = {
      id: `sf_${Date.now().toString(36)}`,
      name: name.trim(),
      icon: "search",
      tags,
      pinnedOnly,
      hasChecklist: false,
      folder: inFolder || null,
      text: text.trim() || null,
      withinDays: days(within),
      olderDays: days(older),
    };
    try {
      await client.saveSmartFolder(folder);
      onMade(folder);
    } catch (ex) {
      making.current = false;
      setProblem(ex instanceof Error ? ex.message : "Could not make the smart folder.");
    }
  };

  const box = (label: string, value: string, set: (next: string) => void, type = "text") => (
    <label className="field">
      <span className="field-label">{label}</span>
      <input className="input" type={type} min={1} value={value} onChange={(e) => set(e.target.value)} onKeyDown={(e) => e.key === "Enter" && void make()} />
    </label>
  );

  return (
    <Modal label="New smart folder" onClose={onClose}>
      <h3 className="panel-title">New smart folder</h3>
      {problem ? <p role="alert">{problem}</p> : null}
      {box("Name", name, setName)}
      <label className="field">
        <span className="field-label">In folder</span>
        <select className="select" value={inFolder} onChange={(e) => setInFolder(e.target.value)}>
          <option value="">Any folder</option>
          {folders.map((f) => (
            <option key={f} value={f}>
              {f}
            </option>
          ))}
        </select>
      </label>
      {box("Tags (any of them)", tag, setTag)}
      {box("Words", text, setText)}
      {box("Changed in the last (days)", within, setWithin, "number")}
      {box("Not changed for (days)", older, setOlder, "number")}
      <label style={{ display: "flex", gap: 6, fontSize: 12.5 }}>
        <input type="checkbox" checked={pinnedOnly} onChange={(e) => setPinnedOnly(e.target.checked)} />
        <span>Pinned notes only</span>
      </label>
      <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
        <button type="button" className="btn ghost sm" onClick={onClose}>
          Cancel
        </button>
        <button type="button" className="btn primary sm" disabled={!ready} onClick={() => void make()}>
          Make smart folder
        </button>
      </div>
    </Modal>
  );
}
