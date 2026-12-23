import { useCallback, useReducer, useSyncExternalStore } from "react";

const kept = new Map<string, string>();
const watchers = new Set<() => void>();

export const keptText = (key: string) => kept.get(key) ?? "";

export function keep(key: string, value: string) {
  kept.set(key, value);
  watchers.forEach((tell) => tell());
}

const watch = (tell: () => void) => {
  watchers.add(tell);
  return () => void watchers.delete(tell);
};

/** Text the person has not sent yet. It stays while they visit other pages of this window. */
export function useKept(key: string) {
  const text = useSyncExternalStore(watch, () => keptText(key));
  // React starts watching a moment after the page is drawn. Text typed before that is drawn from here.
  const [, draw] = useReducer((n: number) => n + 1, 0);
  // Written at once, so that an answer clears its question even after the person left the page.
  const setText = useCallback(
    (next: string | ((now: string) => string)) => {
      keep(key, typeof next === "function" ? next(keptText(key)) : next);
      draw();
    },
    [key],
  );
  return [text, setText] as const;
}
