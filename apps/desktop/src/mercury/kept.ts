import { useCallback, useReducer, useSyncExternalStore } from "react";

const kept = new Map<string, string>();
const watchers = new Set<() => void>();
/** The vault folder on screen. What is typed belongs to it. */
let folder = "";

export const openFolder = (path: string) => void (folder = path);
export const openedFolder = () => folder;

const slot = (key: string, at: string) => `${at}\n${key}`;

export const keptText = (key: string, at = folder) => kept.get(slot(key, at)) ?? "";

export function keep(key: string, value: string, at = folder) {
  kept.set(slot(key, at), value);
  watchers.forEach((tell) => tell());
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
