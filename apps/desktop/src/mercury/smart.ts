import type { NoteItem, SmartFolder } from "./api/client";

const DAY = 86_400_000;

/** Whether a note belongs to a saved search. Everything that is filled in has to match. */
export function matches(folder: SmartFolder, note: NoteItem, now = Date.now()): boolean {
  const age = now - Date.parse(note.updated);
  const words = folder.text?.trim().toLowerCase();
  return !(
    (folder.pinnedOnly && !note.pinned) ||
    (folder.hasChecklist && !/- \[[ xX]\] /.test(note.body)) ||
    (folder.sourceApp === "mac-synced" && !note.source_app) ||
    (folder.tags.length > 0 && !folder.tags.some((tag) => note.tags.includes(tag))) ||
    (folder.folder && note.folder !== folder.folder && !note.folder.startsWith(`${folder.folder}/`)) ||
    // The text of a locked note is not searched.
    (words && !note.title.toLowerCase().includes(words) && (note.locked || !note.body.toLowerCase().includes(words))) ||
    (folder.withinDays != null && !(age <= folder.withinDays * DAY)) ||
    (folder.olderDays != null && !(age > folder.olderDays * DAY))
  );
}
