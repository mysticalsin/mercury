import { useCallback, useReducer, useSyncExternalStore } from "react";

const kept = new Map<string, string>();
const watchers = new Set<() => void>();
/** The vault folder on screen. What is typed belongs to it. */
let folder = "";

export const openFolder = (path: string) => void (folder = path);
export const openedFolder = () => folder;

const slot = (key: string, at: string) => `${at}\n${key}`;

/** What is typed for a meeting also stays after a reload, with the chosen language and speech model. */
const lasting = (key: string) => key.startsWith("meeting.");
const STORED = "mercury.kept/";

export function keptText(key: string, at = folder) {
  const now = kept.get(slot(key, at));
  if (now !== undefined || !lasting(key)) return now ?? "";
  try {
    return localStorage.getItem(STORED + slot(key, at)) ?? "";
  } catch {
    return "";
  }
}

export function keep(key: string, value: string, at = folder) {
  kept.set(slot(key, at), value);
  if (lasting(key))
    try {
      if (value) localStorage.setItem(STORED + slot(key, at), value);
      else localStorage.removeItem(STORED + slot(key, at));
    } catch {
      // A full or closed store: the text still stays while the window is open.
    }
  watchers.forEach((tell) => tell());
}

/** Throws away what was typed under `prefix` for anything that is no longer among `ids`. */
export function dropGone(prefix: string, ids: string[]) {
  const start = slot(prefix, folder);
  const there = new Set(ids.map((id) => start + id));
  try {
    const slots = [...kept.keys(), ...Object.keys(localStorage).map((key) => key.slice(STORED.length))];
    for (const one of slots) {
      if (!one.startsWith(start) || there.has(one)) continue;
      kept.delete(one);
      localStorage.removeItem(STORED + one);
    }
  } catch {
    // Without a store there is nothing to throw away.
  }
}

const watch = (tell: () => void) => {
  watchers.add(tell);
  return () => void watchers.delete(tell);
};

/** Text the person has not sent yet. It stays while they visit other pages of this window. */
export function useKept(key: string) {
  // An answer that comes late still writes to the folder the question was typed in.
  const at = folder;
  const text = useSyncExternalStore(watch, () => keptText(key, at));
  // React starts watching a moment after the page is drawn. Text typed before that is drawn from here.
  const [, draw] = useReducer((n: number) => n + 1, 0);
  // Written at once, so that an answer clears its question even after the person left the page.
  const setText = useCallback(
    (next: string | ((now: string) => string)) => {
      keep(key, typeof next === "function" ? next(keptText(key, at)) : next, at);
      draw();
    },
    [key, at],
  );
  return [text, setText] as const;
}
