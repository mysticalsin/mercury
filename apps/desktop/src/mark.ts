// The passage a citation stands on, carried from the citation to the page that opens it.

let waiting: { id: string; passage: string } | null = null;

export const markNext = (id: string, passage: string) => {
  waiting = passage ? { id, passage } : null;
};

/** The passage to mark in this source. It is handed out once. */
export function takeMark(id: string): string {
  if (waiting?.id !== id) return "";
  const { passage } = waiting;
  waiting = null;
  return passage;
}

/** Where the passage stands in the text as it is now, or its first line if the rest has changed. */
export function locate(text: string, passage: string): [number, number] | null {
  for (const words of [passage.replace(/…$/, ""), passage.split("\n")[0].replace(/…$/, "")]) {
    const at = words ? text.indexOf(words) : -1;
    if (at >= 0) return [at, at + words.length];
  }
  return null;
}
