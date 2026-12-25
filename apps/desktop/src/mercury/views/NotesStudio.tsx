import {
  Bold,
  CheckSquare,
  CloudUpload,
  Code,
  Columns2,
  Eye,
  FileText,
  Folder,
  FolderPlus,
  Hash,
  Heading2,
  Link2,
  Lock,
  Paperclip,
  PenLine,
  Pin,
  Plus,
  Save,
  Sparkles,
  Square,
  Table,
  Trash2,
  Unlock,
  Volume2,
} from "lucide-react";
import { type ChangeEvent, type DragEvent, type ReactNode, useDeferredValue, useEffect, useMemo, useReducer, useRef, useState } from "react";
import {
  ApiError,
  client,
  type EnterpriseStatus,
  type NoteAttachment,
  type NoteItem,
  type NoteMentionsView,
  type VaultOverview,
} from "../api/client";
import { Modal } from "../components/Modal";
import { isSpeechSupported, speakText, stopSpeaking } from "../speech";
import { EnterprisePushModal } from "./EnterprisePushModal";

interface NotesStudioProps {
  overview: VaultOverview;
  enterprise?: EnterpriseStatus | null;
  selectedNoteId: string | null;
  onSelectNote: (id: string | null) => void;
  onRefresh: () => Promise<void> | void;
  say: (msg: string) => void;
}

type FilterMode =
  | { kind: "all" }
  | { kind: "pinned" }
  | { kind: "locked" }
  | { kind: "folder"; name: string }
  | { kind: "smart"; id: string }
  | { kind: "tag"; tag: string };

type ViewMode = "edit" | "split" | "preview";

interface Draft {
  title: string;
  folder: string;
  category: string;
  department: string;
  tagsText: string;
  body: string;
  /** The version of the note these words started from. */
  version?: string | number;
}

const NEW = "";
const DRAFTS_STORAGE_KEY = "mercury:notes-studio-drafts:v1";
const BLANK: Draft = { title: "", folder: "Notes", category: "note", department: "", tagsText: "", body: "" };

function loadStoredDrafts(): Map<string, Draft> {
  const map = new Map<string, Draft>();
  try {
    const raw = window.sessionStorage.getItem(DRAFTS_STORAGE_KEY);
    if (!raw) return map;
    const parsed = JSON.parse(raw) as Record<string, Draft>;
    for (const [k, v] of Object.entries(parsed)) {
      if (v && typeof v === "object" && typeof v.body === "string") map.set(k, v);
    }
  } catch {
    // Ignore storage unavailability or malformed data.
  }
  return map;
}

function persistDrafts(map: Map<string, Draft>): void {
  try {
    if (map.size === 0) {
      window.sessionStorage.removeItem(DRAFTS_STORAGE_KEY);
    } else {
      window.sessionStorage.setItem(DRAFTS_STORAGE_KEY, JSON.stringify(Object.fromEntries(map.entries())));
    }
  } catch {
    // Ignore storage quota or sandbox errors.
  }
}

/** Unsaved text by note, persisted in sessionStorage across navigation and reloads. */
const drafts = loadStoredDrafts();
const setDraft = (key: string, value: Draft) => {
  drafts.set(key, value);
  persistDrafts(drafts);
};
const clearDraft = (key: string) => {
  drafts.delete(key);
  persistDrafts(drafts);
};

const saved = (note: NoteItem): Draft => ({
  title: note.title,
  folder: note.folder || "Notes",
  category: note.category,
  department: note.department ?? "",
  tagsText: note.tags.join(", "),
  body: note.body,
  version: note.version,
});

function stripMarkdownPreview(body: string, title: string): string {
  const lines = body
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => {
      if (!l || l === "---") return false;
      // Skip duplicate H1 repeating the note title
      if (l.startsWith("# ") && l.slice(2).trim().toLowerCase() === title.trim().toLowerCase()) {
        return false;
      }
      return true;
    })
    .map((l) =>
      l
        .replace(/^#{1,6}\s+/, "")
        .replace(/^- \[[ xX]\]\s+/, "")
        .replace(/^[-*]\s+/, "")
        .replace(/\*\*([^*]+)\*\*/g, "$1")
        .replace(/`([^`]+)`/g, "$1")
        .replace(/\[\[([^\]|]+)(?:\|([^\]]+))?\]\]/g, (_, target, alias) => alias || target),
    );
  return lines.join(" ").slice(0, 140) || "Empty note";
}

function formatShortDate(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso.slice(0, 10);
  return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

/** A change the person made here must not make their own unsaved words look outdated. */
const carry = (before: NoteItem, after: NoteItem) => {
  const draft = drafts.get(before.id);
  if (draft && draft.version === before.version) {
    draft.version = after.version;
    persistDrafts(drafts);
  }
};

const CHECKBOX = /^(\s*- \[)([ xX])(\] )/;

function toggleLine(body: string, idx: number): string {
  let seen = -1;
  return body
    .split("\n")
    .map((line) =>
      CHECKBOX.test(line) && ++seen === idx
        ? line.replace(CHECKBOX, (_, before, mark, after) => before + (mark === " " ? "x" : " ") + after)
        : line,
    )
    .join("\n");
}

function renderInlineMarkdown(
  text: string,
  allNotes: NoteItem[],
  onJumpNote: (id: string) => void,
): ReactNode[] {
  const parts = text.split(/(\[\[[^\]]+\]\]|\*\*[^*]+\*\*|`[^`]+`)/g);
  return parts.map((part, idx) => {
    if (part.startsWith("[[") && part.endsWith("]]")) {
      const inner = part.slice(2, -2);
      const [targetName, alias] = inner.split("|");
      const target = allNotes.find(
        (n) =>
          n.title.toLowerCase() === targetName.trim().toLowerCase() ||
          n.aliases.some((a) => a.toLowerCase() === targetName.trim().toLowerCase()),
      );
      return target ? (
        <button
          key={idx}
          type="button"
          className="wikilink-btn"
          onClick={() => onJumpNote(target.id)}
          title={`Open ${target.title}`}
        >
          {alias || targetName}
        </button>
      ) : (
        <span key={idx} title={`No note is called ${targetName}`}>
          {alias || targetName}
        </span>
      );
    }
    if (part.startsWith("**") && part.endsWith("**") && part.length > 4) {
      return <strong key={idx}>{part.slice(2, -2)}</strong>;
    }
    if (part.startsWith("`") && part.endsWith("`") && part.length > 2) {
      return (
        <code
          key={idx}
          style={{
            padding: "1px 5px",
            borderRadius: 4,
            background: "var(--surface)",
            border: "1px solid var(--border)",
          }}
        >
          {part.slice(1, -1)}
        </code>
      );
    }
    return <span key={idx}>{part}</span>;
  });
}

function RichMarkdownPreview({
  body,
  allNotes,
  onToggleCheckbox,
  onJumpNote,
}: {
  body: string;
  allNotes: NoteItem[];
  onToggleCheckbox: (idx: number) => void;
  onJumpNote: (noteId: string) => void;
}) {
  const lines = body.split("\n");
  const blocks: ReactNode[] = [];
  let checkboxCounter = 0;
  let i = 0;

  while (i < lines.length) {
    const raw = lines[i];
    const trimmed = raw.trim();

    // Fenced code block
    if (trimmed.startsWith("```")) {
      const codeLines: string[] = [];
      i++;
      while (i < lines.length && !lines[i].trim().startsWith("```")) {
        // The vault counts these too when it ticks a box by its position.
        if (CHECKBOX.test(lines[i])) checkboxCounter++;
        codeLines.push(lines[i]);
        i++;
      }
      blocks.push(
        <pre key={`code-${i}`} className="code-block" style={{ margin: "8px 0" }}>
          {codeLines.join("\n")}
        </pre>,
      );
      i++;
      continue;
    }

    // Markdown pipe table
    if (
      trimmed.startsWith("|") &&
      trimmed.endsWith("|") &&
      i + 1 < lines.length &&
      lines[i + 1].trim().startsWith("|") &&
      lines[i + 1].includes("---")
    ) {
      const parseRow = (r: string) =>
        r
          .trim()
          .replace(/^\|/, "")
          .replace(/\|$/, "")
          .split("|")
          .map((c) => c.trim());
      const headers = parseRow(trimmed);
      const rows: string[][] = [];
      i += 2;
      while (i < lines.length && lines[i].trim().startsWith("|")) {
        rows.push(parseRow(lines[i]));
        i++;
      }
      blocks.push(
        <table key={`tbl-${i}`}>
          <thead>
            <tr>
              {headers.map((h, hi) => (
                <th key={hi}>{h}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map((r, ri) => (
              <tr key={ri}>
                {r.map((c, ci) => (
                  <td key={ci}>{renderInlineMarkdown(c, allNotes, onJumpNote)}</td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>,
      );
      continue;
    }

    // Interactive checklist item
    if (trimmed.startsWith("- [ ] ") || trimmed.startsWith("- [x] ") || trimmed.startsWith("- [X] ")) {
      const checked = !trimmed.startsWith("- [ ] ");
      const label = trimmed.slice(6);
      const thisIdx = checkboxCounter++;
      blocks.push(
        <label key={`chk-${i}`} className="apple-checklist-row">
          <input
            type="checkbox"
            checked={checked}
            onChange={() => onToggleCheckbox(thisIdx)}
          />
          <span
            style={{
              textDecoration: checked ? "line-through" : "none",
              opacity: checked ? 0.6 : 1,
            }}
          >
            {renderInlineMarkdown(label, allNotes, onJumpNote)}
          </span>
        </label>,
      );
      i++;
      continue;
    }

    if (trimmed.startsWith("# ")) {
      blocks.push(<h1 key={`h1-${i}`} style={{ fontSize: 20 }}>{trimmed.slice(2)}</h1>);
    } else if (trimmed.startsWith("## ")) {
      blocks.push(<h2 key={`h2-${i}`} style={{ fontSize: 16.5 }}>{trimmed.slice(3)}</h2>);
    } else if (trimmed.startsWith("### ")) {
      blocks.push(<h3 key={`h3-${i}`} style={{ fontSize: 14.5 }}>{trimmed.slice(4)}</h3>);
    } else if (trimmed.startsWith("- ") || trimmed.startsWith("* ")) {
      blocks.push(
        <div key={`li-${i}`} style={{ display: "flex", gap: 8, padding: "2px 0 2px 6px" }}>
          <span style={{ color: "var(--ink-muted)" }}>·</span>
          <div>{renderInlineMarkdown(trimmed.slice(2), allNotes, onJumpNote)}</div>
        </div>,
      );
    } else if (!trimmed) {
      blocks.push(<div key={`sp-${i}`} style={{ height: 8 }} />);
    } else {
      blocks.push(
        <p key={`p-${i}`} style={{ margin: "4px 0" }}>
          {renderInlineMarkdown(raw, allNotes, onJumpNote)}
        </p>,
      );
    }
    i++;
  }

  return <>{blocks}</>;
}

export function NotesStudio({
  overview,
  enterprise: initialEnterprise,
  selectedNoteId,
  onSelectNote,
  onRefresh,
  say,
}: NotesStudioProps) {
  const [filter, setFilter] = useState<FilterMode>({ kind: "all" });
  const [listQuery, setListQuery] = useState("");
  const [newFolderName, setNewFolderName] = useState("");
  const [creatingFolder, setCreatingFolder] = useState(false);
  const [showAllTags, setShowAllTags] = useState(false);

  const [blank, setBlank] = useState(BLANK);
  const [isNew, setIsNew] = useState(() => !selectedNoteId && drafts.has(NEW));
  const [viewMode, setViewMode] = useState<ViewMode>("edit");
  const [saving, setSaving] = useState(false);
  const [viewing, setViewing] = useState<{ note: string; attachment: NoteAttachment } | null>(null);
  const [conflict, setConflict] = useState<string | null>(null);
  const [draggingFile, setDraggingFile] = useState(false);
  const [mentions, setMentions] = useState<NoteMentionsView | null>(null);
  const [showMentions, setShowMentions] = useState(false);
  const [armedDelete, setArmedDelete] = useState(false);

  // AES-256-GCM Locked Notes state
  const [lockModalMode, setLockModalMode] = useState<"lock" | "unlock" | null>(null);
  const [passphrase, setPassphrase] = useState("");
  const [persistUnlock, setPersistUnlock] = useState(false);
  const [unlockedCache, setUnlockedCache] = useState<Record<string, NoteItem>>({});

  // Enterprise push modal state
  const [fetchedEnterprise, setFetchedEnterprise] = useState<EnterpriseStatus | null>(null);
  const enterprise = initialEnterprise !== undefined ? initialEnterprise : fetchedEnterprise;
  const [pushOpen, setPushOpen] = useState(false);
  const [speaking, setSpeaking] = useState(false);

  useEffect(() => {
    stopSpeaking();
    setSpeaking(false);
    return () => stopSpeaking();
  }, [selectedNoteId]);

  useEffect(() => {
    if (initialEnterprise !== undefined) return;
    void client
      .enterpriseStatus()
      .then(setFetchedEnterprise)
      .catch(() => setFetchedEnterprise(null));
  }, [initialEnterprise]);

  const allTags = useMemo(() => {
    const counts = new Map<string, number>();
    for (const n of overview.notes) {
      for (const t of n.tags) {
        counts.set(t, (counts.get(t) ?? 0) + 1);
      }
    }
    return [...counts.entries()].sort((a, b) => b[1] - a[1]);
  }, [overview.notes]);

  const deferredListQuery = useDeferredValue(listQuery);
  const filteredNotes = useMemo(() => {
    const q = deferredListQuery.trim().toLowerCase();
    return overview.notes.filter((n) => {
      if (filter.kind === "pinned" && !n.pinned) return false;
      if (filter.kind === "locked" && !n.locked) return false;
      if (filter.kind === "folder" && n.folder !== filter.name) return false;
      if (filter.kind === "tag" && !n.tags.includes(filter.tag)) return false;
      if (filter.kind === "smart") {
        const sf = overview.smart_folders.find((s) => s.id === filter.id);
        if (sf) {
          if (sf.pinnedOnly && !n.pinned) return false;
          if (sf.hasChecklist && !n.body.includes("- [ ] ") && !n.body.includes("- [x] ")) return false;
          if (sf.sourceApp === "mac-synced" && !n.source_app) return false;
          if (sf.tags.length > 0 && !sf.tags.some((t) => n.tags.includes(t))) return false;
        }
      }
      if (q) {
        return (
          n.title.toLowerCase().includes(q) ||
          n.folder.toLowerCase().includes(q) ||
          n.tags.some((t) => t.toLowerCase().includes(q)) ||
          (!n.locked && n.body.toLowerCase().includes(q))
        );
      }
      return true;
    });
  }, [overview.notes, overview.smart_folders, filter, deferredListQuery]);

  // The list is sorted by its newest change. A note that is open stays open when another one moves up.
  const onScreen = useRef<string | null>(null);
  const rawActive =
    overview.notes.find((n) => n.id === selectedNoteId) ??
    filteredNotes.find((n) => n.id === onScreen.current) ??
    filteredNotes[0] ??
    overview.notes[0] ??
    null;
  onScreen.current = rawActive?.id ?? null;
  const active = rawActive && unlockedCache[rawActive.id] ? unlockedCache[rawActive.id] : rawActive;
  const isLockedView = Boolean(rawActive?.locked && !unlockedCache[rawActive.id]);

  // Opened with its passphrase but still encrypted on disk: the vault takes no changes, and the text must not leave this view.
  const reading = Boolean(!isNew && active?.locked && !isLockedView);

  const draftKey = isNew ? NEW : (active?.id ?? NEW);
  const shown = useRef(draftKey);
  shown.current = draftKey;
  const draft = reading ? undefined : drafts.get(draftKey);
  const unsaved = draft !== undefined;
  const form = draft ?? (isNew || !active ? blank : saved(active));
  const { title, folder, category, department, tagsText, body } = form;
  const [, redraw] = useReducer((n: number) => n + 1, 0);
  const edit = (change: Partial<Draft>) => {
    if (reading) return;
    setDraft(draftKey, { ...form, ...change });
    redraw();
  };

  useEffect(() => {
    if (!unsaved) return;
    const onBeforeUnload = (e: BeforeUnloadEvent) => {
      e.preventDefault();
      e.returnValue = "";
    };
    window.addEventListener("beforeunload", onBeforeUnload);
    return () => window.removeEventListener("beforeunload", onBeforeUnload);
  }, [unsaved]);

  useEffect(() => {
    if (isNew || !active) return;
    setArmedDelete(false);
    setMentions(null);
    if (isLockedView) return;
    let here = true;
    void client
      .noteMentions(active.id)
      .then((found) => here && setMentions(found))
      .catch(() => {});
    return () => {
      here = false;
    };
  }, [active?.id, active?.updated, isNew, isLockedView]);

  useEffect(() => {
    if (selectedNoteId) setIsNew(false);
  }, [selectedNoteId]);

  const startNew = () => {
    onSelectNote(null);
    setIsNew(true);
    setViewMode("edit");
    setBlank({
      ...BLANK,
      folder: filter.kind === "folder" ? filter.name : "Notes",
      body: "- [ ] First checklist item\n",
    });
    setMentions(null);
  };

  const save = async (version = form.version) => {
    if (!title.trim() || saving || reading) return;
    setSaving(true);
    try {
      const tags = tagsText
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean);
      const res = await client.upsertNote({
        id: isNew ? undefined : active?.id,
        title: title.trim(),
        body,
        folder: folder.trim() || "Notes",
        category: category.trim() || "note",
        department: department.trim() || undefined,
        tags,
        version: isNew ? undefined : version,
      });
      setConflict(null);
      say(`Saved "${res.note.title}" in ${res.note.folder}`);
      await onRefresh();
      const typed = drafts.get(draftKey);
      clearDraft(draftKey);
      // Words typed while the note was being saved are still unsaved.
      if (typed && typed !== form) setDraft(res.note.id, { ...typed, version: res.note.version });
      if (shown.current !== draftKey) return;
      setIsNew(false);
      onSelectNote(res.note.id);
    } catch (ex) {
      if (ex instanceof ApiError && ex.status === 409 && !isNew) {
        await onRefresh();
        setConflict(draftKey);
      }
      say(ex instanceof Error ? ex.message : "Could not save note");
    } finally {
      setSaving(false);
    }
  };

  const discard = () => {
    clearDraft(draftKey);
    setConflict(null);
    setIsNew(false);
    redraw();
  };

  const createFolder = async () => {
    const clean = newFolderName.trim();
    if (!clean) return;
    try {
      await client.createFolder(clean);
      setNewFolderName("");
      setCreatingFolder(false);
      setFilter({ kind: "folder", name: clean });
      say(`Created folder "${clean}"`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not create folder");
    }
  };

  const togglePin = async () => {
    if (!active || isNew) return;
    try {
      const res = await client.pinNote(active.id, !active.pinned);
      carry(active, res.note);
      say(res.note.pinned ? `Pinned "${res.note.title}"` : `Unpinned "${res.note.title}"`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not toggle pin");
    }
  };

  const closeLock = () => {
    setLockModalMode(null);
    setPassphrase("");
    setPersistUnlock(false);
  };

  const submitLock = async () => {
    if (!rawActive || !passphrase) return;
    try {
      if (lockModalMode === "lock") {
        await client.lockNote(rawActive.id, passphrase);
        clearDraft(rawActive.id);
        setUnlockedCache((prev) => {
          const copy = { ...prev };
          delete copy[rawActive.id];
          return copy;
        });
        say(`Encrypted "${rawActive.title}" with AES-256-GCM`);
        onRefresh();
      } else if (lockModalMode === "unlock") {
        const res = await client.unlockNote(rawActive.id, passphrase, persistUnlock);
        if (persistUnlock) {
          setUnlockedCache((prev) => {
            const copy = { ...prev };
            delete copy[rawActive.id];
            return copy;
          });
          onRefresh();
        } else {
          setUnlockedCache((prev) => ({ ...prev, [rawActive.id]: res.note }));
        }
        say(`Unlocked "${res.note.title}"`);
      }
      closeLock();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Passphrase rejected");
    }
  };

  const lockAgain = () => {
    if (!rawActive) return;
    setUnlockedCache(({ [rawActive.id]: _, ...others }) => others);
    say(`Locked "${rawActive.title}" again`);
  };

  const toggleChecklistLine = async (idx: number) => {
    if (reading) {
      say("Remove the lock to change this note");
      return;
    }
    if (unsaved || isNew || !active) {
      edit({ body: toggleLine(body, idx) });
      return;
    }
    try {
      await client.toggleCheckbox(active.id, idx);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not toggle checklist item");
    }
  };

  const uploadAttachmentFile = async (file: File) => {
    if (!active || isNew) return;
    try {
      const buf = new Uint8Array(await file.arrayBuffer());
      const CHUNK = 0x8000;
      const parts: string[] = [];
      for (let i = 0; i < buf.length; i += CHUNK) {
        parts.push(String.fromCharCode(...buf.subarray(i, i + CHUNK)));
      }
      const b64 = btoa(parts.join(""));
      const res = await client.addAttachment(active.id, file.name, file.type || "application/octet-stream", b64);
      carry(active, res.note);
      say(`Attached "${res.attachment.name}" (${Math.max(1, Math.round(res.attachment.size_bytes / 1024))} KB)`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Attachment upload failed");
    }
  };

  const handleAttachFile = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (file) await uploadAttachmentFile(file);
    e.target.value = "";
  };

  const handleDrop = async (e: DragEvent) => {
    e.preventDefault();
    setDraggingFile(false);
    const file = e.dataTransfer.files?.[0];
    if (file && active && !isNew && !active.locked) {
      await uploadAttachmentFile(file);
    }
  };

  const appendSnippet = (snippet: string) => {
    if (viewMode === "preview") setViewMode("edit");
    edit({ body: body.endsWith("\n") || !body ? body + snippet : `${body}\n${snippet}` });
  };

  const remove = async () => {
    if (!active || isNew) return;
    if (!armedDelete) {
      setArmedDelete(true);
      return;
    }
    try {
      await client.deleteNote(active.id);
      clearDraft(active.id);
      setArmedDelete(false);
      onSelectNote(null);
      say(`Deleted "${active.title}"`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not delete note");
    }
  };

  const linkOne = async (sourceId: string, sourceTitle: string) => {
    if (!active) return;
    try {
      const res = await client.linkMention(active.id, sourceId);
      say(`Linked "${res.matched_text}" in ${sourceTitle} to [[${active.title}]]`);
      onRefresh();
      const refreshed = await client.noteMentions(active.id);
      setMentions(refreshed);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not link mention");
    }
  };

  const pinnedNotes = filteredNotes.filter((n) => n.pinned);
  const regularNotes = filteredNotes.filter((n) => !n.pinned);
  const wordCount = body.trim() ? body.trim().split(/\s+/).length : 0;
  const readMins = Math.max(1, Math.round(wordCount / 220));
  const visibleTags = showAllTags ? allTags : allTags.slice(0, 8);

  return (
    <div className="apple-notes-3pane" data-testid="lb-notes-studio">
      {/* Pane 1: Folders, Smart Folders & Compact Tags */}
      <aside className="panel-card apple-pane-folders" aria-label="Folders and Smart Folders">
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", padding: "0 4px" }}>
          <span style={{ fontSize: 12, fontWeight: 600, color: "var(--ink-secondary)" }}>Library</span>
          <button
            type="button"
            className="btn ghost sm icon-only"
            onClick={() => setCreatingFolder((v) => !v)}
            title="New folder"
            aria-label="New folder"
          >
            <FolderPlus size={14} />
          </button>
        </div>

        {creatingFolder ? (
          <div style={{ display: "flex", gap: 6 }}>
            <input
              type="text"
              className="input"
              style={{ height: 30 }}
              placeholder="Folder name…"
              value={newFolderName}
              onChange={(e) => setNewFolderName(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && void createFolder()}
            />
            <button type="button" className="btn sm pousse" onClick={() => void createFolder()}>
              Add
            </button>
          </div>
        ) : null}

        <div className="folder-list">
          <button
            type="button"
            className={`folder-row ${filter.kind === "all" ? "active" : ""}`}
            onClick={() => setFilter({ kind: "all" })}
          >
            <span><FileText size={13} /> All Notes</span>
            <span className="folder-count">{overview.notes.length}</span>
          </button>
          <button
            type="button"
            className={`folder-row ${filter.kind === "pinned" ? "active" : ""}`}
            onClick={() => setFilter({ kind: "pinned" })}
          >
            <span><Pin size={13} /> Pinned</span>
            <span className="folder-count">{overview.notes.filter((n) => n.pinned).length}</span>
          </button>
          <button
            type="button"
            className={`folder-row ${filter.kind === "locked" ? "active" : ""}`}
            onClick={() => setFilter({ kind: "locked" })}
          >
            <span><Lock size={13} /> Locked</span>
            <span className="folder-count">{overview.notes.filter((n) => n.locked).length}</span>
          </button>
        </div>

        <div className="folder-section-title">Folders</div>
        <div className="folder-list">
          {overview.folders.map((f) => (
            <button
              key={f}
              type="button"
              className={`folder-row ${filter.kind === "folder" && filter.name === f ? "active" : ""}`}
              onClick={() => setFilter({ kind: "folder", name: f })}
            >
              <span><Folder size={13} /> {f}</span>
              <span className="folder-count">{overview.notes.filter((n) => n.folder === f).length}</span>
            </button>
          ))}
        </div>

        <div className="folder-section-title">Smart Folders</div>
        <div className="folder-list">
          {overview.smart_folders.map((sf) => (
            <button
              key={sf.id}
              type="button"
              className={`folder-row ${filter.kind === "smart" && filter.id === sf.id ? "active" : ""}`}
              onClick={() => setFilter({ kind: "smart", id: sf.id })}
            >
              <span><Sparkles size={13} /> {sf.name}</span>
            </button>
          ))}
        </div>

        {allTags.length > 0 ? (
          <>
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", paddingRight: 4 }}>
              <div className="folder-section-title">Tags</div>
              {allTags.length > 8 ? (
                <button
                  type="button"
                  onClick={() => setShowAllTags((v) => !v)}
                  style={{
                    background: "transparent",
                    border: 0,
                    fontSize: 11,
                    color: "var(--ink-muted)",
                    cursor: "pointer",
                    marginTop: 8,
                  }}
                >
                  {showAllTags ? "Less" : `+${allTags.length - 8}`}
                </button>
              ) : null}
            </div>
            <div style={{ display: "flex", gap: 4, flexWrap: "wrap", padding: "0 4px" }}>
              {visibleTags.map(([tag]) => (
                <button
                  key={tag}
                  type="button"
                  className={`chip clickable ${filter.kind === "tag" && filter.tag === tag ? "pousse" : ""}`}
                  onClick={() =>
                    setFilter(filter.kind === "tag" && filter.tag === tag ? { kind: "all" } : { kind: "tag", tag })
                  }
                >
                  <Hash size={10} />
                  {tag}
                </button>
              ))}
            </div>
          </>
        ) : null}
      </aside>

      {/* Pane 2: Notes List */}
      <aside className="panel-card apple-pane-list" aria-label="Notes list">
        <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
          <input
            type="search"
            className="input"
            style={{ height: 30 }}
            placeholder="Filter notes…"
            value={listQuery}
            onChange={(e) => setListQuery(e.target.value)}
          />
          <button type="button" className="btn pousse sm" onClick={startNew} data-testid="lb-new-note-btn">
            <Plus size={13} /> New
          </button>
        </div>

        <div style={{ overflowY: "auto", display: "flex", flexDirection: "column", gap: 6, flex: 1 }}>
          {pinnedNotes.length > 0 ? (
            <>
              <div className="folder-section-title" style={{ marginTop: 2, paddingLeft: 2 }}>Pinned</div>
              {pinnedNotes.map((n) => (
                <NoteListCard
                  key={n.id}
                  note={n}
                  selected={!isNew && rawActive?.id === n.id}
                  onSelect={() => {
                    setIsNew(false);
                    onSelectNote(n.id);
                  }}
                />
              ))}
            </>
          ) : null}

          {regularNotes.length > 0 ? (
            <>
              {pinnedNotes.length > 0 ? (
                <div className="folder-section-title" style={{ paddingLeft: 2 }}>Notes</div>
              ) : null}
              {regularNotes.map((n) => (
                <NoteListCard
                  key={n.id}
                  note={n}
                  selected={!isNew && rawActive?.id === n.id}
                  onSelect={() => {
                    setIsNew(false);
                    onSelectNote(n.id);
                  }}
                />
              ))}
            </>
          ) : null}

          {filteredNotes.length === 0 ? (
            <div className="empty-state" style={{ padding: 20 }}>
              <FileText size={20} />
              <p>No notes match this filter.</p>
            </div>
          ) : null}
        </div>
      </aside>

      {/* Pane 3: Writing Studio (Edit | Split | Preview) */}
      <section
        className="panel-card apple-pane-editor"
        aria-label="Apple Notes editor"
        onDragOver={(e) => {
          e.preventDefault();
          setDraggingFile(true);
        }}
        onDragLeave={() => setDraggingFile(false)}
        onDrop={(e) => void handleDrop(e)}
        style={{
          borderColor: draggingFile ? "var(--pousse-border)" : undefined,
        }}
      >
        {isLockedView && rawActive ? (
          <div className="empty-state">
            <Lock size={28} />
            <h3>{rawActive.title}</h3>
            <p>
              Encrypted on disk with AES-256-GCM + PBKDF2-HMAC-SHA256. Excluded from FTS5,
              vectors, MCP responses, and Enterprise pushes.
            </p>
            <button
              type="button"
              className="btn primary"
              onClick={() => setLockModalMode("unlock")}
              data-testid="lb-unlock-note-btn"
            >
              <Unlock size={14} /> Unlock with Passphrase
            </button>
          </div>
        ) : (
          <>
            {/* Header Row */}
            <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap" }}>
              <input
                type="text"
                className="input"
                style={{
                  flex: "1 1 160px",
                  fontFamily: "var(--font-display)",
                  fontWeight: 600,
                  fontSize: 16,
                  height: 36,
                  minWidth: 160,
                }}
                placeholder="Note title…"
                readOnly={reading}
                value={title}
                onChange={(e) => edit({ title: e.target.value })}
                onKeyDown={(e) => {
                  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") {
                    e.preventDefault();
                    void save();
                  }
                }}
              />
              {reading ? null : (
                <>
                  <button
                    type="button"
                    className="btn primary sm"
                    disabled={saving || !title.trim()}
                    onClick={() => void save()}
                  >
                    <Save size={13} /> {saving ? "Saving…" : "Save"}
                  </button>
                  <button
                    type="button"
                    className="btn pousse sm"
                    disabled={!title.trim() || !body.trim()}
                    onClick={() => {
                      if (!enterprise?.connected) {
                        say("Sign in to Enterprise Brain first");
                        return;
                      }
                      setPushOpen(true);
                    }}
                    data-testid="lb-notes-push-enterprise-btn"
                  >
                    <CloudUpload size={13} /> Push
                  </button>
                </>
              )}
              {isSpeechSupported() && (title.trim() || body.trim()) ? (
                <button
                  type="button"
                  className={`btn sm ${speaking ? "pousse" : "ghost"}`}
                  onClick={() => {
                    if (speaking) {
                      stopSpeaking();
                      setSpeaking(false);
                      return;
                    }
                    const ok = speakText(`${title}. ${body}`, {
                      onEnd: () => setSpeaking(false),
                      onError: (msg) => {
                        setSpeaking(false);
                        say(msg);
                      },
                    });
                    if (ok) setSpeaking(true);
                  }}
                  title={speaking ? "Stop speaking" : "Read note aloud locally"}
                  aria-label={speaking ? "Stop reading note" : "Read note aloud"}
                  data-testid="lb-speak-note-btn"
                >
                  {speaking ? <Square size={11} /> : <Volume2 size={13} />}
                  {speaking ? "Stop" : "Speak"}
                </button>
              ) : null}
              {isNew || unsaved ? (
                <button type="button" className="btn ghost sm" onClick={discard}>
                  Discard
                </button>
              ) : null}
              {!isNew && rawActive ? (
                <>
                  <button
                    type="button"
                    className={`btn sm icon-only ${rawActive.pinned ? "pousse" : "ghost"}`}
                    onClick={() => void togglePin()}
                    title={rawActive.pinned ? "Unpin note" : "Pin note"}
                    aria-label={rawActive.pinned ? "Unpin note" : "Pin note"}
                  >
                    <Pin size={13} />
                  </button>
                  <button
                    type="button"
                    className="btn sm ghost icon-only"
                    onClick={() => {
                      if (reading) lockAgain();
                      else if (unsaved) say("Save or discard your changes first");
                      else setLockModalMode("lock");
                    }}
                    title={reading ? "Lock note again" : "Lock note with AES-256-GCM"}
                    aria-label="Lock note"
                    data-testid="lb-lock-note-btn"
                  >
                    <Lock size={13} />
                  </button>
                  <button
                    type="button"
                    className={`btn sm ${armedDelete ? "danger" : "ghost icon-only"}`}
                    onClick={() => void remove()}
                    title="Delete note"
                    aria-label="Delete note"
                  >
                    <Trash2 size={13} /> {armedDelete ? "Confirm" : ""}
                  </button>
                </>
              ) : null}
            </div>

            {conflict === draftKey && unsaved ? (
              <div className="item-row" role="alert" style={{ gap: 8, flexWrap: "wrap", flexShrink: 0 }}>
                <span style={{ flex: 1 }}>This note changed after you started writing. Your words are still here.</span>
                <button type="button" className="btn sm pousse" disabled={saving} onClick={() => void save(active?.version)}>
                  Save mine over it
                </button>
                <button type="button" className="btn sm ghost" onClick={discard}>
                  Discard mine
                </button>
              </div>
            ) : null}

            {/* Single-Row Formatting & View Mode Toolbar */}
            <div className="apple-toolbar">
              <div className="apple-toolbar-group" hidden={reading}>
                <button type="button" className="btn ghost sm icon-only" onClick={() => appendSnippet("## Section\n")} title="Insert Heading" aria-label="Insert Heading">
                  <Heading2 size={14} />
                </button>
                <button type="button" className="btn ghost sm icon-only" onClick={() => appendSnippet("- [ ] ")} title="Insert Checklist Item" aria-label="Insert Checklist">
                  <CheckSquare size={14} />
                </button>
                <button
                  type="button"
                  className="btn ghost sm icon-only"
                  onClick={() => appendSnippet("| Column A | Column B |\n| --- | --- |\n| Value 1 | Value 2 |\n")}
                  title="Insert Table"
                  aria-label="Insert Table"
                >
                  <Table size={14} />
                </button>
                <button type="button" className="btn ghost sm icon-only" onClick={() => appendSnippet("**bold text**")} title="Bold" aria-label="Bold">
                  <Bold size={14} />
                </button>
                <button type="button" className="btn ghost sm icon-only" onClick={() => appendSnippet("```\ncode\n```\n")} title="Code block" aria-label="Code block">
                  <Code size={14} />
                </button>
                {!isNew && active ? (
                  <label className="btn ghost sm icon-only" style={{ cursor: "pointer" }} title="Attach file or drop anywhere" aria-label="Attach file">
                    <Paperclip size={14} />
                    <input type="file" onChange={handleAttachFile} hidden />
                  </label>
                ) : null}
              </div>

              <div className="apple-toolbar-group">
                <div className="seg-tabs" role="tablist" aria-label="Editor view mode">
                  <button
                    type="button"
                    role="tab"
                    aria-selected={viewMode === "edit"}
                    className={`seg-tab ${viewMode === "edit" ? "active" : ""}`}
                    onClick={() => setViewMode("edit")}
                  >
                    <PenLine size={12} /> Edit
                  </button>
                  <button
                    type="button"
                    role="tab"
                    aria-selected={viewMode === "split"}
                    className={`seg-tab ${viewMode === "split" ? "active" : ""}`}
                    onClick={() => setViewMode("split")}
                  >
                    <Columns2 size={12} /> Split
                  </button>
                  <button
                    type="button"
                    role="tab"
                    aria-selected={viewMode === "preview"}
                    className={`seg-tab ${viewMode === "preview" ? "active" : ""}`}
                    onClick={() => setViewMode(viewMode === "preview" ? "edit" : "preview")}
                    data-testid="lb-notes-preview-toggle"
                  >
                    <Eye size={12} /> Preview
                  </button>
                </div>
                <button
                  type="button"
                  className={`btn sm ${showMentions ? "pousse" : "ghost"}`}
                  onClick={() => setShowMentions((v) => !v)}
                >
                  <Link2 size={13} /> Links ({(mentions?.backlinks.length ?? 0) + (mentions?.unlinked.length ?? 0)})
                </button>
              </div>
            </div>

            {/* Labeled Metadata Strip */}
            <div className="fields" style={{ flexShrink: 0 }}>
              <label className="field">
                <span className="field-label">Folder</span>
                <select
                  className="select"
                  style={{ height: 30, fontSize: 12.5 }}
                  aria-label="Folder"
                  value={folder}
                  disabled={reading}
                  onChange={(e) => edit({ folder: e.target.value })}
                >
                  {overview.folders.map((f) => (
                    <option key={f} value={f}>{f}</option>
                  ))}
                  {!overview.folders.includes(folder) && <option value={folder}>{folder}</option>}
                </select>
              </label>
              <label className="field">
                <span className="field-label">Department</span>
                <input
                  type="text"
                  className="input"
                  style={{ height: 30, fontSize: 12.5 }}
                  placeholder="Optional department"
                  value={department}
                  readOnly={reading}
                  onChange={(e) => edit({ department: e.target.value })}
                />
              </label>
              <label className="field">
                <span className="field-label">Tags</span>
                <input
                  type="text"
                  className="input"
                  style={{ height: 30, fontSize: 12.5 }}
                  placeholder="Comma separated tags"
                  value={tagsText}
                  readOnly={reading}
                  onChange={(e) => edit({ tagsText: e.target.value })}
                />
              </label>
            </div>

            {/* Attachments & Inline Image Previews */}
            {!isNew && active && active.attachments.length > 0 ? (
              <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center", flexShrink: 0 }}>
                {active.attachments.map((att) =>
                  att.mime.startsWith("image/") ? (
                    <button
                      key={att.id}
                      type="button"
                      onClick={() => setViewing({ note: active.id, attachment: att })}
                      style={{
                        display: "inline-flex",
                        alignItems: "center",
                        gap: 6,
                        padding: 4,
                        borderRadius: 8,
                        border: "1px solid var(--border)",
                        background: "var(--surface-2)",
                        cursor: "pointer",
                        color: "var(--ink)",
                        fontSize: 11.5,
                      }}
                    >
                      <img
                        src={client.attachmentUrl(active.id, att.id)}
                        alt=""
                        style={{ width: 32, height: 32, objectFit: "cover", borderRadius: 5 }}
                      />
                      <span>{att.name}</span>
                    </button>
                  ) : (
                    <a
                      key={att.id}
                      href={client.attachmentUrl(active.id, att.id)}
                      download={att.name}
                      className="chip clickable"
                      style={{ textDecoration: "none" }}
                    >
                      <Paperclip size={11} /> {att.name} ({Math.max(1, Math.round(att.size_bytes / 1024))} KB)
                    </a>
                  ),
                )}
              </div>
            ) : null}

            {/* Editor / Split / Rich Preview Surface */}
            <div className={`apple-editor-body${viewMode === "split" ? " split" : ""}`}>
              {viewMode !== "preview" ? (
                <textarea
                  className="note-sheet-textarea"
                  value={body}
                  readOnly={reading}
                  onChange={(e) => edit({ body: e.target.value })}
                  onKeyDown={(e) => {
                    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") {
                      e.preventDefault();
                      void save();
                    }
                  }}
                  placeholder="Write Markdown, [[wikilinks]], or - [ ] checklists…"
                />
              ) : null}

              {viewMode !== "edit" ? (
                <div className="apple-preview-pane" data-testid="lb-notes-interactive-preview">
                  <RichMarkdownPreview
                    body={body}
                    allNotes={overview.notes}
                    onToggleCheckbox={(idx) => void toggleChecklistLine(idx)}
                    onJumpNote={(nid) => {
                      setIsNew(false);
                      onSelectNote(nid);
                    }}
                  />
                </div>
              ) : null}
            </div>

            {/* Collapsible Backlinks & Unlinked Mentions Drawer */}
            {showMentions && mentions ? (
              <div className="item-row" style={{ flexDirection: "column", gap: 8, flexShrink: 0, maxHeight: 160, overflowY: "auto" }}>
                <span style={{ fontSize: 12, fontWeight: 600 }}>
                  Backlinks ({mentions.backlinks.length}) · Unlinked mentions ({mentions.unlinked.length})
                </span>
                {mentions.backlinks.map((b) => (
                  <button
                    key={b.note_id}
                    type="button"
                    className="btn ghost sm ellipsis-btn"
                    onClick={() => {
                      setIsNew(false);
                      onSelectNote(b.note_id);
                    }}
                  >
                    [[{b.title}]]: {b.excerpt.slice(0, 72)}
                  </button>
                ))}
                {mentions.unlinked.map((u) => (
                  <div key={u.source_note_id} style={{ display: "flex", justifyContent: "space-between", width: "100%", gap: 8, alignItems: "center" }}>
                    <span style={{ fontSize: 12 }}>
                      <strong>{u.source_title}</strong>: {u.excerpt}
                    </span>
                    <button type="button" className="btn pousse sm" onClick={() => void linkOne(u.source_note_id, u.source_title)}>
                      Link
                    </button>
                  </div>
                ))}
              </div>
            ) : null}

            {/* Quiet Document Telemetry Bar */}
            <div className="note-status-bar">
              <span>
                {wordCount} words · {readMins} min read{active && !isNew ? ` · ${active.path}` : ""}
              </span>
              <span>
                {reading ? (
                  "Locked note, open to read"
                ) : (
                  <>
                    {isNew ? "Unsaved draft" : unsaved ? "Unsaved changes" : active ? `Updated ${formatShortDate(active.updated)}` : ""} ·{" "}
                    <span className="kbd">⌘S</span> save
                  </>
                )}
              </span>
            </div>
          </>
        )}
      </section>

      {/* Lock / Unlock AES-256-GCM Passphrase Dialog */}
      {lockModalMode ? (
        <Modal
          label={lockModalMode === "lock" ? "Lock note" : "Unlock note"}
          onClose={closeLock}
        >
          <h3 className="panel-title">
            {lockModalMode === "lock" ? "Lock Note (AES-256-GCM)" : "Unlock Encrypted Note"}
          </h3>
          <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
            {lockModalMode === "lock"
              ? "Encrypts note content on disk using PBKDF2-HMAC-SHA256 + AES-256-GCM and excludes it from FTS5, vectors, MCP, and Enterprise."
              : "Enter your passphrase to decrypt this note locally."}
          </p>
          <input
            type="password"
            className="input"
            placeholder="Passphrase (min 4 characters)"
            value={passphrase}
            onChange={(e) => setPassphrase(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && void submitLock()}
            autoFocus
          />
          {lockModalMode === "unlock" ? (
            <label style={{ display: "flex", gap: 6, fontSize: 12 }}>
              <input
                type="checkbox"
                checked={persistUnlock}
                onChange={(e) => setPersistUnlock(e.target.checked)}
              />
              <span>Remove lock permanently on disk</span>
            </label>
          ) : null}
          <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
            <button type="button" className="btn ghost sm" onClick={closeLock}>
              Cancel
            </button>
            <button
              type="button"
              className="btn primary sm"
              disabled={passphrase.length < 4}
              onClick={() => void submitLock()}
            >
              {lockModalMode === "lock" ? "Encrypt & Lock" : "Unlock"}
            </button>
          </div>
        </Modal>
      ) : null}

      {viewing && viewing.note === active?.id ? (
        <Modal label={viewing.attachment.name} width={720} onClose={() => setViewing(null)}>
          <h3 className="panel-title">{viewing.attachment.name}</h3>
          <img
            src={client.attachmentUrl(viewing.note, viewing.attachment.id)}
            alt={viewing.attachment.name}
            style={{ maxWidth: "100%", maxHeight: "65vh", objectFit: "contain" }}
          />
          <div style={{ display: "flex", justifyContent: "flex-end" }}>
            <button type="button" className="btn ghost sm" onClick={() => setViewing(null)}>
              Close
            </button>
          </div>
        </Modal>
      ) : null}

      {pushOpen && enterprise?.connected ? (
        <EnterprisePushModal
          noteId={isNew ? undefined : active?.id}
          noteTitle={title}
          noteBody={body}
          enterprise={enterprise}
          onClose={() => setPushOpen(false)}
          onPushed={onRefresh}
          say={say}
        />
      ) : null}
    </div>
  );
}

function NoteListCard({
  note,
  selected,
  onSelect,
}: {
  note: NoteItem;
  selected: boolean;
  onSelect: () => void;
}) {
  const preview = note.locked
    ? "Encrypted with AES-256-GCM"
    : stripMarkdownPreview(note.body, note.title);
  return (
    <button
      type="button"
      onClick={onSelect}
      className={`note-list-card ${selected ? "selected" : ""}`}
    >
      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 6 }}>
        <span className="note-list-title">{note.title}</span>
        <span style={{ display: "inline-flex", gap: 4, color: "var(--ink-muted)", flexShrink: 0 }}>
          {note.pinned ? <Pin size={11} /> : null}
          {note.locked ? <Lock size={11} /> : null}
          {note.attachments.length > 0 ? <Paperclip size={11} /> : null}
        </span>
      </div>
      <div className="note-list-excerpt">{preview}</div>
      <div className="note-list-meta">
        <span>{formatShortDate(note.updated)}</span>
        <span>·</span>
        <span>{note.folder}</span>
        {note.department ? (
          <>
            <span>·</span>
            <span>{note.department}</span>
          </>
        ) : null}
        {note.source_app ? (
          <>
            <span>·</span>
            <span>{note.source_app.replace(/_/g, " ")}</span>
          </>
        ) : null}
      </div>
    </button>
  );
}
