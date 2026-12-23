import type { NoteItem, SmartFolder } from "./api/client";

const DAY = 86_400_000;

/** The apps the connectors on this Mac copy from. Web links and online accounts name a source too. */
const ON_THIS_MAC = ["apple_notes", "imessage", "apple_reminders", "things3", "obsidian", "whatsapp", "apple_podcasts", "local_folders"];

/**
 * The note a link in a note of `folder` leads to, by the same rule as the vault: the one with that
 * id, else one with that title, else one that had it. Of several, one in the same folder, then the oldest.
 */
export function linked(notes: NoteItem[], link: string, folder: string): NoteItem | undefined {
  const name = link.split("#")[0].trim().toLowerCase();
  const names = [(n: NoteItem) => [n.id], (n: NoteItem) => [n.title], (n: NoteItem) => n.aliases];
  for (const of of names) {
    const found = notes.filter((n) => of(n).some((other) => other.toLowerCase() === name));
    const order = (n: NoteItem) => `${n.folder === folder ? 0 : 1}\n${n.created}\n${n.path}`;
    if (found.length) return found.sort((a, b) => (order(a) < order(b) ? -1 : 1))[0];
  }
}

/** Whether a note belongs to a saved search. Everything that is filled in has to match. */
export function matches(folder: SmartFolder, note: NoteItem, now = Date.now()): boolean {
  const age = now - Date.parse(note.updated);
  const words = folder.text?.trim().toLowerCase();
  return !(
    (folder.pinnedOnly && !note.pinned) ||
    (folder.hasChecklist && !/- \[[ xX]\] /.test(note.body)) ||
    (folder.sourceApp === "mac-synced" && !ON_THIS_MAC.includes(note.source_app ?? "")) ||
    (folder.tags.length > 0 && !folder.tags.some((tag) => note.tags.includes(tag))) ||
    (folder.folder && note.folder !== folder.folder && !note.folder.startsWith(`${folder.folder}/`)) ||
    // The text of a locked note is not searched.
    (words && !note.title.toLowerCase().includes(words) && (note.locked || !note.body.toLowerCase().includes(words))) ||
    (folder.withinDays != null && !(age <= folder.withinDays * DAY)) ||
    (folder.olderDays != null && !(age > folder.olderDays * DAY))
  );
}
