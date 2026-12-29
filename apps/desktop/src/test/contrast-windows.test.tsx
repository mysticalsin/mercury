/// <reference types="vite/client" />
import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { SmartFolderModal } from "../mercury/components/SmartFolderModal";
import { TemplatesModal } from "../mercury/components/TemplatesModal";
import { TrashModal } from "../mercury/components/TrashModal";
import { VersionsModal } from "../mercury/components/VersionsModal";
import rain from "../mercury/styles/rain.css?raw";
import shell from "../shell/style.css?raw";

// jsdom does not work out `var()`, so this is a small cascade of its own over the shell's colours and the
// section's sheet, for the two colours that matter: the words and what is behind them. Hover is left out.
const css = shell + rain;

interface Rule {
  selector: string;
  weight: number;
  set: [name: string, value: string, important: boolean][];
}

function parse(source: string): Rule[] {
  const rules: Rule[] = [];
  const text = source.replace(/\/\*[\s\S]*?\*\/|@import[^;]*;/g, "");
  let depth = 0;
  let from = 0;
  let head = "";
  for (let i = 0; i < text.length; i++) {
    if (text[i] === "{" && depth++ === 0) {
      head = text.slice(from, i).trim();
      from = i + 1;
    } else if (text[i] === "}" && --depth === 0) {
      if (!head.startsWith("@")) {
        const set = text.slice(from, i).split(";").flatMap((line): Rule["set"] => {
          const found = /^\s*([\w-]+)\s*:\s*([\s\S]*?)\s*(!important)?\s*$/.exec(line);
          return found ? [[found[1], found[2], Boolean(found[3])]] : [];
        });
        for (const selector of head.split(/,(?![^(]*\))/)) {
          const count = (pattern: RegExp) => selector.match(pattern)?.length ?? 0;
          const weight = count(/#[\w-]+/g) * 10000 + count(/\.[\w-]+|\[[^\]]*\]|(?<!:):(?!not|has|is|where|:)[\w-]+/g) * 100 + count(/(?<![\w\-.#:[="])[a-z][\w-]*(?![\w-]*[=\]"(])/g);
          rules.push({ selector: selector.trim(), weight, set });
        }
      }
      from = i + 1;
    }
  }
  return rules;
}
const rules = parse(css);

/** What the stylesheets and the style attribute give this element itself. */
function own(element: Element) {
  const won = new Map<string, { value: string; rank: number }>();
  const put = (name: string, value: string, rank: number) => {
    const key = name === "background-color" ? "background" : name;
    if (rank >= (won.get(key)?.rank ?? -1)) won.set(key, { value, rank });
  };
  for (const rule of rules) {
    let hit = false;
    try {
      hit = element.matches(rule.selector);
    } catch {
      // Pseudo elements of other engines.
    }
    if (hit) for (const [name, value, important] of rule.set) put(name, value, rule.weight + (important ? 1e8 : 0));
  }
  const style = (element as HTMLElement).style;
  for (const name of ["color", "background"]) if (style.getPropertyValue(name)) put(name, style.getPropertyValue(name), 1e6);
  return won;
}

const variable = (element: Element | null, name: string): string => {
  for (let at = element; at; at = at.parentElement) {
    const found = own(at).get(name);
    if (found) return found.value;
  }
  return "";
};

type Colour = [number, number, number, number];
function colour(element: Element, value: string): Colour {
  const resolved = value.replace(/var\((--[\w-]+)(?:,\s*([^)]+))?\)/g, (_, name, fallback) => variable(element, name) || fallback || "");
  if (resolved.includes("var(")) return colour(element, resolved);
  const mix = /^color-mix\(in srgb,\s*(\S+)\s+([\d.]+)%,\s*(\S+)\)$/.exec(resolved);
  if (mix) {
    const [a, b] = [colour(element, mix[1]), colour(element, mix[3])];
    const p = Number(mix[2]) / 100;
    const alpha = a[3] * p + b[3] * (1 - p);
    return [0, 1, 2].map((i) => (a[i] * a[3] * p + b[i] * b[3] * (1 - p)) / (alpha || 1)).concat(alpha) as Colour;
  }
  if (resolved === "transparent" || resolved === "none" || resolved === "0") return [0, 0, 0, 0];
  if (resolved === "white") return [255, 255, 255, 1];
  const hex = /^#([0-9a-f]{3,8})$/i.exec(resolved)?.[1];
  if (hex) {
    const long = hex.length < 6 ? [...hex].map((c) => c + c).join("") : hex;
    return [0, 2, 4, 6].map((i) => (i === 6 && long.length < 8 ? 1 : parseInt(long.slice(i, i + 2), 16) / (i === 6 ? 255 : 1))) as Colour;
  }
  const rgb = /^rgba?\(([^)]+)\)$/.exec(resolved)?.[1].split(",").map(Number);
  if (rgb) return [rgb[0], rgb[1], rgb[2], rgb[3] ?? 1];
  throw new Error(`unknown colour: ${resolved}`);
}

const over = (top: Colour, under: Colour): Colour =>
  [0, 1, 2].map((i) => top[i] * top[3] + under[i] * (1 - top[3])).concat(1) as Colour;

function behind(element: Element | null): Colour {
  if (!element) return [255, 255, 255, 1];
  const value = own(element).get("background")?.value;
  const top: Colour = value && value !== "inherit" ? colour(element, value) : [0, 0, 0, 0];
  return top[3] >= 1 ? top : over(top, behind(element.parentElement));
}

function words(element: Element): Colour {
  for (let at: Element | null = element; at; at = at.parentElement) {
    const value = own(at).get("color")?.value;
    if (value && value !== "inherit") return colour(at, value);
  }
  return [0, 0, 0, 1];
}

const luminance = ([r, g, b]: Colour) => {
  const [x, y, z] = [r, g, b].map((v) => (v / 255 <= 0.03928 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4));
  return 0.2126 * x + 0.7152 * y + 0.0722 * z;
};

/** Every element of the open window with words of its own that is hard to read. Disabled ones are exempt. */
function faint() {
  const found: string[] = [];
  let looked = 0;
  for (const element of document.querySelectorAll("dialog, dialog *")) {
    const text = [...element.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent!.trim()).join("");
    if (!text || element.closest(":disabled, option")) continue;
    looked++;
    const back = behind(element);
    const [hi, lo] = [luminance(over(words(element), back)), luminance(back)].sort((a, b) => b - a);
    const ratio = (hi + 0.05) / (lo + 0.05);
    if (ratio < 4.5) found.push(`${text} ${ratio.toFixed(2)}`);
  }
  expect(looked).toBeGreaterThan(2);
  return found;
}

const replies: Record<string, unknown> = {
  "/api/trash": { items: [{ id: "t", kind: "note", title: "Plan", path: "Notes/Plan.md", deletedAt: "" }] },
  "/api/templates": { templates: ["Weekly"] },
  "/api/templates/Weekly": { body: "x" },
  "/api/notes/a/versions": { versions: [{ id: "1", saved: "2026-01-02T00:00:00Z", title: "Before" }] },
  "/api/notes/a/versions/1": { version: { id: "1", saved: "", title: "Before", body: "old words" } },
};
beforeEach(() => {
  vi.spyOn(globalThis, "fetch").mockImplementation(async (input) => new Response(JSON.stringify(replies[String(input)] ?? {})));
});
afterEach(() => {
  document.documentElement.removeAttribute("data-look");
  vi.restoreAllMocks();
});

const nothing = () => {};
const windows = {
  trash: {
    element: <TrashModal onClose={nothing} onRefresh={nothing} say={nothing} />,
    open: async () => fireEvent.click(await screen.findByRole("button", { name: "Delete Plan for good" })),
  },
  templates: {
    element: <TemplatesModal note={{ id: "a", title: "a" }} typed onKeep={nothing} onClose={nothing} onUse={nothing} say={nothing} />,
    open: async () => {
      fireEvent.click(await screen.findByRole("button", { name: "New note from Weekly" }));
      await screen.findByRole("button", { name: "Replace it" });
    },
  },
  "older versions": {
    element: <VersionsModal note="a" onClose={nothing} onRestore={async () => {}} />,
    open: async () => {
      fireEvent.click(await screen.findByRole("button", { name: /Before/ }));
      await screen.findByText("old words");
    },
  },
  "smart folder": {
    element: <SmartFolderModal folders={["Notes"]} onClose={nothing} onMade={nothing} />,
    open: async () => fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Bids" } }),
  },
};

it.each(["Light", "Graphite"])("has readable words in the new windows of the %s look", async (look) => {
  if (look !== "Graphite") document.documentElement.dataset.look = look;
  const found: string[] = [];
  for (const [name, { element, open }] of Object.entries(windows)) {
    const view = render(<div className="mind">{element}</div>);
    await open();
    // The look really is in force: the window's own background is the look's card colour.
    expect(behind(screen.getByRole("dialog"))).toEqual(look === "Light" ? [255, 255, 255, 1] : [12, 12, 14, 1]);
    found.push(...faint().map((f) => `${name}: ${f}`));
    view.unmount();
  }
  expect(found).toEqual([]);
});
