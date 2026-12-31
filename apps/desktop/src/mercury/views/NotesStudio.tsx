import {
  Bold,
  CheckSquare,
  CloudUpload,
  Code,
  Columns2,
  Eye,
  EyeOff,
  FileText,
  Folder,
  FolderPlus,
  Hash,
  Heading2,
  History,
  LayoutTemplate,
  Link2,
  Lock,
  Paperclip,
  PenLine,
  Pin,
  Plus,
  Save,
  Sparkles,
  Table,
  Trash2,
  Unlock,
  X,
} from "lucide-react";
import { type ChangeEvent, type DragEvent, Fragment, useEffect, useMemo, useReducer, useRef, useState } from "react";
import {
  ApiError,
  client,
  type EnterpriseStatus,
  type NoteAttachment,
  type NoteItem,
  type NoteMentionsView,
  type VaultOverview,
  type Renamed,
} from "../api/client";
import { tabKeys } from "../tabs";
import { Modal } from "../components/Modal";
import { CHECKBOX, NoteText } from "../components/NoteText";
import { closedBy, FolderAccess, NoteAccess } from "../components/AgentsAccess";
import { FolderActions } from "../components/FolderActions";
import { SmartFolderModal } from "../components/SmartFolderModal";
import { TemplatesModal } from "../components/TemplatesModal";
import { TrashModal } from "../components/TrashModal";
import { VersionsModal } from "../components/VersionsModal";
import { locate, markNext, takeMark } from "../../mark";
import { linked, matches, type InText } from "../smart";
import { preview as previewText } from "../words";
import { EnterprisePushModal } from "./EnterprisePushModal";
import { ReadAloud } from "./ReadAloud";
import { hasDepartmentServer } from "../department";
import { SendToCompany } from "../components/SendToCompany";

interface NotesStudioProps {
  overview: VaultOverview;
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
  version?: number;
}

const NEW = "";

/** What a new title did to the links that led to the note. */
function renamedWords({ links, locked, failed }: Renamed): string {
  const rewritten = `. ${links} ${links === 1 ? "link" : "links"} rewritten`;
  const closed = locked.length ? `. Not looked into, because they are locked: ${locked.join(", ")}. Links in them still work` : "";
  const stuck = failed.length ? `. Could not be changed: ${failed.join(", ")}. Links in them still work` : "";
  return rewritten + closed + stuck;
}
/** The largest file a note takes: what the server accepts once it is written as text. */
const MOST_ATTACHED = 11 * 1024 * 1024;
const TOO_LARGE = "This file is larger than 11 MB, so it was not attached.";
const BLANK: Draft = { title: "", folder: "Notes", category: "note", department: "", tagsText: "", body: "" };
const PREFIX = "mercury.noteDraft/";
const storedAs = (folder: string, id: string) => PREFIX + JSON.stringify([folder, id]);
function unstore(folder: string, id: string) {
  try {
    localStorage.removeItem(storedAs(folder, id));
  } catch {}
}

/** Unsaved text of one vault folder, by note. It is also written down, so a reload or a quit keeps it. */
class Drafts extends Map<string, Draft> {
  readonly folder: string;
  constructor(folder: string) {
    super();
    this.folder = folder;
    try {
      for (const key of Object.keys(localStorage)) {
        if (!key.startsWith(PREFIX)) continue;
        const [from, id] = JSON.parse(key.slice(PREFIX.length));
        if (from === folder) super.set(id, JSON.parse(localStorage.getItem(key)!));
      }
    } catch {}
  }
  set(id: string, draft: Draft) {
    try {
      localStorage.setItem(storedAs(this.folder, id), JSON.stringify(draft));
    } catch {
      // An older copy would be misleading after a restart.
      unstore(this.folder, id);
    }
    return super.set(id, draft);
  }
  delete(id: string) {
    unstore(this.folder, id);
    return super.delete(id);
  }
}

const folders = new Map<string, Drafts>();
const draftsIn = (folder: string) => folders.get(folder) ?? folders.set(folder, new Drafts(folder)).get(folder)!;

const saved = (note: NoteItem): Draft => ({
  title: note.title,
  folder: note.folder || "Notes",
  category: note.category,
  department: note.department ?? "",
  tagsText: note.tags.join(", "),
  body: note.body,
  version: note.version,
});

function formatShortDate(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso.slice(0, 10);
  return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

/** A change the person made here must not make their own unsaved words look outdated. */
const carry = (drafts: Map<string, Draft>, before: NoteItem, after: NoteItem) => {
  const draft = drafts.get(before.id);
  if (!draft || draft.version !== before.version) return;
  // Setting it writes it down, which must not happen to the text of a locked note.
  if (after.locked) draft.version = after.version;
  else drafts.set(before.id, { ...draft, version: after.version });
};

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

export function NotesStudio({
  overview,
  selectedNoteId,
  onSelectNote,
  onRefresh,
  say,
}: NotesStudioProps) {
  const drafts = draftsIn(overview.workspace_path);
  // Unsaved text of an opened locked note. Like its passphrase, it goes when this page is left.
  const held = useRef(new Map<string, Draft>()).current;
  // The text of a locked note is never left written down, also when it was locked elsewhere.
  useEffect(() => {
    for (const n of overview.notes) if (n.locked) unstore(overview.workspace_path, n.id);
  }, [overview.notes, overview.workspace_path]);
  const [filter, setFilter] = useState<FilterMode>({ kind: "all" });
  const [listQuery, setListQuery] = useState("");
  const [newFolderName, setNewFolderName] = useState("");
  const [creatingFolder, setCreatingFolder] = useState(false);
  const [showAllTags, setShowAllTags] = useState(false);
  // On a phone the library is folded away until it is asked for.
  const [libraryOpen, setLibraryOpen] = useState(false);

  const [blank, setBlank] = useState(BLANK);
  const [isNew, setIsNew] = useState(() => !selectedNoteId && drafts.has(NEW));
  const [viewMode, setViewMode] = useState<ViewMode>("edit");
  const [saving, setSaving] = useState(false);
  const [viewing, setViewing] = useState<{ note: string; attachment: NoteAttachment } | null>(null);
  const [conflict, setConflict] = useState<string | null>(null);
  // null until the question is asked, then false once it is turned down, which takes the keyboard back.
  const [askOver, setAskOver] = useState<boolean | null>(null);
  const [draggingFile, setDraggingFile] = useState(false);
  const [mentions, setMentions] = useState<NoteMentionsView | null>(null);
  const [showMentions, setShowMentions] = useState(false);
  const [armedDelete, setArmedDelete] = useState(false);
  const [armedFolder, setArmedFolder] = useState<string | null>(null);
  const armedButton = useRef<HTMLButtonElement | null>(null);
  // A press anywhere else or Escape calls the removal off. A blur would not: WebKit never focused the button.
  useEffect(() => {
    if (!armedFolder) return;
    const off = (event: Event) => {
      if (event instanceof KeyboardEvent ? event.key === "Escape" : !armedButton.current?.contains(event.target as Node))
        setArmedFolder(null);
    };
    document.addEventListener("pointerdown", off);
    document.addEventListener("keydown", off);
    return () => {
      document.removeEventListener("pointerdown", off);
      document.removeEventListener("keydown", off);
    };
  }, [armedFolder]);
  // The note whose typed text the person is about to discard, and the button that asked.
  const [askDiscard, setAskDiscard] = useState<string | null>(null);
  const discarder = useRef<HTMLElement | null>(null);

  // Locked notes
  const [lockModalMode, setLockModalMode] = useState<"lock" | "unlock" | null>(null);
  const [passphrase, setPassphrase] = useState("");
  const [lockProblem, setLockProblem] = useState("");
  const [repeated, setRepeated] = useState("");
  const [persistUnlock, setPersistUnlock] = useState(false);
  // Offered only after the person was told which files cannot be opened.
  const [giveUp, setGiveUp] = useState("");
  // Notes opened with their passphrase, which is kept to save them locked. Both go when this page is left.
  const [unlockedCache, setUnlockedCache] = useState<Record<string, { note: NoteItem; passphrase: string }>>({});
  const [panel, setPanel] = useState<"trash" | "templates" | "versions" | "smart" | null>(null);

  const [closedFolders, setClosedFolders] = useState<string[]>([]);
  useEffect(() => {
    void client
      .closedFolders()
      .then((found) => setClosedFolders(found.folders ?? []))
      .catch(() => {});
  }, [overview.folders]);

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
    return [...counts.entries()].sort((a, b) => b[1] - a[1]);
  }, [overview.notes]);

  // In a very large folder only the beginnings of the texts are here, so the vault searches them.
  const short = useMemo(() => overview.notes.some((n) => n.partial), [overview.notes]);
  const smart = filter.kind === "smart" ? overview.smart_folders.find((s) => s.id === filter.id) : undefined;
  const [inQuery, setInQuery] = useState(() => new Set<string>());
  const [inSmart, setInSmart] = useState<InText>(() => ({ words: new Set(), checklist: new Set() }));
  useEffect(() => {
    const q = listQuery.trim();
    if (!short || !q) return;
    let here = true;
    void client.matchingNotes(q).then(({ ids }) => here && setInQuery(new Set(ids)));
    return () => {
      here = false;
    };
  }, [short, listQuery, overview.notes]);
  useEffect(() => {
    if (!short || !smart) return;
    let here = true;
    const words = smart.text?.trim() ?? "";
    void Promise.all([client.matchingNotes(words), client.matchingNotes("", true)]).then(([found, boxed]) => {
      if (here) setInSmart({ words: new Set(found.ids), checklist: new Set(boxed.ids) });
    });
    return () => {
      here = false;
    };
  }, [short, smart?.id, smart?.text, overview.notes]);

  const filteredNotes = useMemo(() => {
    const q = listQuery.trim().toLowerCase();
    return overview.notes.filter((n) => {
      if (filter.kind === "pinned" && !n.pinned) return false;
      if (filter.kind === "locked" && !n.locked) return false;
      if (filter.kind === "folder" && n.folder !== filter.name) return false;
      if (filter.kind === "tag" && !n.tags.includes(filter.tag)) return false;
      if (filter.kind === "smart") {
        const sf = overview.smart_folders.find((s) => s.id === filter.id);
        if (sf && !matches(sf, n, Date.now(), inSmart)) return false;
      }
      if (q) {
        return (
          n.title.toLowerCase().includes(q) ||
          n.folder.toLowerCase().includes(q) ||
          n.tags.some((t) => t.toLowerCase().includes(q)) ||
          (!n.locked && (n.partial ? inQuery.has(n.id) : n.body.toLowerCase().includes(q)))
        );
      }
      return true;
    });
  }, [overview.notes, overview.smart_folders, filter, listQuery, inQuery, inSmart]);

  // The list is sorted by its newest change. A note that is open stays open when another one moves up.
  const onScreen = useRef<string | null>(null);
  const rawActive =
    overview.notes.find((n) => n.id === selectedNoteId) ??
    filteredNotes.find((n) => n.id === onScreen.current) ??
    filteredNotes[0] ??
    overview.notes[0] ??
    null;
  onScreen.current = rawActive?.id ?? null;
  const opened = rawActive ? unlockedCache[rawActive.id] : undefined;
  // A note of which only the beginning is here is read whole before it is shown or changed.
  const cut = rawActive?.partial && !rawActive.locked ? rawActive : null;
  const [whole, setWhole] = useState<{ asked: NoteItem["version"]; note: NoteItem } | null>(null);
  const read = cut && whole?.note.id === cut.id && whole.asked === cut.version ? whole.note : null;
  const reading = Boolean(cut && !read && !isNew);
  const active = opened?.note ?? (cut ? read : rawActive);
  useEffect(() => {
    if (!cut || read) return;
    let here = true;
    void client
      .note(cut.id)
      .then(({ note }) => here && setWhole({ asked: cut.version, note }))
      .catch((ex) => here && say(ex instanceof Error ? ex.message : "Could not read the note"));
    return () => {
      here = false;
    };
  }, [cut?.id, cut?.version, read]);
  const isLockedView = Boolean(!isNew && rawActive?.locked && !unlockedCache[rawActive.id]);

  // Opened with its passphrase but still encrypted on disk: it is saved encrypted, and the text must not leave this view.
  const sealed = Boolean(!isNew && active?.locked && !isLockedView);

  const draftKey = isNew ? NEW : (active?.id ?? NEW);
  const shown = useRef(draftKey);
  shown.current = draftKey;
  const store = sealed ? held : drafts;
  // Words typed before the note was locked elsewhere move here once it is on screen, so leaving early keeps them.
  const early = sealed ? drafts.get(draftKey) : undefined;
  if (early) {
    held.set(draftKey, early);
    drafts.delete(draftKey);
  }
  const draft = isLockedView && !isNew ? undefined : store.get(draftKey);
  const unsaved = draft !== undefined;
  const form = draft ?? (isNew || !active ? blank : saved(active));
  const { title, folder, category, department, tagsText, body } = form;
  const [, redraw] = useReducer((n: number) => n + 1, 0);
  const edit = (change: Partial<Draft>) => {
    store.set(draftKey, { ...form, ...change });
    redraw();
  };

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

  // A citation that opened this note: its passage is selected where it stands now.
  const text = useRef<HTMLTextAreaElement>(null);
  const [passage, setPassage] = useState("");
  useEffect(() => {
    const next = selectedNoteId ? takeMark(selectedNoteId) : "";
    if (!next) return;
    setPassage(next);
    setViewMode("edit");
  }, [selectedNoteId]);
  useEffect(() => {
    const box = text.current;
    if (!passage || !box || active?.id !== selectedNoteId) return;
    const at = locate(box.value, passage);
    if (at) {
      box.focus();
      box.setSelectionRange(at[0], at[1]);
      const line = box.value.slice(0, at[0]).split("\n").length - 1;
      box.scrollTop = Math.max(0, line - 2) * (Number.parseFloat(getComputedStyle(box).lineHeight) || 20);
    }
    setPassage("");
  }, [passage, body, active?.id]);

  // What else shares words with the open note, shown beside its links.
  const [related, setRelated] = useState<{ kind: string; id: string; title: string; passage: string }[]>([]);
  useEffect(() => {
    setRelated([]);
    if (!showMentions || !active || isNew || isLockedView) return;
    let here = true;
    void client
      .related(active.id)
      .then((found) => here && setRelated(found.related ?? []))
      .catch(() => {});
    return () => {
      here = false;
    };
  }, [showMentions, active?.id, active?.updated, isNew, isLockedView]);

  /** Keeps an opened locked note in step with a change the person made to its file. */
  const reopen = (id: string, note: Partial<NoteItem>) =>
    setUnlockedCache((all) => (all[id] ? { ...all, [id]: { ...all[id], note: { ...all[id].note, ...note } } } : all));
  const forget = (id: string) => setUnlockedCache(({ [id]: _, ...others }) => others);

  const startNew = (from?: string) => {
    onSelectNote(null);
    setIsNew(true);
    setViewMode("edit");
    setBlank({
      ...BLANK,
      folder: filter.kind === "folder" ? filter.name : "Notes",
      body: from ?? "",
    });
    setMentions(null);
  };

  const save = async (version = form.version) => {
    if (!title.trim() || saving) return;
    setSaving(true);
    try {
      const tags = tagsText
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean);
      let res: { note: NoteItem };
      if (sealed && opened) {
        res = await client.saveLocked(opened.note.id, {
          passphrase: opened.passphrase,
          title: title.trim(),
          body,
          tags,
          version,
        });
        reopen(rawActive!.id, res.note);
      } else {
        res = await client.upsertNote({
          id: isNew ? undefined : active?.id,
          title: title.trim(),
          body,
          folder: folder.trim() || "Notes",
          category: category.trim() || "note",
          department: department.trim() || undefined,
          tags,
          version: isNew ? undefined : version,
        });
      }
      const renamed = "renamed" in res ? (res.renamed as Renamed | null | undefined) : null;
      setConflict(null);
      // A note that is not locked is saved without keys, such as the address of a database with its
      // password. The person is told. A password behind its label stays, and an alert names the note.
      const marked = (text: string) => text.split("[REDACTED:").length;
      const removed = !sealed && marked(res.note.body) > marked(body);
      say(
        sealed
          ? "Saved. The note stays locked on this computer."
          : removed
            ? "Saved, but a password or key in the text was replaced with [REDACTED] and was not kept."
            : `Saved "${res.note.title}" in ${res.note.folder}${renamed ? renamedWords(renamed) : ""}`,
      );
      await onRefresh();
      const typed = store.get(draftKey);
      store.delete(draftKey);
      // Words typed while the note was being saved are still unsaved.
      if (typed && typed !== form) store.set(res.note.id, { ...typed, version: res.note.version });
      if (shown.current !== draftKey) return;
      setIsNew(false);
      onSelectNote(res.note.id);
    } catch (ex) {
      if (ex instanceof ApiError && ex.status === 409 && !isNew) {
        await onRefresh();
        setAskOver(null);
        setConflict(draftKey);
      }
      say(ex instanceof Error ? ex.message : "Could not save the note");
    } finally {
      setSaving(false);
    }
  };

  const discard = async () => {
    setAskDiscard(null);
    // The opened text of a locked note is a copy. When the file has moved on, it is read again.
    if (sealed && opened && (conflict === draftKey || rawActive!.version !== opened.note.version)) {
      try {
        const res = await client.unlockNote(opened.note.id, opened.passphrase);
        reopen(opened.note.id, res.note);
      } catch (ex) {
        // The old copy must not pass for the newer text, so the note is shown locked.
        forget(opened.note.id);
        say(ex instanceof Error ? ex.message : "Could not read the newer text. Unlock the note again.");
      }
    }
    store.delete(draftKey);
    setConflict(null);
    setAskOver(null);
    setIsNew(false);
    redraw();
  };

  const askToDiscard = (from: HTMLElement) => {
    const before = isNew || !active ? blank : saved(active);
    const typed = (["title", "body", "tagsText", "department"] as const).some((part) => form[part] !== before[part]);
    if (!typed) return void discard();
    discarder.current = from;
    setAskDiscard(draftKey);
  };
  const keepTyped = () => {
    setAskDiscard(null);
    discarder.current?.focus();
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
      say(ex instanceof Error ? ex.message : "Could not create the folder");
    }
  };

  const changeRecall = async (note: NoteItem, excluded: boolean) => {
    try {
      const res = await client.excludeFromRecall(note, excluded);
      carry(store, note, res.note);
      onRefresh();
    } catch (error) {
      say(error instanceof Error ? error.message : "Could not change Recall.");
    }
  };

  const togglePin = async () => {
    if (!active || isNew) return;
    try {
      const res = await client.pinNote(active.id, !active.pinned);
      carry(store, active, res.note);
      reopen(active.id, { pinned: res.note.pinned, version: res.note.version });
      say(res.note.pinned ? `Pinned "${res.note.title}"` : `Unpinned "${res.note.title}"`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not pin the note");
    }
  };

  const closeLock = () => {
    setLockModalMode(null);
    setLockProblem("");
    setPassphrase("");
    setRepeated("");
    setPersistUnlock(false);
    setGiveUp("");
  };

  // A lost passphrase loses the note, so a new one is typed twice.
  const lockDone = lockModalMode === "lock" && Boolean(rawActive?.locked);
  // A new lock asks for more than a note that was locked before may have.
  const lockReady = passphrase.length >= (lockModalMode === "lock" ? 12 : 4) && !lockDone && (lockModalMode !== "lock" || passphrase === repeated);

  const submitLock = async () => {
    if (!rawActive || !lockReady) return;
    try {
      if (lockModalMode === "lock") {
        const res = await client.lockNote(rawActive.id, passphrase);
        unstore(overview.workspace_path, rawActive.id);
        forget(rawActive.id);
        say(`Locked "${rawActive.title}"`);
        onRefresh();
        // The window stays to name the copies that are still readable.
        if (res.warning) {
          setLockProblem(res.warning);
          return;
        }
      } else if (lockModalMode === "unlock") {
        const res = await client.unlockNote(rawActive.id, passphrase, persistUnlock, giveUp);
        if (persistUnlock) {
          forget(rawActive.id);
          onRefresh();
        } else {
          setUnlockedCache((prev) => ({ ...prev, [rawActive.id]: { note: res.note, passphrase } }));
        }
        say(res.warning ?? `Unlocked "${res.note.title}"`);
      }
      closeLock();
    } catch (ex) {
      // A lock can be in place and still have left a file readable. The message says so, and the page shows what is true now.
      setLockProblem(ex instanceof Error ? ex.message : "Passphrase rejected");
      // The tick was for the files named then. Any failure asks for it again.
      setGiveUp("");
      onRefresh();
    }
  };

  const lockAgain = () => {
    if (!rawActive) return;
    if (unsaved) {
      say("Save or discard your changes first");
      return;
    }
    forget(rawActive.id);
    say(`Locked "${rawActive.title}" again`);
  };

  const toggleChecklistLine = async (idx: number) => {
    if (sealed || unsaved || isNew || !active) {
      edit({ body: toggleLine(body, idx) });
      return;
    }
    try {
      await client.toggleCheckbox(active.id, idx);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not tick the item");
    }
  };

  const uploadAttachmentFile = async (file: File) => {
    if (!active || isNew) return;
    if (file.size > MOST_ATTACHED) return say(TOO_LARGE);
    try {
      const buf = new Uint8Array(await file.arrayBuffer());
      let bin = "";
      for (const b of buf) bin += String.fromCharCode(b);
      const b64 = btoa(bin);
      const res = await client.addAttachment(active.id, file.name, file.type || "application/octet-stream", b64);
      carry(store, active, res.note);
      say(res.notice
        ? `Attached "${res.attachment.name}". ${res.notice}`
        : `Attached "${res.attachment.name}" (${Math.max(1, Math.round(res.attachment.size_bytes / 1024))} KB)`);
      onRefresh();
    } catch (ex) {
      if (ex instanceof ApiError && ex.status === 413) return say(TOO_LARGE);
      say(ex instanceof Error ? ex.message : "Could not attach the file");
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
      store.delete(active.id);
      setArmedDelete(false);
      onSelectNote(null);
      say(`Moved "${active.title}" to the trash`);
      onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not delete the note");
    }
  };

  const linkOne = async (sourceId: string, sourceTitle: string) => {
    if (!active) return;
    try {
      const res = await client.linkMention(active.id, sourceId);
      say(`Linked "${res.matched_text}" in ${sourceTitle} to ${active.title}`);
      onRefresh();
      const refreshed = await client.noteMentions(active.id);
      setMentions(refreshed);
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not add the link");
    }
  };

  const restoreVersion = async (version: string) => {
    if (!active) return;
    if (unsaved) throw new Error("Save or discard your changes first.");
    await client.restoreVersion(active.id, version, active.version);
    setPanel(null);
    say("Restored the older version");
    await onRefresh();
  };

  const removeSmartFolder = async (id: string, name: string) => {
    try {
      await client.deleteSmartFolder(id);
      if (filter.kind === "smart" && filter.id === id) setFilter({ kind: "all" });
      say(`Removed the smart folder "${name}". No note was deleted.`);
      await onRefresh();
    } catch (ex) {
      say(ex instanceof Error ? ex.message : "Could not remove the smart folder");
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
      <aside className={`panel-card apple-pane-folders${libraryOpen ? " open" : ""}`} aria-label="Folders and smart folders">
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", padding: "0 4px" }}>
          <span style={{ fontSize: 12, fontWeight: 600, color: "var(--ink-secondary)" }}>Library</span>
          <button type="button" className="btn ghost sm library-toggle" aria-expanded={libraryOpen} onClick={() => setLibraryOpen((v) => !v)}>
            {libraryOpen ? "Hide folders" : "Folders and Trash"}
          </button>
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
              aria-label="Folder name"
              autoFocus
              value={newFolderName}
              onChange={(e) => setNewFolderName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void createFolder();
                if (e.key === "Escape") setCreatingFolder(false);
              }}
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
            aria-current={filter.kind === "all" || undefined}
            onClick={() => setFilter({ kind: "all" })}
          >
            <span><FileText size={13} /> All notes</span>
            <span className="folder-count">{overview.notes.length}</span>
          </button>
          <button
            type="button"
            className={`folder-row ${filter.kind === "pinned" ? "active" : ""}`}
            aria-current={filter.kind === "pinned" || undefined}
            onClick={() => setFilter({ kind: "pinned" })}
          >
            <span><Pin size={13} /> Pinned</span>
            <span className="folder-count">{overview.notes.filter((n) => n.pinned).length}</span>
          </button>
          <button
            type="button"
            className={`folder-row ${filter.kind === "locked" ? "active" : ""}`}
            aria-current={filter.kind === "locked" || undefined}
            onClick={() => setFilter({ kind: "locked" })}
          >
            <span><Lock size={13} /> Locked</span>
            <span className="folder-count">{overview.notes.filter((n) => n.locked).length}</span>
          </button>
          <button type="button" className="folder-row" onClick={() => setPanel("trash")}>
            <span><Trash2 size={13} /> Trash</span>
          </button>
        </div>

        <div className="folder-section-title">Folders</div>
        <div className="folder-list">
          {overview.folders.map((f) => (
            <button
              key={f}
              type="button"
              className={`folder-row ${filter.kind === "folder" && filter.name === f ? "active" : ""}`}
              aria-current={(filter.kind === "folder" && filter.name === f) || undefined}
              onClick={() => setFilter({ kind: "folder", name: f })}
            >
              <span>
                <Folder size={13} /> {f}
                {closedBy(f, closedFolders) ? <EyeOff size={11} aria-label="closed to agents" /> : null}
              </span>
              <span className="folder-count">{overview.notes.filter((n) => n.folder === f).length}</span>
            </button>
          ))}
        </div>

        {filter.kind === "folder" ? (
          <FolderAccess folder={filter.name} chosen={closedFolders} onChange={setClosedFolders} say={say} />
        ) : null}
        {filter.kind === "folder" && filter.name !== "Notes" ? (
          <FolderActions
            key={filter.name}
            folder={filter.name}
            notes={overview.notes.filter((n) => n.folder === filter.name || n.folder.startsWith(`${filter.name}/`)).length}
            onDone={(name) => {
              // Unsaved text goes on into the folder under its new name, not back into the old one.
              for (const [id, draft] of drafts) {
                const rest = draft.folder.slice(filter.name.length);
                if (draft.folder.startsWith(filter.name) && (!rest || rest.startsWith("/")))
                  drafts.set(id, { ...draft, folder: name ? name + rest : "Notes" });
              }
              setFilter(name ? { kind: "folder", name } : { kind: "all" });
              void client.closedFolders().then((found) => setClosedFolders(found.folders ?? []));
              onRefresh();
            }}
            say={say}
          />
        ) : null}
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", paddingRight: 4 }}>
          <div className="folder-section-title">Smart folders</div>
          <button
            type="button"
            className="btn ghost sm icon-only"
            onClick={() => setPanel("smart")}
            title="New smart folder"
            aria-label="New smart folder"
          >
            <Plus size={14} />
          </button>
        </div>
        <div className="folder-list">
          {overview.smart_folders.map((sf) => (
            <div key={sf.id} style={{ display: "flex" }}>
              <button
                type="button"
                style={{ flex: 1 }}
                className={`folder-row ${filter.kind === "smart" && filter.id === sf.id ? "active" : ""}`}
                aria-current={(filter.kind === "smart" && filter.id === sf.id) || undefined}
                onClick={() => setFilter({ kind: "smart", id: sf.id })}
              >
                <span><Sparkles size={13} /> {sf.name}</span>
              </button>
              <button
                type="button"
                className={`btn sm ${armedFolder === sf.id ? "danger" : "ghost icon-only"}`}
                ref={armedFolder === sf.id ? armedButton : undefined}
                onClick={() => (armedFolder === sf.id ? void removeSmartFolder(sf.id, sf.name) : setArmedFolder(sf.id))}
                onBlur={() => setArmedFolder(null)}
                title="Remove this smart folder"
                aria-label={`${armedFolder === sf.id ? "Confirm removing" : "Remove"} the smart folder ${sf.name}`}
              >
                <X size={11} /> {armedFolder === sf.id ? "Confirm" : ""}
              </button>
            </div>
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
            aria-label="Filter notes"
            value={listQuery}
            onChange={(e) => setListQuery(e.target.value)}
          />
          <button type="button" className="btn pousse sm" onClick={() => startNew()} data-testid="lb-new-note-btn">
            <Plus size={13} /> New
          </button>
          <button
            type="button"
            className="btn ghost sm icon-only"
            onClick={() => setPanel("templates")}
            title="Templates"
            aria-label="Templates"
          >
            <LayoutTemplate size={13} />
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
        aria-label="Note editor"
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
        {reading ? (
          <p role="status" className="mind-note">
            Reading the note…
          </p>
        ) : isLockedView && rawActive ? (
          <div className="empty-state">
            <Lock size={28} />
            <h3>{rawActive.title}</h3>
            <p>
              This note is encrypted. AI assistants, search and connected apps can’t read it. Open it with its passphrase.
            </p>
            <button
              type="button"
              className="btn primary"
              onClick={() => setLockModalMode("unlock")}
              data-testid="lb-unlock-note-btn"
            >
              <Unlock size={14} /> Unlock with passphrase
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
                  flex: "1 1 320px",
                  fontFamily: "var(--font-display)",
                  fontWeight: 600,
                  fontSize: 16,
                  height: 36,
                  minWidth: 160,
                }}
                placeholder="Note title…"
                aria-label="Note title"
                value={title}
                onChange={(e) => edit({ title: e.target.value })}
                onKeyDown={(e) => {
                  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") {
                    e.preventDefault();
                    void save();
                  }
                }}
              />
                  <button
                    type="button"
                    className="btn primary sm"
                    disabled={saving || !title.trim()}
                    onClick={() => void save()}
                  >
                    <Save size={13} /> {saving ? "Saving…" : "Save"}
                  </button>
              {sealed ? null : (
                <SendToCompany
                  kind="note"
                  id={isNew || !active || active.locked ? null : active.id}
                  className="btn ghost sm"
                  say={say}
                  wait={() => (unsaved ? "Save your changes first" : null)}
                  old={
                    hasDepartmentServer(enterprise) ? (
                  <button
                    type="button"
                    className="btn ghost sm"
                    disabled={!title.trim() || !body.trim()}
                    onClick={() => {
                      if (!enterprise?.connected) {
                        say("Connect Enterprise Brain first");
                        return;
                      }
                      setPushOpen(true);
                    }}
                    data-testid="lb-notes-push-enterprise-btn"
                  >
                    <CloudUpload size={13} /> Send
                  </button>
                    ) : null
                  }
                />
              )}
              {isNew || unsaved ? (
                <button type="button" className="btn ghost sm" onClick={(e) => askToDiscard(e.currentTarget)}>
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
                  {!rawActive.locked && (
                    <label className="btn ghost sm">
                      <input type="checkbox" role="switch"
                        checked={rawActive.properties?.exclude_from_recall?.toLowerCase() === "true"}
                        onChange={(event) => void changeRecall(rawActive, event.target.checked)} />
                      Exclude from Recall
                    </label>
                  )}
                  {rawActive.locked || sealed ? null : <ReadAloud key={rawActive.id} say={say} text={`${title}\n${body}`} />}
                  {rawActive.locked ? null : (
                    <button
                      type="button"
                      className="btn sm ghost icon-only"
                      onClick={() => setPanel("versions")}
                      title="Older versions"
                      aria-label="Older versions"
                    >
                      <History size={13} />
                    </button>
                  )}
                  <button
                    type="button"
                    className="btn sm ghost icon-only"
                    onClick={() => {
                      if (sealed) lockAgain();
                      else if (unsaved) say("Save or discard your changes first");
                      else setLockModalMode("lock");
                    }}
                    title={sealed ? "Lock note again" : "Lock note"}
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
                    aria-label={armedDelete ? "Confirm deleting the note" : "Delete note"}
                  >
                    <Trash2 size={13} /> {armedDelete ? "Confirm" : ""}
                  </button>
                </>
              ) : null}
            </div>

            {askDiscard === draftKey && unsaved ? (
              <div
                className="item-row"
                role="alert"
                style={{ gap: 8, flexWrap: "wrap", flexShrink: 0 }}
                onKeyDown={(e) => e.key === "Escape" && keepTyped()}
              >
                <span style={{ flex: "1 1 200px" }}>Discard what you typed? It will be lost for good.</span>
                <button type="button" className="btn sm danger" onClick={() => void discard()}>
                  Yes, discard it
                </button>
                <button type="button" className="btn sm ghost" autoFocus onClick={keepTyped}>
                  Keep my note
                </button>
              </div>
            ) : conflict === draftKey && unsaved ? (
              <div className="item-row" role="alert" style={{ gap: 8, flexWrap: "wrap", flexShrink: 0 }}>
                <span style={{ flex: "1 1 200px" }}>
                  {sealed && askOver
                    ? "Locked notes keep no older versions, so the newer text will be lost for good."
                    : "This note changed after you started writing. Your words are still here."}
                </span>
                {sealed && askOver ? (
                  <Fragment key="ask">
                    <button type="button" className="btn sm danger" disabled={saving} onClick={() => void save(rawActive?.version)}>
                      Yes, save over it
                    </button>
                    <button type="button" className="btn sm ghost" autoFocus onClick={() => setAskOver(false)}>
                      Cancel
                    </button>
                  </Fragment>
                ) : (
                  <Fragment key="offer">
                    <button type="button" className="btn sm pousse" autoFocus={askOver === false} disabled={saving} onClick={() => (sealed ? setAskOver(true) : void save(active?.version))}>
                      Save mine over it
                    </button>
                    <button type="button" className="btn sm ghost" onClick={(e) => askToDiscard(e.currentTarget)}>
                      Discard mine
                    </button>
                  </Fragment>
                )}
              </div>
            ) : null}

            {/* Single-Row Formatting & View Mode Toolbar */}
            <div className="apple-toolbar">
              {viewMode === "preview" ? null : (
                <div className="apple-toolbar-group">
                  <button type="button" className="btn ghost sm icon-only" onClick={() => appendSnippet("## Section\n")} title="Insert heading" aria-label="Insert heading">
                    <Heading2 size={14} />
                  </button>
                  <button type="button" className="btn ghost sm icon-only" onClick={() => appendSnippet("- [ ] ")} title="Insert checklist item" aria-label="Insert checklist">
                    <CheckSquare size={14} />
                  </button>
                  <button
                    type="button"
                    className="btn ghost sm icon-only"
                    onClick={() => appendSnippet("| Column A | Column B |\n| --- | --- |\n| Value 1 | Value 2 |\n")}
                    title="Insert table"
                    aria-label="Insert table"
                  >
                    <Table size={14} />
                  </button>
                  <button type="button" className="btn ghost sm icon-only" onClick={() => appendSnippet("**bold text**")} title="Bold" aria-label="Bold">
                    <Bold size={14} />
                  </button>
                  <button type="button" className="btn ghost sm icon-only" onClick={() => appendSnippet("```\ncode\n```\n")} title="Code block" aria-label="Code block">
                    <Code size={14} />
                  </button>
                  {!isNew && active && !sealed ? (
                    <label className="btn ghost sm icon-only" style={{ cursor: "pointer" }} title="Attach file or drop anywhere">
                      <Paperclip size={14} />
                      <input type="file" className="file-input" aria-label="Attach file" onChange={handleAttachFile} />
                    </label>
                  ) : null}
                </div>
              )}

              <div className="apple-toolbar-group">
                <div className="seg-tabs" role="tablist" onKeyDown={tabKeys} aria-label="Editor view mode">
                  <button
                    type="button"
                    role="tab"
                    aria-selected={viewMode === "edit"}
                    tabIndex={viewMode === "edit" ? 0 : -1}
                    className={`seg-tab ${viewMode === "edit" ? "active" : ""}`}
                    onClick={() => setViewMode("edit")}
                  >
                    <PenLine size={12} /> Edit
                  </button>
                  <button
                    type="button"
                    role="tab"
                    aria-selected={viewMode === "split"}
                    tabIndex={viewMode === "split" ? 0 : -1}
                    className={`seg-tab ${viewMode === "split" ? "active" : ""}`}
                    onClick={() => setViewMode("split")}
                  >
                    <Columns2 size={12} /> Split
                  </button>
                  <button
                    type="button"
                    role="tab"
                    aria-selected={viewMode === "preview"}
                    tabIndex={viewMode === "preview" ? 0 : -1}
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
                  aria-pressed={showMentions}
                  onClick={() => setShowMentions((v) => !v)}
                >
                  <Link2 size={13} /> Links ({(mentions?.backlinks.length ?? 0) + (mentions?.unlinked.length ?? 0)})
                </button>
              </div>
            </div>

            {!isNew && active && !isLockedView ? <NoteAccess id={active.id} changed={active.folder} say={say} /> : null}
            <details className="note-props">
              <summary>
                {[
                  folder,
                  department,
                  tagsText,
                  !isNew && !isLockedView && active?.properties && Object.keys(active.properties).length > 0
                    ? `${Object.keys(active.properties).length} ${Object.keys(active.properties).length === 1 ? "property" : "properties"}`
                    : "",
                ]
                  .filter((part) => part.trim())
                  .join(" · ") || "Folder and tags"}
              </summary>
              <div className="fields">
                <label className="field">
                  <span className="field-label">Folder</span>
                  <select
                    className="select"
                    style={{ height: 30, fontSize: 12.5 }}
                    aria-label="Folder"
                    value={folder}
                    disabled={sealed}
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
                    readOnly={sealed}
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
                    onChange={(e) => edit({ tagsText: e.target.value })}
                  />
                </label>
              </div>
              {!isNew && !isLockedView && active?.properties && Object.keys(active.properties).length > 0 ? (
                <div
                  data-testid="note-frontmatter-properties"
                  style={{ display: "flex", flexWrap: "wrap", gap: 6, marginTop: 8, paddingTop: 8, borderTop: "1px solid var(--border-subtle)" }}
                >
                  {Object.entries(active.properties).map(([propKey, propVal]) => (
                    <span key={propKey} className="chip" style={{ fontSize: 11.5 }}>
                      <strong>{propKey}:</strong>&nbsp;{propVal}
                    </span>
                  ))}
                </div>
              ) : null}
            </details>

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
                  ref={text}
                  className="note-sheet-textarea"
                  value={body}
                  onChange={(e) => edit({ body: e.target.value })}
                  onKeyDown={(e) => {
                    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") {
                      e.preventDefault();
                      void save();
                    }
                  }}
                  placeholder="Write here. [[Note title]] links to a note, - [ ] starts a checklist."
                  aria-label="Note text"
                />
              ) : null}

              {viewMode !== "edit" ? (
                <div className="apple-preview-pane" data-testid="lb-notes-interactive-preview">
                  <NoteText
                    body={body}
                    open={(name) => {
                      const target = linked(overview.notes, name, folder);
                      return (
                        target && {
                          title: target.title,
                          go: () => {
                            setIsNew(false);
                            onSelectNote(target.id);
                          },
                        }
                      );
                    }}
                    picture={(name) => {
                      if (isNew || !active) return undefined;
                      const own = active.attachments.find((a) => a.name === name);
                      return own ? client.attachmentUrl(active.id, own.id) : client.pictureUrl(active.id, name);
                    }}
                    tick={(index) => void toggleChecklistLine(index)}
                  />
                </div>
              ) : null}
            </div>

            {/* Collapsible Backlinks & Unlinked Mentions Drawer */}
            {showMentions && mentions ? (
              <div className="item-row" style={{ flexDirection: "column", gap: 8, flexShrink: 0, maxHeight: 160, overflowY: "auto" }}>
                <span style={{ fontSize: 12, fontWeight: 600 }}>
                  Linked from ({mentions.backlinks.length}) · Mentions without a link ({mentions.unlinked.length})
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
                    {b.title}: {b.excerpt.slice(0, 72)}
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
                {related.length > 0 ? <span style={{ fontSize: 12, fontWeight: 600 }}>Related ({related.length})</span> : null}
                {related.map((r) =>
                  r.kind === "note" ? (
                    <button
                      key={r.id}
                      type="button"
                      className="btn ghost sm ellipsis-btn"
                      onClick={() => {
                        markNext(r.id, r.passage);
                        setIsNew(false);
                        onSelectNote(r.id);
                      }}
                    >
                      {r.title}: {r.passage.slice(0, 72)}
                    </button>
                  ) : (
                    <span key={r.id} style={{ fontSize: 12 }}>
                      <strong>{r.title}</strong>: {r.passage.slice(0, 72)}
                    </span>
                  ),
                )}
              </div>
            ) : null}

            {/* Quiet Document Telemetry Bar */}
            <div className="note-status-bar">
              <span>
                {wordCount} words · {readMins} min read{active && !isNew ? ` · ${active.path}` : ""}
              </span>
              <span>
                {sealed && !unsaved ? (
                  "Locked note, open. Saving keeps it locked."
                ) : (
                  <>
                    {isNew ? "Unsaved draft" : unsaved ? (sealed ? "Unsaved changes are lost if you leave this page" : "Unsaved changes") : active ? `Updated ${formatShortDate(active.updated)}` : ""} ·{" "}
                    <span className="kbd">⌘S</span> save
                  </>
                )}
              </span>
            </div>
          </>
        )}
      </section>

      {panel === "trash" ? <TrashModal onClose={() => setPanel(null)} onRefresh={onRefresh} say={say} /> : null}
      {panel === "smart" ? (
        <SmartFolderModal
          folders={overview.folders}
          onClose={() => setPanel(null)}
          onMade={(made) => {
            setPanel(null);
            setFilter({ kind: "smart", id: made.id });
            say(`Made the smart folder "${made.name}"`);
            void onRefresh();
          }}
        />
      ) : null}
      {panel === "templates" ? (
        <TemplatesModal
          note={!isNew && rawActive && !rawActive.locked && !unsaved ? rawActive : null}
          typed={drafts.has(NEW)}
          onKeep={() => {
            setPanel(null);
            startNew();
          }}
          onClose={() => setPanel(null)}
          onUse={(text) => {
            setPanel(null);
            drafts.delete(NEW);
            startNew(text);
          }}
          say={say}
        />
      ) : null}
      {panel === "versions" && active ? (
        <VersionsModal note={active.id} onClose={() => setPanel(null)} onRestore={restoreVersion} />
      ) : null}

      {/* Lock or unlock with a passphrase */}
      {lockModalMode ? (
        <Modal
          label={lockModalMode === "lock" ? "Lock note" : "Unlock note"}
          onClose={closeLock}
        >
          <h3 className="panel-title">
            {lockModalMode === "lock" ? "Lock this note" : "Unlock this note"}
          </h3>
          <p style={{ margin: 0, fontSize: 12.5, color: "var(--ink-muted)" }}>
            {lockModalMode === "lock"
              ? "The note is encrypted on this computer. Agents, search and connected apps can no longer read it. Older versions of it are removed. Nobody can recover a lost passphrase, so keep it somewhere safe. Older backups and copies made elsewhere can still hold what was readable before. The folder, department, category and author stay readable, and so can conversations or runs on this computer that were not found."
              : "Enter the passphrase of this note."}
          </p>
          {lockProblem ? (
            <p role="alert" style={{ margin: 0, fontSize: 12.5 }}>
              {lockProblem}
            </p>
          ) : null}
          <input
            type="password"
            className="input"
            placeholder={lockModalMode === "lock" ? "Passphrase (min 12 characters)" : "Passphrase"}
            value={passphrase}
            onChange={(e) => setPassphrase(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && void submitLock()}
            autoFocus
          />
          {lockModalMode === "lock" ? (
            <>
              <input
                type="password"
                className="input"
                placeholder="Type it again"
                value={repeated}
                onChange={(e) => setRepeated(e.target.value)}
                onKeyDown={(e) => e.key === "Enter" && void submitLock()}
              />
              <p role="status" style={{ margin: 0, minHeight: 18, fontSize: 12.5, color: "var(--ink-muted)" }}>
                {repeated && !passphrase.startsWith(repeated) ? "The two passphrases are different." : ""}
              </p>
            </>
          ) : null}
          {lockModalMode === "unlock" && persistUnlock && lockProblem.includes("could not be opened") ? (
            <label style={{ display: "flex", gap: 6, fontSize: 12 }}>
              <input type="checkbox" checked={giveUp !== ""} onChange={(e) => setGiveUp(e.target.checked ? lockProblem : "")} />
              <span>Remove the lock anyway, and give up these files</span>
            </label>
          ) : null}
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
              {lockDone ? "Close" : "Cancel"}
            </button>
            <button
              type="button"
              className="btn primary sm"
              disabled={!lockReady}
              onClick={() => void submitLock()}
            >
              {lockModalMode === "lock" ? "Lock note" : "Unlock"}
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
    ? "Encrypted"
    : previewText(note.body, note.title).slice(0, 140) || "Empty note";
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
