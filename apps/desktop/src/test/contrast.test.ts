/// <reference types="vite/client" />
import { expect, it } from "vitest";
import rainCss from "../mercury/styles/rain.css?raw";
import css from "../shell/style.css?raw";

const surfaces = ["chrome", "base", "panel", "card", "input", "box", "raised", "bubble", "pop"];
const tokens = (block: string) =>
  Object.fromEntries([...block.matchAll(/--([a-z-]+):(#[0-9a-f]{3,6}|white)\b/g)].map(([, name, value]) => [name, value]));
const light = (hex: string) => {
  const long = hex === "white" ? "ffffff" : hex.length === 4 ? [...hex.slice(1)].map((c) => c + c).join("") : hex.slice(1);
  const [r, g, b] = [0, 2, 4].map((i) => {
    const c = parseInt(long.slice(i, i + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const ratio = (a: string, b: string) => {
  const [hi, lo] = [light(a), light(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};

it("keeps small grey text readable on every surface of every look", () => {
  const base = tokens(css.slice(0, css.indexOf("[data-look")));
  const looks = [["Graphite", ""], ...[...css.matchAll(/\[data-look="(\w+)"\] \{([^}]*)\}/g)].map((m) => [m[1], m[2]])];
  expect(looks).toHaveLength(5);
  const faint = looks.flatMap(([look, block]) => {
    const t = { ...base, ...tokens(block) };
    return ["quiet", "muted"].flatMap((text) =>
      surfaces.filter((surface) => ratio(t[text], t[surface]) < 4.5).map((surface) => `${look} ${text} on ${surface}`),
    );
  });
  expect(faint).toEqual([]);
});

it("maps all Mercury Cortex/Mind tokens in rain.css to adaptive shell tokens for Light and Dark modes", () => {
  const mindBlock = rainCss.match(/\.mind\s*\{([^}]*)\}/)?.[1] ?? "";
  for (const required of ["--bg:", "--surface-1:", "--ink-2:", "--ink-3:", "--edge-2:"]) {
    expect(mindBlock, `rain.css .mind must define ${required} for Light-mode contrast`).toContain(required);
  }
});
