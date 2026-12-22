import { useCallback, useState } from "react";

const kept = new Map<string, string>();

/** Text the person has not sent yet. It stays while they visit other pages of this window. */
export function useKept(key: string) {
  const [text, show] = useState(() => kept.get(key) ?? "");
  // Written at once, so that an answer clears its question even after the person left the page.
  const setText = useCallback(
    (next: string | ((now: string) => string)) => {
      const value = typeof next === "string" ? next : next(kept.get(key) ?? "");
      kept.set(key, value);
      show(value);
    },
    [key],
  );
  return [text, setText] as const;
}
