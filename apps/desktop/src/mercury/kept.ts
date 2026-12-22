import { useEffect, useState } from "react";

const kept = new Map<string, string>();

/** Text the person has not sent yet. It stays while they visit other pages of this window. */
export function useKept(key: string) {
  const [text, setText] = useState(() => kept.get(key) ?? "");
  useEffect(() => {
    kept.set(key, text);
  }, [key, text]);
  return [text, setText] as const;
}
