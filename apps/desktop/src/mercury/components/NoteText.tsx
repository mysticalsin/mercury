// A note for reading: Markdown with the signs Obsidian adds. Nothing from the web is loaded.
import { useState, type ReactNode } from "react";
import { MARKER, cells, code, kind, quoted, split } from "../../blocks";

/** A box to tick, as the vault counts them, also those in code. */
export const CHECKBOX = /^(\s*- \[)([ xX])(\] )/;

const INLINE =
  /\\([\\`*_[\]()#+\-.!~>|=$%^])|(`+)([^`]|[^`][\s\S]*?[^`])\2(?!`)|(%%[\s\S]*?%%)|!\[\[([^\]\n]+)\]\]|\[\[([^\]\n]+)\]\]|!\[([^\]\n]*)\]\((<[^>\n]+>|[^)\s]+)(?: +"[^"\n]*")?\)|\[([^\]\n]+)\]\((<[^>\n]+>|[^)\s]+)(?: +"[^"\n]*")?\)|\$\$([\s\S]+?)\$\$|(?<!\$)\$([^\s$](?:[^$\n]*[^\s$])?)\$(?![\d$])|\*\*(?=\S)([\s\S]*?\S)\*\*|(?<![\p{L}\p{N}_])__(?=\S)([\s\S]*?\S)__(?![\p{L}\p{N}])|~~(?=\S)([\s\S]*?\S)~~|==(?=\S)([\s\S]*?\S)==|\*(?=[^\s*])([\s\S]*?[^\s*])\*|(?<![\p{L}\p{N}_])_(?=[^\s_])([\s\S]*?[^\s_])_(?![\p{L}\p{N}_])|(?<![\p{L}\p{N}_/&#])#([\p{L}\p{N}_/-]*[\p{L}_][\p{L}\p{N}_/-]*)|(https?:\/\/[^\s<>"`]+)/gu;

const PICTURE = /\.(png|jpe?g|gif|webp)$/i;

export interface NoteTextProps {
  body: string;
  /** Opens the note that a link means, or says that there is none. */
  open: (name: string) => { title: string; go: () => void } | undefined;
  /** Where the picture of that name is, or nothing while the note is not saved. */
  picture: (name: string) => string | undefined;
  /** Ticks the box with this number. */
  tick: (index: number) => void;
}

function Picture({ src, name, width }: { src?: string; name: string; width?: number }) {
  const [gone, setGone] = useState(false);
  if (!src || gone) return <span className="muted">Picture not found: {name}</span>;
  return <img className="note-picture" src={src} alt={name} width={width} onError={() => setGone(true)} />;
}

const decoded = (address: string) => {
  const plain = address.replace(/^<|>$/g, "");
  try {
    return decodeURIComponent(plain);
  } catch {
    return plain;
  }
};

type Env = Pick<NoteTextProps, "open" | "picture"> & { tick?: (line: number) => (() => void) | undefined; deep?: number };
/** A broken file can nest without end. What stands deeper than this is shown without its steps. */
const DEEPEST = 20;

function link(name: string, label: string, env: Env, key: number): ReactNode {
  const target = env.open(name);
  return target ? (
    <button key={key} type="button" className="wikilink-btn" onClick={target.go} title={`Open ${target.title}`}>
      {label}
    </button>
  ) : (
    <span key={key} title={`No note is called ${name}`}>
      {label}
    </span>
  );
}

const web = (address: string, label: ReactNode, key: number) => (
  <a key={key} href={address} target="_blank" rel="noopener noreferrer">
    {label}
  </a>
);

function inline(text: string, env: Env): ReactNode[] {
  const out: ReactNode[] = [];
  let at = 0;
  for (const m of text.matchAll(INLINE)) {
    const key = m.index;
    if (key > at) out.push(text.slice(at, key));
    at = key + m[0].length;
    const [, escaped, , mono, remark, shown, wiki, words, address, label, url, formula, term, bold, strong, struck, marked, star, under, tag, bare] = m;
    if (escaped !== undefined) out.push(escaped);
    else if (mono !== undefined) out.push(<code key={key}>{mono}</code>);
    else if (remark !== undefined) continue;
    else if (shown !== undefined) {
      const [name, size] = shown.split("|");
      if (PICTURE.test(name.trim())) out.push(<Picture key={`${key} ${env.picture(name.trim())}`} src={env.picture(name.trim())} name={name.trim()} width={parseInt(size, 10) || undefined} />);
      else out.push(link(name, size || name, env, key));
    } else if (wiki !== undefined) {
      const [name, alias] = wiki.split("|");
      out.push(link(name, alias || name, env, key));
    } else if (address !== undefined) {
      const plain = decoded(address);
      // A picture on the web would tell its owner that the note was opened.
      if (/^https?:/i.test(plain)) out.push(web(plain, words || plain, key));
      else out.push(<Picture key={`${key} ${env.picture(plain)}`} src={env.picture(plain)} name={words || plain} />);
    } else if (url !== undefined) {
      const plain = url.replace(/^<|>$/g, "");
      if (/^(https?:|mailto:)/i.test(plain)) out.push(web(plain, inline(label, env), key));
      else out.push(link(decoded(url).replace(/\.md(?=#|$)/i, ""), label, env, key));
    } else if (formula !== undefined || term !== undefined)
      out.push(
        <code key={key} className="formula">
          {(formula ?? term).trim()}
        </code>,
      );
    else if (bold !== undefined || strong !== undefined) out.push(<strong key={key}>{inline(bold ?? strong, env)}</strong>);
    else if (struck !== undefined) out.push(<s key={key}>{inline(struck, env)}</s>);
    else if (marked !== undefined) out.push(<mark key={key}>{inline(marked, env)}</mark>);
    else if (star !== undefined || under !== undefined) out.push(<em key={key}>{inline(star ?? under, env)}</em>);
    else if (tag !== undefined)
      out.push(
        <span key={key} className="note-tag">
          #{tag}
        </span>,
      );
    else {
      const clean = bare.replace(/[.,?!;:)\]]+$/, "");
      out.push(web(clean, clean, key), bare.slice(clean.length));
    }
  }
  if (at < text.length) out.push(text.slice(at));
  return out;
}

/** The name Obsidian gives a block, so that a link can lead to it, is not for reading. */
const unnamed = (src: string) => src.replace(/(^|[ \t])\^[\w-]+[ \t]*$/, "");

interface Item {
  indent: number;
  numbered: boolean;
  src: string;
  line: number;
}

function list(items: Item[], env: Env): ReactNode[] {
  const out: ReactNode[] = [];
  const inner = { ...env, deep: (env.deep ?? 0) + 1 };
  if (inner.deep > DEEPEST) items = items.map((item) => ({ ...item, indent: 0 }));
  let at = 0;
  while (at < items.length) {
    const first = items[at];
    const rows: ReactNode[] = [];
    while (at < items.length && items[at].numbered === first.numbered && items[at].indent <= first.indent) {
      const item = items[at++];
      const below: Item[] = [];
      while (at < items.length && items[at].indent > item.indent) below.push(items[at++]);
      const sign = item.src.match(MARKER)!;
      const words = inline(
        unnamed(
          item.src
            .slice(sign[0].length)
            .split(/\r\n|\n|\r/)
            .map((line) => line.trim())
            .join("\n"),
        ),
        env,
      );
      const done = /x/i.test(sign[4] ?? "");
      const tick = sign[4] && CHECKBOX.test(item.src) ? env.tick?.(item.line) : undefined;
      rows.push(
        sign[4] ? (
          <li key={item.line} className="task">
            <label className="apple-checklist-row">
              <input type="checkbox" checked={done} disabled={!tick} onChange={tick ?? (() => {})} />
              <span className={done ? "done" : undefined}>{words}</span>
            </label>
            {list(below, inner)}
          </li>
        ) : (
          <li key={item.line}>
            {words}
            {list(below, inner)}
          </li>
        ),
      );
    }
    out.push(
      first.numbered ? (
        <ol key={first.line} start={parseInt(first.src, 10)}>
          {rows}
        </ol>
      ) : (
        <ul key={first.line}>{rows}</ul>
      ),
    );
  }
  return out;
}

const CALLOUT = /^\[!([\w-]+)\]([-+]?)[ \t]*([^\n]*)(?:\n|$)/;
const COLOURS: Record<string, string> = {
  tip: "good", hint: "good", success: "good", check: "good", done: "good",
  warning: "warn", caution: "warn", attention: "warn", question: "warn", help: "warn", faq: "warn", important: "warn",
  danger: "bad", error: "bad", bug: "bad", failure: "bad", fail: "bad", missing: "bad",
};

function quote(src: string, env: Env, key: number): ReactNode {
  const words = quoted(src);
  // Boxes in a quote are not counted by the vault, so they cannot be ticked here.
  const inner = { ...env, tick: undefined, deep: (env.deep ?? 0) + 1 };
  if (inner.deep > DEEPEST) return <p key={key}>{words.replace(/^[>\s]+/gm, "")}</p>;
  const sign = words.match(CALLOUT);
  if (!sign) return <blockquote key={key}>{blocks(words, inner)}</blockquote>;
  const [all, type, fold, title] = sign;
  const name = title.trim() || type[0].toUpperCase() + type.slice(1).toLowerCase();
  const rest = blocks(words.slice(all.length), inner);
  const colour = "callout " + (COLOURS[type.toLowerCase()] ?? "note");
  return fold ? (
    <details key={key} className={colour} open={fold === "+"}>
      <summary>{inline(name, inner)}</summary>
      {rest}
    </details>
  ) : (
    <div key={key} className={colour}>
      <strong>{inline(name, inner)}</strong>
      {rest}
    </div>
  );
}

function blocks(text: string, env: Env): ReactNode[] {
  const out: ReactNode[] = [];
  const doc = split(text);
  const count = (part: string) => part.split(/\r\n|\n|\r/).length - 1;
  let line = count(doc.lead);
  let items: Item[] = [];
  const close = () => {
    out.push(...list(items, env));
    items = [];
  };
  for (const { src, gap } of doc.blocks) {
    const key = line;
    line += count(src + gap);
    const type = kind(src);
    if (type === "list") {
      const sign = src.match(MARKER)!;
      items.push({ indent: sign[1].replaceAll("\t", "    ").length, numbered: /\d/.test(sign[2]), src: src.slice(sign[1].length), line: key });
      continue;
    }
    close();
    if (type === "code")
      out.push(
        <pre key={key} className="code-block">
          {code(src).body}
        </pre>,
      );
    else if (type === "heading") {
      const [first, ...rest] = src.trim().split(/\r\n|\n|\r/);
      const level = first.match(/^#+/)![0].length;
      const Tag = `h${level}` as "h1";
      out.push(<Tag key={key}>{inline(unnamed(first.slice(level)).trim(), env)}</Tag>);
      if (rest.length) out.push(<p key={`${key}p`}>{inline(rest.join("\n"), env)}</p>);
    } else if (type === "divider") out.push(<hr key={key} />);
    else if (type === "table") {
      const [head, , ...rest] = src.split(/\r\n|\n|\r/).map(cells);
      out.push(
        <div key={key} className="note-table" role="region" aria-label="Table" tabIndex={0}>
          <table>
            <thead>
              <tr>
                {head.map((cell, n) => (
                  <th key={n}>{inline(cell, env)}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rest.map((row, r) => (
                <tr key={r}>
                  {head.map((_, n) => (
                    <td key={n}>{inline(row[n] ?? "", env)}</td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>,
      );
    } else if (type === "quote") out.push(quote(src, env, key));
    else {
      const words = inline(unnamed(src), env);
      if (words.length) out.push(<p key={key}>{words}</p>);
    }
  }
  close();
  return out;
}

export function NoteText({ body, open, picture, tick }: NoteTextProps) {
  const lines = body.split(/\r\n|\n|\r/);
  const number = (line: number) => lines.slice(0, line).filter((before) => CHECKBOX.test(before)).length;
  return <div className="note-text">{blocks(body, { open, picture, tick: (line) => () => tick(number(line)) })}</div>;
}
