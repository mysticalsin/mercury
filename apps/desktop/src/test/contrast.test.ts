/// <reference types="vite/client" />
import { expect, it } from "vitest";
import css from "../shell/style.css?raw";
import rain from "../mercury/styles/rain.css?raw";
import factory from "../shell/factory.css?raw";
const shell = import.meta.glob<string>("../shell/*.js", { query: "?raw", import: "default", eager: true });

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

it("keeps the words on a red button readable in every look", () => {
  // The shell forces every `.danger` to red text, so a red button must force its own words back.
  expect(css).toContain(".danger {color:var(--danger)!important}");
  const rule = /\.mind \.btn\.danger \{([^}]*)\}/.exec(rain)![1];
  const forced = /\bcolor: var\(--([a-z-]+)\) !important;/.exec(rule)?.[1] ?? "danger";
  const base = tokens(css.slice(0, css.indexOf("[data-look")));
  const looks = [["Graphite", ""], ...[...css.matchAll(/\[data-look="(\w+)"\] \{([^}]*)\}/g)].map((m) => [m[1], m[2]])];
  const unreadable = looks.flatMap(([look, block]) => {
    const t = { ...base, ...tokens(block) };
    return ratio(t[forced], t.danger) < 4.5 ? [look] : [];
  });
  expect(unreadable).toEqual([]);
});

it("keeps the small amber words of the factory page readable on their own tint", () => {
  const [dark, pale] = [...factory.matchAll(/--fac-amber:(#[0-9a-f]{6})/g)].map((m) => m[1]);
  expect(factory).toContain(".fac-stage.needs-you,.fac-stage.verifying {color:var(--fac-amber);background:color-mix(in srgb,var(--fac-amber) 16%,transparent)}");
  const tint = (amber: string, surface: string) => {
    const [a, b] = [amber, surface].map((hex) => (hex.length === 4 ? [...hex.slice(1)].map((c) => c + c).join("") : hex.slice(1)));
    return "#" + [0, 2, 4].map((i) => Math.round(parseInt(a.slice(i, i + 2), 16) * 0.16 + parseInt(b.slice(i, i + 2), 16) * 0.84).toString(16).padStart(2, "0")).join("");
  };
  const base = tokens(css.slice(0, css.indexOf("[data-look")));
  const looks = [["Graphite", ""], ...[...css.matchAll(/\[data-look="(\w+)"\] \{([^}]*)\}/g)].map((m) => [m[1], m[2]])];
  const faint = looks.flatMap(([look, block]) => {
    const t = { ...base, ...tokens(block) };
    const amber = look === "Light" ? pale : dark;
    return ["card", "base", "panel"].filter((surface) => ratio(amber, tint(amber, t[surface])) < 4.5).map((surface) => `${look} ${surface}`);
  });
  expect(faint).toEqual([]);
});

it("keeps the words on the shell's red buttons readable", () => {
  // The one filled red button is `.primary.destructive`. It must never also be `.danger`, which would paint its words red.
  const filled = [...css.matchAll(/\.primary\.destructive[^{]*\{background:(#[0-9a-f]{6});?(?:color:(white))?\}/g)];
  expect(filled).toHaveLength(2);
  expect(filled.filter(([, background]) => ratio("white", background) < 4.5)).toEqual([]);
  const mixed = Object.entries(shell).filter(([, code]) => /\b(primary|destructive)\b[^'"`\n]*\bdanger\b|\bdanger\b[^'"`\n]*\b(primary|destructive)\b/.test(code));
  expect(mixed.map(([file]) => file)).toEqual([]);
  // The other red buttons are red words on the plain button, at rest and under the pointer.
  const base = tokens(css.slice(0, css.indexOf("[data-look")));
  const looks = [["Graphite", ""], ...[...css.matchAll(/\[data-look="(\w+)"\] \{([^}]*)\}/g)].map((m) => [m[1], m[2]])];
  const unreadable = looks.flatMap(([look, block]) => {
    const t = { ...base, ...tokens(block) };
    return ["input", "box", "card"].filter((surface) => ratio(t.danger, t[surface]) < 4.5).map((surface) => `${look} ${surface}`);
  });
  expect(unreadable).toEqual([]);
});
