import {
  Bold,
  CheckSquare,
  CloudUpload,
  Code,
  Eye,
  FileText,
  Folder,
  FolderPlus,
  Hash,
  Heading2,
  Link2,
  Lock,
  Paperclip,
  Pin,
  Plus,
  Save,
  Sparkles,
  Table,
  Trash2,
  Unlock,
} from "lucide-react";
import { type ChangeEvent, useEffect, useMemo, useState } from "react";
import {
  client,
  type EnterpriseStatus,
  type NoteItem,
  type NoteMentionsView,
  type VaultOverview,
} from "../api/client";
import { EnterprisePushModal } from "./EnterprisePushModal";

interface NotesStudioProps {
  overview: VaultOverview;
  selectedNoteId: string | null;
  onSelectNote: (id: string | null) => void;
  onRefresh: () => void;
  say: (msg: string) => void;
}

type FilterMode =
  | { kind: "all" }
  | { kind: "pinned" }
  | { kind: "locked" }
  | { kind: "folder"; name: string }
  | { kind: "smart"; id: string }
  | { kind: "tag"; tag: string };

export function NotesStudio({
  overview,
  selectedNoteId,
  onSelectNote,
  onRefresh,
  say,
}: NotesStudioProps) {
  const [filter, setFilter] = useState<FilterMode>({ kind: "all" });
  const [listQuery, setListQuery] = useState("");
  const [newFolderName, setNewFolderName] = useState("");
  const [creatingFolder, setCreatingFolder] = useState(false);

  const [title, setTitle] = useState("");
  const [folder, setFolder] = useState("Notes");
  const [category, setCategory] = useState("note");
  const [department, setDepartment] = useState("");
  const [tagsText, setTagsText] = useState("");
  const [body, setBody] = useState("");
  const [isNew, setIsNew] = useState(false);
  const [previewMode, setPreviewMode] = useState(false);
  const [saving, setSaving] = useState(false);
  const [mentions, setMentions] = useState<NoteMentionsView | null>(null);
  const [showMentions, setShowMentions] = useState(false);
  const [armedDelete, setArmedDelete] = useState(false);

  // AES-256-GCM Locked Notes state
  const [lockModalMode, setLockModalMode] = useState<"lock" | "unlock" | null>(null);
  const [passphrase, setPassphrase] = useState("");
  const [persistUnlock, setPersistUnlock] = useState(false);
  const [unlockedCache, setUnlockedCache] = useState<Record<string, NoteItem>>({});

  // Enterprise push modal state
  const [enterprise, setEnterprise] = useState<EnterpriseStatus | null>(null);
  const [pushOpen, setPushOpen] = useState(false);

  useEffect(() => {
    void client
      .enterpriseStatus()
      .then(setEnterprise)
      .catch(() => setEnterprise(null));
  }, []);

  const allTags = useMemo(() => {
    const counts = new Map<string, number>();
    for (const n of overview.notes) {
      for (const t of n.tags) {
        counts.set(t, (counts.get(t) ?? 0) + 1);
      }
    }
    return [...counts.entries()].sort((a, b) => b[1] - a[1]).slice(0, 18);
  }, [overview.notes]);

  const filteredNotes = useMemo(() => {
    const q = listQuery.trim().toLowerCase();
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
  }, [overview.notes, overview.smart_folders, filter, listQuery]);

  const rawActive =
    overview.notes.find((n) => n.id === selectedNoteId) ?? filteredNotes[0] ?? overview.notes[0] ?? null;
  const active = rawActive && unlockedCache[rawActive.id] ? unlockedCache[rawActive.id] : rawActive;
  const isLockedView = Boolean(rawActive?.locked && !unlockedCache[rawActive.id]);

  useEffect(() => {
    if (isNew || !active) return;
    setTitle(active.title);
    setFolder(active.folder || "Notes");
    setCategory(active.category);
    setDepartment(active.department ?? "");
    setTagsText(active.tags.join(", "));
    setBody(active.body);
    setArmedDelete(false);
    if (!isLockedView) {
      void client
        .noteMentions(active.id)
        .then(setMentions)
        .catch(() => setMentions(null));
    } else {
      setMentions(null);
    }
  }, [active?.id, active?.updated, isNew, isLockedView]);

  const startNew = () => {
    setIsNew(true);
    setPreviewMode(false);
    setTitle("");
    setFolder(filter.kind === "folder" ? filter.name : "Notes");
    setCategory("note");
    setDepartment("");
    setTagsText("");
    setBody("# New Note\n\n- [ ] First checklist item\n");
    setMentions(null);
  };

  const save = async () => {
    if (!title.trim() || saving) return;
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
      });
      setIsNew(false);
      onSelectNote(res.note.id);
      say(`Saved "${res.note.title}" in ${res.note.folder}.`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not save note.");
    } finally {
      setSaving(false);
    }
  };

  const createFolder = async () => {
    const clean = newFolderName.trim();
    if (!clean) return;
    try {
      await client.createFolder(clean);
      setNewFolderName("");
      setCreatingFolder(false);
      setFilter({ kind: "folder", name: clean });
      say(`Created folder "${clean}".`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not create folder.");
    }
  };

  const togglePin = async () => {
    if (!active || isNew) return;
    try {
      const res = await client.pinNote(active.id, !active.pinned);
      say(res.note.pinned ? `Pinned "${res.note.title}".` : `Unpinned "${res.note.title}".`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not toggle pin.");
    }
  };

  const submitLock = async () => {
    if (!rawActive || !passphrase) return;
    try {
      if (lockModalMode === "lock") {
        await client.lockNote(rawActive.id, passphrase);
        setUnlockedCache((prev) => {
          const copy = { ...prev };
          delete copy[rawActive.id];
          return copy;
        });
        say(`Encrypted "${rawActive.title}" with AES-256-GCM.`);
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
        say(`Unlocked "${res.note.title}".`);
      }
      setLockModalMode(null);
      setPassphrase("");
      setPersistUnlock(false);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Passphrase rejected.");
    }
  };

  const toggleChecklistLine = async (idx: number) => {
    if (!active || isNew || isLockedView) return;
    try {
      const res = await client.toggleCheckbox(active.id, idx);
      setBody(res.note.body);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not toggle checklist item.");
    }
  };

  const handleAttachFile = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file || !active || isNew) return;
    try {
      const buf = new Uint8Array(await file.arrayBuffer());
      let bin = "";
      for (const b of buf) bin += String.fromCharCode(b);
      const b64 = btoa(bin);
      const res = await client.addAttachment(active.id, file.name, file.type || "application/octet-stream", b64);
      say(`Attached "${res.attachment.name}" (${res.attachment.size_bytes} bytes).`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Attachment upload failed.");
    } finally {
      e.target.value = "";
    }
  };

  const appendSnippet = (snippet: string) => {
    setPreviewMode(false);
    setBody((prev) => (prev.endsWith("\n") || !prev ? `${prev}${snippet}` : `${prev}\n${snippet}`));
  };

  const remove = async () => {
    if (!active || isNew) return;
    if (!armedDelete) {
      setArmedDelete(true);
      return;
    }
    try {
      await client.deleteNote(active.id);
      setArmedDelete(false);
      onSelectNote(null);
      say(`Deleted "${active.title}".`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not delete note.");
    }
  };

  const linkOne = async (sourceId: string, sourceTitle: string) => {
    if (!active) return;
    try {
      const res = await client.linkMention(active.id, sourceId);
      say(`Linked "${res.matched_text}" in ${sourceTitle} to [[${active.title}]].`);
      onRefresh();
      const refreshed = await client.noteMentions(active.id);
      setMentions(refreshed);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not link mention.");
    }
  };

  const pinnedNotes = filteredNotes.filter((n) => n.pinned);
  const regularNotes = filteredNotes.filter((n) => !n.pinned);

  let checkboxCounter = 0;

  return (
    <div className="apple-notes-3pane" data-testid="lb-notes-studio">
      {/* Pane 1: Apple Notes Folders, Smart Folders & Tags */}
      <aside className="panel-card apple-pane-folders" aria-label="Folders and Smart Folders">
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
          <strong style={{ fontSize: 12, textTransform: "uppercase", letterSpacing: "0.06em", color: "var(--ink-muted)" }}>
            Library
          </strong>
          <button
            type="button"
            className="btn ghost sm"
            onClick={() => setCreatingFolder((v) => !v)}
            title="New Folder"
          >
            <FolderPlus size={13} />
          </button>
        </div>

        {creatingFolder ? (
          <div style={{ display: "flex", gap: 6 }}>
            <input
              type="text"
              className="input"
              placeholder="Folder name..."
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
            <div className="folder-section-title">Tags</div>
            <div style={{ display: "flex", gap: 5, flexWrap: "wrap" }}>
              {allTags.map(([tag]) => (
                <button
                  key={tag}
                  type="button"
                  className={`chip ${filter.kind === "tag" && filter.tag === tag ? "pousse" : ""}`}
                  style={{ cursor: "pointer" }}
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

      {/* Pane 2: Apple Notes List (Pinned + Regular) */}
      <aside className="panel-card apple-pane-list" aria-label="Notes list">
        <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
          <input
            type="search"
            className="input"
            placeholder="Filter notes..."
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
              <div className="folder-section-title" style={{ marginTop: 2 }}>Pinned</div>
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
              {pinnedNotes.length > 0 ? <div className="folder-section-title">Notes</div> : null}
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
            <p style={{ fontSize: 12.5, color: "var(--ink-muted)", textAlign: "center", padding: 16 }}>
              No notes in this view yet.
            </p>
          ) : null}
        </div>
      </aside>

      {/* Pane 3: Apple Notes Rich Editor & Formatting Studio */}
      <section className="panel-card apple-pane-editor" aria-label="Apple Notes editor">
        {isLockedView && rawActive ? (
          <div style={{ margin: "auto", textAlign: "center", maxWidth: 360, display: "flex", flexDirection: "column", gap: 12, alignItems: "center" }}>
            <Lock size={34} />
            <h2 style={{ margin: 0, fontFamily: "var(--font-display)" }}>{rawActive.title}</h2>
            <p style={{ margin: 0, fontSize: 13, color: "var(--ink-muted)" }}>
              This note is encrypted on disk with AES-256-GCM and excluded from search and Enterprise pushes.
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
            {/* Top Action Row */}
            <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
              <input
                type="text"
                className="input"
                style={{ flex: 1, fontWeight: 700, fontSize: 15.5, minWidth: 180 }}
                placeholder="Note title..."
                value={title}
                onChange={(e) => setTitle(e.target.value)}
              />
              <button
                type="button"
                className="btn primary sm"
                disabled={saving || !title.trim()}
                onClick={() => void save()}
              >
                <Save size={13} /> {saving ? "Saving..." : "Save"}
              </button>
              <button
                type="button"
                className="btn pousse sm"
                disabled={!title.trim() || !body.trim()}
                onClick={() => {
                  if (!enterprise?.connected) {
                    say("Sign in to Rain Enterprise from Enterprise Gateway first.");
                    return;
                  }
                  setPushOpen(true);
                }}
                data-testid="lb-notes-push-enterprise-btn"
              >
                <CloudUpload size={13} /> Push
              </button>
              {!isNew && rawActive ? (
                <>
                  <button
                    type="button"
                    className={`btn sm ${rawActive.pinned ? "pousse" : "ghost"}`}
                    onClick={() => void togglePin()}
                    title={rawActive.pinned ? "Unpin note" : "Pin note to top"}
                  >
                    <Pin size={13} />
                  </button>
                  <button
                    type="button"
                    className="btn sm ghost"
                    onClick={() => setLockModalMode("lock")}
                    title="Lock note with AES-256-GCM encryption"
                    data-testid="lb-lock-note-btn"
                  >
                    <Lock size={13} />
                  </button>
                  <button
                    type="button"
                    className={`btn sm ${armedDelete ? "danger" : "ghost"}`}
                    onClick={() => void remove()}
                    title="Delete note"
                  >
                    <Trash2 size={13} /> {armedDelete ? "Confirm?" : ""}
                  </button>
                </>
              ) : null}
            </div>

            {/* Apple Notes Formatting Toolbar */}
            <div className="apple-toolbar">
              <button type="button" className="btn ghost sm" onClick={() => appendSnippet("## Section\n")} title="Insert Heading">
                <Heading2 size={13} />
              </button>
              <button type="button" className="btn ghost sm" onClick={() => appendSnippet("- [ ] ")} title="Insert Checklist Item">
                <CheckSquare size={13} /> Checklist
              </button>
              <button
                type="button"
                className="btn ghost sm"
                onClick={() => appendSnippet("| Column A | Column B |\n| --- | --- |\n| Value 1 | Value 2 |\n")}
                title="Insert Table"
              >
                <Table size={13} /> Table
              </button>
              <button type="button" className="btn ghost sm" onClick={() => appendSnippet("**bold text**")} title="Bold">
                <Bold size={13} />
              </button>
              <button type="button" className="btn ghost sm" onClick={() => appendSnippet("```\ncode\n```\n")} title="Code block">
                <Code size={13} />
              </button>
              {!isNew && active ? (
                <label className="btn ghost sm" style={{ cursor: "pointer" }} title="Attach File">
                  <Paperclip size={13} /> Attach
                  <input type="file" onChange={handleAttachFile} hidden />
                </label>
              ) : null}
              <div style={{ marginLeft: "auto", display: "flex", gap: 6 }}>
                <button
                  type="button"
                  className={`btn sm ${previewMode ? "pousse" : "ghost"}`}
                  onClick={() => setPreviewMode((v) => !v)}
                  data-testid="lb-notes-preview-toggle"
                >
                  <Eye size={13} /> {previewMode ? "Edit" : "Interactive View"}
                </button>
                <button
                  type="button"
                  className={`btn sm ${showMentions ? "pousse" : "ghost"}`}
                  onClick={() => setShowMentions((v) => !v)}
                >
                  <Link2 size={13} /> Links ({(mentions?.backlinks.length ?? 0) + (mentions?.unlinked.length ?? 0)})
                </button>
              </div>
            </div>

            {/* Metadata strip */}
            <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr 1.2fr", gap: 8 }}>
              <select
                className="select"
                aria-label="Folder"
                value={folder}
                onChange={(e) => setFolder(e.target.value)}
              >
                {overview.folders.map((f) => (
                  <option key={f} value={f}>{f}</option>
                ))}
                {!overview.folders.includes(folder) && <option value={folder}>{folder}</option>}
              </select>
              <input
                type="text"
                className="input"
                placeholder="Department"
                value={department}
                onChange={(e) => setDepartment(e.target.value)}
              />
              <input
                type="text"
                className="input"
                placeholder="Tags (comma separated)"
                value={tagsText}
                onChange={(e) => setTagsText(e.target.value)}
              />
            </div>

            {/* Attachments Strip */}
            {!isNew && active && active.attachments.length > 0 ? (
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                {active.attachments.map((att) => (
                  <span key={att.id} className="chip">
                    <Paperclip size={11} /> {att.name} ({Math.max(1, Math.round(att.size_bytes / 1024))} KB)
                  </span>
                ))}
              </div>
            ) : null}

            {/* Interactive Checklist Preview OR Raw Markdown Editor */}
            {previewMode ? (
              <div className="apple-preview-pane" data-testid="lb-notes-interactive-preview">
                {body.split("\n").map((line, i) => {
                  const trimmed = line.trim();
                  if (trimmed.startsWith("- [ ] ") || trimmed.startsWith("- [x] ") || trimmed.startsWith("- [X] ")) {
                    const checked = !trimmed.startsWith("- [ ] ");
                    const label = trimmed.slice(6);
                    const thisIdx = checkboxCounter++;
                    return (
                      <label key={i} className="apple-checklist-row">
                        <input
                          type="checkbox"
                          checked={checked}
                          onChange={() => void toggleChecklistLine(thisIdx)}
                        />
                        <span style={{ textDecoration: checked ? "line-through" : "none", opacity: checked ? 0.6 : 1 }}>
                          {label}
                        </span>
                      </label>
                    );
                  }
                  if (trimmed.startsWith("# ")) return <h2 key={i} style={{ margin: "10px 0 6px" }}>{trimmed.slice(2)}</h2>;
                  if (trimmed.startsWith("## ")) return <h3 key={i} style={{ margin: "10px 0 4px" }}>{trimmed.slice(3)}</h3>;
                  if (!trimmed) return <div key={i} style={{ height: 8 }} />;
                  return <p key={i} style={{ margin: "4px 0" }}>{line}</p>;
                })}
              </div>
            ) : (
              <textarea
                className="textarea"
                style={{
                  flex: 1,
                  minHeight: 360,
                  fontFamily: "var(--font-mono)",
                  fontSize: 13,
                  lineHeight: 1.65,
                }}
                value={body}
                onChange={(e) => setBody(e.target.value)}
              />
            )}

            {/* Collapsible Backlinks & Unlinked Mentions Drawer */}
            {showMentions && mentions ? (
              <div className="item-row" style={{ flexDirection: "column", gap: 8 }}>
                <strong style={{ fontSize: 12.5 }}>
                  Backlinks ({mentions.backlinks.length}) · Unlinked Mentions ({mentions.unlinked.length})
                </strong>
                {mentions.backlinks.map((b) => (
                  <button
                    key={b.note_id}
                    type="button"
                    className="btn ghost sm"
                    style={{ justifyContent: "flex-start" }}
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
                      <b>{u.source_title}</b>: {u.excerpt}
                    </span>
                    <button type="button" className="btn pousse sm" onClick={() => void linkOne(u.source_note_id, u.source_title)}>
                      Link
                    </button>
                  </div>
                ))}
              </div>
            ) : null}
          </>
        )}
      </section>

      {/* Lock / Unlock AES-256-GCM Passphrase Dialog */}
      {lockModalMode ? (
        <div
          role="dialog"
          aria-modal="true"
          style={{
            position: "fixed",
            inset: 0,
            background: "rgba(22, 35, 42, 0.55)",
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            zIndex: 110,
          }}
        >
          <div className="panel-card" style={{ width: 380 }}>
            <h3 style={{ margin: 0, fontFamily: "var(--font-display)" }}>
              {lockModalMode === "lock" ? "Lock Note (AES-256-GCM)" : "Unlock Encrypted Note"}
            </h3>
            <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
              {lockModalMode === "lock"
                ? "Encrypts note content on disk using PBKDF2-HMAC-SHA256 + AES-256-GCM and removes it from search."
                : "Enter your passphrase to decrypt this note locally."}
            </p>
            <input
              type="password"
              className="input"
              placeholder="Passphrase (min 4 chars)..."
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
              <button type="button" className="btn ghost sm" onClick={() => setLockModalMode(null)}>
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
          </div>
        </div>
      ) : null}

      {pushOpen && enterprise?.connected ? (
        <EnterprisePushModal
          noteId={isNew ? undefined : active?.id}
          noteTitle={title.trim()}
          noteBody={body}
          enterprise={enterprise}
          onClose={() => setPushOpen(false)}
          onPushed={() => {
            void client
              .enterpriseStatus()
              .then(setEnterprise)
              .catch(() => {});
          }}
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
    ? "Encrypted note"
    : note.body
        .split("\n")
        .find((l) => l.trim() && !l.trim().startsWith("#"))
        ?.trim()
        .slice(0, 70) ?? "";

  return (
    <button
      type="button"
      className="item-row"
      style={{
        width: "100%",
        textAlign: "left",
        cursor: "pointer",
        flexDirection: "column",
        gap: 4,
        borderColor: selected ? "var(--averse)" : undefined,
        background: selected ? "var(--surface)" : undefined,
      }}
      onClick={onSelect}
    >
      <div style={{ display: "flex", justifyContent: "space-between", width: "100%", gap: 6, alignItems: "center" }}>
        <strong style={{ fontSize: 13, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
          {note.locked ? "🔒 " : ""}
          {note.title}
        </strong>
        {note.source_app ? <span className="chip">{note.source_app}</span> : null}
      </div>
      {preview ? (
        <div style={{ fontSize: 11.5, color: "var(--ink-muted)", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", width: "100%" }}>
          {preview}
        </div>
      ) : null}
      <div style={{ fontSize: 10.5, color: "var(--ink-muted)", fontFamily: "var(--font-mono)" }}>
        {note.folder} · {note.word_count}w{note.department ? ` · ${note.department}` : ""}
      </div>
    </button>
  );
}
