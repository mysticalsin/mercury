import { useCallback, useState } from "react";

const STORAGE_PREFIX = "mercury:kept:";
const kept = new Map<string, string>();

function readDraft(key: string): string {
  const mem = kept.get(key);
  if (mem !== undefined) return mem;
  try {
    const stored = window.sessionStorage.getItem(STORAGE_PREFIX + key);
    if (stored !== null) {
      kept.set(key, stored);
      return stored;
    }
  } catch {
    // Ignore storage quota or sandbox restrictions.
  }
  return "";
}

function writeDraft(key: string, value: string): void {
  kept.set(key, value);
  try {
    if (value) {
      window.sessionStorage.setItem(STORAGE_PREFIX + key, value);
    } else {
      window.sessionStorage.removeItem(STORAGE_PREFIX + key);
    }
  } catch {
    // Ignore storage quota or sandbox restrictions.
  }
}

/** Text the person has not sent yet. Persists across navigation and reloads in this tab. */
export function useKept(key: string) {
  const [text, show] = useState(() => readDraft(key));
  // Written at once, so that an answer clears its question even after the person left the page.
  const setText = useCallback(
    (next: string | ((now: string) => string)) => {
      const value = typeof next === "string" ? next : next(readDraft(key));
      writeDraft(key, value);
      show(value);
    },
    [key],
  );
  return [text, setText] as const;
}
