// The blocks of a Markdown text: one grammar for Mercury's pages and for notes. Every block keeps
// its own source, so a page that is opened and saved without a change stays the same byte for byte.

export const FENCE = /^ {0,3}(`{3,}|~{3,})/;
const HEADING = /^ {0,3}#{1,6}(?=[ \t]|$)/;
const DIVIDER = /^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/;
export const MARKER = /^([ \t]*)([-*+•]|\d{1,9}[.)])([ \t]+)(\[[ xX]\][ \t]+)?/;
const QUOTE = /^ {0,3}>/;
const PICTURE = /^!\[[^\]]*\]\([^)\s]*\)[ \t]*$/;
const RULE = /^[ \t]*\|?[ \t]*:?-+:?[ \t]*(\|[ \t]*:?-+:?[ \t]*)*\|?[ \t]*$/;
const SHOW = /^#!(slides|play)[ \t]*$/;
const blank = (line: string) => /^[ \t]*$/.test(line);

export type Kind = "code" | "heading" | "divider" | "table" | "list" | "quote" | "picture" | "mode" | "text";
export interface Block {
  src: string;
  /** The line ends and empty lines behind it. */
  gap: string;
}
export interface Doc {
  lead: string;
  blocks: Block[];
}

export function kind(src: string): Kind {
  const [first = "", second = ""] = src.split(/\r\n|\n|\r/);
  if (FENCE.test(first)) return "code";
  if (HEADING.test(first)) return "heading";
  if (DIVIDER.test(first)) return "divider";
  if (first.includes("|") && second.includes("|") && RULE.test(second)) return "table";
  if (MARKER.test(first)) return "list";
  if (QUOTE.test(first)) return "quote";
  if (PICTURE.test(first)) return "picture";
  if (SHOW.test(first)) return "mode";
  return "text";
}

export function split(text: string): Doc {
  const lines = (text.match(/[^\r\n]*(?:\r\n|\n|\r)|[^\r\n]+$/g) || []).map((line) => {
    const end = line.match(/(\r\n|\n|\r)$/)?.[0] || "";
    return { body: line.slice(0, line.length - end.length), end };
  });
  const body = (i: number) => lines[i]?.body ?? "";
  // A leading byte order mark stays in front of the first block.
  const clean = (i: number) => (i ? body(i) : body(0).replace(/^\uFEFF/, ""));
  let i = 0;
  let lead = body(0).startsWith("\uFEFF") ? "\uFEFF" : "";
  while (i < lines.length && blank(clean(i))) {
    lead += (i ? lines[i].body : clean(i)) + lines[i].end;
    i++;
  }
  const starts = (n: number) =>
    [FENCE, HEADING, DIVIDER, MARKER, QUOTE, PICTURE].some((sign) => sign.test(body(n))) ||
    (body(n).includes("|") && body(n + 1).includes("|") && RULE.test(body(n + 1)));
  const blocks: Block[] = [];
  while (i < lines.length) {
    const from = i;
    const first = clean(i);
    const type = kind(first + "\n" + body(i + 1));
    i++;
    if (type === "code") {
      const mark = first.match(FENCE)![1];
      const closes = new RegExp("^ {0,3}" + mark[0] + "{" + mark.length + ",}[ \\t]*$");
      while (i < lines.length && !closes.test(body(i))) i++;
      if (i < lines.length) i++;
    } else if (type === "table") {
      while (i < lines.length && body(i).includes("|") && !blank(body(i))) i++;
    } else if (type === "list") {
      while (i < lines.length && /^[ \t]+\S/.test(body(i)) && !MARKER.test(body(i)) && !FENCE.test(body(i))) i++;
    } else if (type === "quote") {
      while (i < lines.length && QUOTE.test(body(i))) i++;
    } else if (type === "text") {
      while (i < lines.length && !blank(body(i)) && !starts(i)) i++;
    }
    const part = lines.slice(from, i);
    const src = part.map((line, n) => (n || from ? line.body : clean(from)) + (n < part.length - 1 ? line.end : "")).join("");
    let gap = part[part.length - 1].end;
    while (i < lines.length && blank(body(i))) {
      gap += lines[i].body + lines[i].end;
      i++;
    }
    blocks.push({ src, gap });
  }
  return { lead, blocks };
}
export const join = (doc: Doc) => doc.lead + doc.blocks.map((block) => block.src + block.gap).join("");

/** The cells of one line of a table. */
export const cells = (line: string) =>
  line
    .trim()
    .replace(/^\|/, "")
    .replace(/(?<!\\)\|$/, "")
    .split(/(?<!\\)\|/)
    .map((cell) => cell.trim().replaceAll("\\|", "|"));
/** The code of a fenced block and the word behind its first fence. */
export function code(src: string): { lang: string; body: string } {
  const lines = src.split(/\r\n|\n|\r/);
  const mark = lines[0].match(FENCE)![1];
  const closed = lines.length > 1 && lines[lines.length - 1].trim().startsWith(mark);
  return { lang: lines[0].trim().slice(mark.length).trim(), body: lines.slice(1, closed ? -1 : undefined).join("\n") };
}
/** The words of a quote without its signs. */
export const quoted = (src: string) =>
  src
    .split(/\r\n|\n|\r/)
    .map((line) => line.replace(/^ {0,3}> ?/, ""))
    .join("\n");
