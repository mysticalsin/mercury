import {
  CheckSquare,
  FileText,
  Link as LinkIcon,
  MessageCircle,
  Paperclip,
  Sparkles,
  Upload,
  X,
} from "lucide-react";
import { type ChangeEvent, type DragEvent, useEffect, useRef, useState } from "react";
import { client } from "../api/client";

const MAX_DROP_BYTES = 10 * 1024 * 1024; // 10 MB
/** How much of a staged file Ask receives in its prompt. */
const ASK_FILE_CHARS = 50_000;

/** The text of a staged file, or null when it is not text. */
async function readableText(file: File): Promise<string | null> {
  const named = /\.(md|markdown|txt|csv|json|html?|xml|ya?ml)$/i.test(file.name);
  if (!file.type.startsWith("text/") && !named && file.type !== "application/json") return null;
  const content = await file.text();
  return content.includes("\u0000") ? null : content;
}

type Destination = "note" | "todo" | "ask";

interface DropOrbProps {
  onRefresh: () => void;
  onAskMind: (prompt: string) => void;
  onOpenNote: (id: string) => void;
  say: (msg: string) => void;
}

function isLikelyUrl(text: string): boolean {
  const trimmed = text.trim();
  return /^https?:\/\/\S+$/i.test(trimmed);
}

function defaultTitleFor(text: string, file: File | null): string {
  if (file) return file.name;
  const trimmed = text.trim();
  if (!trimmed) return "";
  if (isLikelyUrl(trimmed)) {
    try {
      const u = new URL(trimmed);
      return `${u.hostname}${u.pathname === "/" ? "" : u.pathname}`.slice(0, 64);
    } catch {
      return trimmed.slice(0, 64);
    }
  }
  const firstLine = trimmed.split("\n")[0]?.trim() || trimmed;
  return firstLine.slice(0, 64);
}

async function fileToBase64(file: File): Promise<string> {
  const buf = new Uint8Array(await file.arrayBuffer());
  let binary = "";
  const chunk = 0x8000;
  for (let i = 0; i < buf.length; i += chunk) {
    binary += String.fromCharCode(...buf.subarray(i, i + chunk));
  }
  return btoa(binary);
}

export function DropOrb({ onRefresh, onAskMind, onOpenNote, say }: DropOrbProps) {
  const [open, setOpen] = useState(false);
  const [text, setText] = useState("");
  const [file, setFile] = useState<File | null>(null);
  const [title, setTitle] = useState("");
  const [destination, setDestination] = useState<Destination>("note");
  const [dragging, setDragging] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const inputRef = useRef<HTMLTextAreaElement | null>(null);
  /** The Store note already created for the staged file, kept if attaching the file then fails. */
  const pendingStoreNote = useRef<string | null>(null);

  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => {
      if ((ev.metaKey || ev.ctrlKey) && ev.shiftKey && ev.key.toLowerCase() === "o") {
        ev.preventDefault();
        setOpen((prev) => !prev);
      } else if (ev.key === "Escape" && open) {
        setOpen(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open]);

  useEffect(() => {
    if (open) {
      window.setTimeout(() => inputRef.current?.focus(), 20);
    }
  }, [open]);

  const stageFile = (picked: File | null) => {
    if (!picked) return;
    if (picked.size > MAX_DROP_BYTES) {
      setError(`"${picked.name}" is ${(picked.size / (1024 * 1024)).toFixed(1)} MB. Drop Orb accepts files up to 10 MB.`);
      return;
    }
    setError(null);
    pendingStoreNote.current = null;
    setFile(picked);
    setTitle(picked.name);
    if (destination === "todo") setDestination("note");
  };

  const handleFileChange = (ev: ChangeEvent<HTMLInputElement>) => {
    stageFile(ev.target.files?.[0] ?? null);
    ev.target.value = "";
  };

  const handleDrop = (ev: DragEvent<HTMLDivElement>) => {
    ev.preventDefault();
    setDragging(false);
    const droppedFile = ev.dataTransfer.files?.[0];
    if (droppedFile) {
      stageFile(droppedFile);
      return;
    }
    const droppedText = ev.dataTransfer.getData("text/uri-list") || ev.dataTransfer.getData("text/plain");
    if (droppedText.trim()) {
      setError(null);
      setText(droppedText.trim());
      if (!title.trim()) setTitle(defaultTitleFor(droppedText.trim(), null));
    }
  };

  const clearStage = () => {
    pendingStoreNote.current = null;
    setText("");
    setFile(null);
    setTitle("");
    setError(null);
  };

  const hasContent = Boolean(file || text.trim());
  const linkMode = !file && isLikelyUrl(text);
  const resolvedTitle = title.trim() || defaultTitleFor(text, file) || "Quick capture";
  const destinationDetail =
    destination === "todo"
      ? "Local To-dos list (To-do)"
      : destination === "ask"
        ? "Ask your Mind (opens a new prompt without saving a file)"
        : file
          ? "Local Vault → Store folder (file attached locally)"
          : linkMode
            ? "Local Vault → Links folder (saved link card)"
            : "Local Vault → Quick Notes folder (plain Markdown)";

  const confirmAction = async () => {
    if (!hasContent || saving) return;
    setSaving(true);
    setError(null);
    try {
      if (destination === "ask") {
        let promptText = text.trim();
        if (file) {
          const content = await readableText(file);
          if (content === null) {
            setError(`"${file.name}" is not a text file, so Ask cannot read it. Save it to Store instead.`);
            return;
          }
          const room = ASK_FILE_CHARS;
          const shown = content.length > room ? `${content.slice(0, room)}\n[Only the first ${room.toLocaleString("en-US")} characters of this file are included.]` : content;
          promptText = `Help me organize and summarize "${file.name}" (${Math.max(1, Math.round(file.size / 1024))} KB)${text.trim() ? `: ${text.trim()}` : "."}\n\nAttached file contents:\n${shown}`;
        }
        clearStage();
        setOpen(false);
        onAskMind(promptText);
        return;
      }

      if (destination === "todo") {
        await client.createTask({
          title: resolvedTitle,
          body: text.trim(),
          priority: "medium",
          tags: ["drop-orb"],
        });
        say(`Added to-do "${resolvedTitle}"`);
        clearStage();
        setOpen(false);
        onRefresh();
        return;
      }

      if (file) {
        if (file.size === 0) {
          setError('"' + file.name + '" is empty, so it cannot be stored as an attachment. Nothing was saved.');
          return;
        }
        const createdId = pendingStoreNote.current
          ? pendingStoreNote.current
          : (
              await client.upsertNote({
          title: resolvedTitle,
          body: `${text.trim() ? `${text.trim()}\n\n` : ""}Stored locally via Mercury Drop Orb.\n\n- File: \`${file.name}\`\n- Type: \`${file.type || "application/octet-stream"}\`\n- Size: ${Math.max(1, Math.round(file.size / 1024))} KB\n`,
          folder: "Store",
          category: file.type.startsWith("image/") ? "photo" : "file",
          tags: ["drop-orb", "store"],
              })
            ).note.id;
        pendingStoreNote.current = createdId;
        const b64 = await fileToBase64(file);
        await client.addAttachment(createdId, file.name, file.type || "application/octet-stream", b64);
        pendingStoreNote.current = null;
        say(`Saved "${file.name}" in Store`);
        clearStage();
        setOpen(false);
        onRefresh();
        onOpenNote(createdId);
        return;
      }

      if (linkMode) {
        const res = await client.captureLink({
          url: text.trim(),
          title: title.trim() || undefined,
          tags: ["drop-orb", "link"],
        });
        say(`Saved link "${res.note.title}" in Links`);
        clearStage();
        setOpen(false);
        onRefresh();
        return;
      }

      const res = await client.upsertNote({
        title: resolvedTitle,
        body: text.trim(),
        folder: "Quick Notes",
        category: "capture",
        tags: ["drop-orb"],
      });
      say(`Saved "${res.note.title}" in Quick Notes`);
      clearStage();
      setOpen(false);
      onRefresh();
    } catch (ex) {
      const msg = ex instanceof Error ? ex.message : "Could not complete capture.";
      setError(msg);
      say(msg);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="drop-orb-root">
      {open ? (
        <section
          className={`drop-orb-panel${dragging ? " dragging" : ""}`}
          role="dialog"
          aria-label="Mercury Drop Orb"
          data-testid="lb-drop-orb-panel"
          onDragOver={(ev) => {
            ev.preventDefault();
            setDragging(true);
          }}
          onDragLeave={() => setDragging(false)}
          onDrop={handleDrop}
        >
          <header className="drop-orb-head">
            <div className="drop-orb-title-wrap">
              <span className="drop-orb-dot" aria-hidden="true" />
              <div>
                <h3>Mercury Drop Orb</h3>
                <p>Drop text, links, or a file up to 10 MB, and review where it goes before saving.</p>
              </div>
            </div>
            <button
              type="button"
              className="btn ghost sm icon-only"
              aria-label="Close Drop Orb"
              onClick={() => setOpen(false)}
            >
              <X size={14} />
            </button>
          </header>

          <div className="drop-orb-stage">
            <textarea
              ref={inputRef}
              className="input drop-orb-textarea"
              rows={3}
              placeholder="Paste a thought, URL, or drop a file here…"
              value={text}
              onChange={(ev) => {
                const next = ev.target.value;
                setText(next);
                setError(null);
              }}
              data-testid="lb-drop-orb-input"
            />
            <div className="drop-orb-file-row">
              <label className="btn sm" style={{ cursor: "pointer" }}>
                <Upload size={13} /> {file ? "Replace file" : "Choose file (max 10 MB)"}
                <input
                  type="file"
                  hidden
                  onChange={handleFileChange}
                  data-testid="lb-drop-orb-file-input"
                />
              </label>
              {file ? (
                <span className="chip" data-testid="lb-drop-orb-file-chip">
                  <Paperclip size={11} /> {file.name} ({Math.max(1, Math.round(file.size / 1024))} KB)
                  <button
                    type="button"
                    aria-label="Remove staged file"
                    className="drop-orb-chip-x"
                    onClick={() => setFile(null)}
                  >
                    <X size={10} />
                  </button>
                </span>
              ) : (
                <span className="drop-orb-hint">Nothing is written until you confirm below.</span>
              )}
            </div>
          </div>

          {error ? (
            <div className="drop-orb-error" role="alert" data-testid="lb-drop-orb-error">
              {error}
            </div>
          ) : null}

          {hasContent ? (
            <div className="drop-orb-review" data-testid="lb-drop-orb-review">
              <div className="drop-orb-review-head">
                <span className="chip">
                  {file ? (
                    <>
                      <Paperclip size={11} /> File ready for review
                    </>
                  ) : linkMode ? (
                    <>
                      <LinkIcon size={11} /> Link ready for review
                    </>
                  ) : (
                    <>
                      <FileText size={11} /> Note ready for review
                    </>
                  )}
                </span>
                <span className="drop-orb-dest-label">{destinationDetail}</span>
              </div>

              <div className="seg-tabs" role="radiogroup" aria-label="Choose destination">
                <button
                  type="button"
                  role="radio"
                  aria-checked={destination === "note"}
                  className={`seg-tab ${destination === "note" ? "active" : ""}`}
                  onClick={() => setDestination("note")}
                >
                  <FileText size={12} /> {linkMode ? "Save Link" : "Save as Note"}
                </button>
                {!file ? (
                  <button
                    type="button"
                    role="radio"
                    aria-checked={destination === "todo"}
                    className={`seg-tab ${destination === "todo" ? "active" : ""}`}
                    onClick={() => setDestination("todo")}
                  >
                    <CheckSquare size={12} /> Create To-do
                  </button>
                ) : null}
                <button
                  type="button"
                  role="radio"
                  aria-checked={destination === "ask"}
                  className={`seg-tab ${destination === "ask" ? "active" : ""}`}
                  onClick={() => setDestination("ask")}
                >
                  <MessageCircle size={12} /> Ask Mercury
                </button>
              </div>

              {destination !== "ask" ? (
                <label className="field">
                  <span className="field-label">Title before saving</span>
                  <input
                    type="text"
                    className="input"
                    value={title}
                    placeholder={defaultTitleFor(text, file) || "Title…"}
                    onChange={(ev) => setTitle(ev.target.value)}
                    data-testid="lb-drop-orb-title"
                  />
                </label>
              ) : null}

              <div className="drop-orb-actions">
                <button type="button" className="btn ghost sm" onClick={clearStage}>
                  Discard
                </button>
                <button
                  type="button"
                  className="btn primary sm"
                  disabled={saving}
                  onClick={() => void confirmAction()}
                  data-testid="lb-drop-orb-confirm"
                >
                  <Sparkles size={12} />
                  {saving
                    ? "Saving…"
                    : destination === "ask"
                      ? "Open in Ask your Mind"
                      : destination === "todo"
                        ? "Confirm & Create To-do"
                        : "Confirm & Save locally"}
                </button>
              </div>
            </div>
          ) : null}
        </section>
      ) : null}

      <button
        type="button"
        className={`drop-orb-fab${open ? " active" : ""}`}
        onClick={() => setOpen((prev) => !prev)}
        aria-expanded={open}
        aria-label="Open Mercury Drop Orb (Cmd+Shift+O)"
        title="Drop Orb · Quick capture with review (⌘⇧O)"
        data-testid="lb-drop-orb-btn"
      >
        <span className="drop-orb-sphere" aria-hidden="true" />
        <span className="drop-orb-fab-label">Drop</span>
      </button>
    </div>
  );
}
