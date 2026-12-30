/// <reference types="vite/client" />
// What a browser without layout cannot show: that the phone's rules stay on the phone, and what a home screen is given.
import { expect, it } from "vitest";
import { PHONE } from "../shell/phone.js";
import phone from "../shell/phone.css?raw";
import imports from "../shell/components.css?raw";
import mark from "../../public/mark.svg?raw";
import manifest from "../../public/mercury.webmanifest?raw";
import index from "../../index.html?raw";
import signIn from "../../sign-in.html?raw";
import join from "../../join.html?raw";

const styles = import.meta.glob<string>(["../shell/*.css", "../mercury/styles/*.css"], { query: "?raw", import: "default", eager: true });
const bare = phone.replace(/\/\*[\s\S]*?\*\//g, "").trim();

it("changes nothing for a wider window: every rule waits for a phone", () => {
  const [first, rest] = [bare.slice(0, bare.indexOf("@media")).trim(), bare.slice(bare.indexOf("@media"))];
  // The one rule outside keeps the phone's buttons off every other screen.
  expect(first).toBe(".phone-only {display:none}");
  expect(rest.startsWith(`@media ${PHONE} {`)).toBe(true);
  // Nothing follows the end of the question.
  let depth = 0;
  const closed = [...rest].findIndex((c) => (c === "{" ? (depth++, false) : c === "}" && --depth === 0));
  expect(closed).toBe(rest.length - 1);
  // The narrow windows of the Mac app keep their own looks.
  expect(rest).toContain("html:not(.native,.companion) {");
});

it("is loaded last, in the workspace and before sign-in", () => {
  expect(imports.trim().split("\n").at(-1)).toBe("@import url('./phone.css');");
  for (const page of [signIn, join]) expect(page.lastIndexOf("phone.css")).toBeGreaterThan(page.lastIndexOf("door.css"));
  for (const page of [index, signIn, join]) expect(page).toContain("viewport-fit=cover");
});

it("makes a finger's target of what is pressed, and reads in a size that an iPhone does not enlarge", () => {
  expect(bare).toMatch(/:is\(button,summary[^{]*\{min-height:44px;min-width:44px\}/);
  expect(bare).toContain("font-size:16px!important");
  expect(bare).toContain("env(safe-area-inset-bottom)");
});

it("lets an iPhone hear a tap beside the open list", () => {
  // Safari on iOS sends no click for a plain box unless it looks pressable.
  expect(bare).toMatch(/& #app\.show-list \.work-area \{cursor:pointer[;}]/);
});

it("writes the names of the icons that a mouse would show on resting", () => {
  expect(bare).toContain("& #app :is(.nav-rail .ib,.tool-rail .tool)::after {content:attr(data-tip)");
  // The page beside each strip leaves it as much room as it takes.
  for (const strip of ["#app.show-list .nav-rail", "#app .panel+.tool-rail"]) {
    const from = bare.indexOf(`& ${strip} {`);
    expect(bare.slice(from, bare.indexOf("}", from))).toMatch(/[;{]width:80px/);
  }
  expect(bare).toContain("left:calc(80px + env(safe-area-inset-left))");
  expect(bare).toContain("right:80px;width:auto");
});

it("keeps a switch in its own shape, with a finger's target around it", () => {
  const rule = /& (:is\([^{]*)\{min-height:44px;min-width:44px\}/.exec(bare)![1].trim();
  document.body.innerHTML = '<div id="app"><button id="a"></button><button id="b" class="switch" role="switch"></button></div>';
  expect(document.getElementById("a")!.matches(rule)).toBe(true);
  expect(document.getElementById("b")!.matches(rule)).toBe(false);
  // The track is 36 by 20 points.
  expect(bare).toContain('& :is(#app,dialog,#popover) .switch::before {content:"";position:absolute;inset:-12px -4px}');
});

it("leaves the stages of the factory as wide as their words, in a strip that scrolls", () => {
  const rule = /& (:is\([^{]*)\{min-height:44px;min-width:44px\}/.exec(bare)![1].trim();
  document.body.innerHTML = '<div id="app"><button class="fac-stage-node"></button></div>';
  // 44 points is less than a stage needs: its name would run into the next one.
  expect(document.querySelector(".fac-stage-node")!.matches(rule)).toBe(false);
  // A row of its own, but not on a phone lying on its side: there it would push the board out of sight.
  expect(bare).toContain("@media (orientation:portrait) {& #app .fac-pipeline-track {flex-basis:100%}}");
});

it("keeps the squares of the factory apart, so they can be counted", () => {
  const rule = /& (:is\([^{]*)\{min-height:44px;min-width:44px\}/.exec(bare)![1].trim();
  document.body.innerHTML = '<div id="app"><button class="fac-cell"></button></div>';
  // A square has 24 points of room. At 44 each would lie on the next one.
  expect(document.querySelector(".fac-cell")!.matches(rule)).toBe(false);
});

it("gives the slide view the whole height, as it has no header", () => {
  const rule = /& (#app[^{]*\.work-area) \{height:calc\(100% - 52px\)/.exec(bare)![1];
  document.body.innerHTML = '<div id="app"><div class="work-area"></div></div>';
  const area = document.querySelector(".work-area")!;
  expect(area.matches(rule)).toBe(true);
  document.getElementById("app")!.className = "factory-slide";
  expect(area.matches(rule)).toBe(false);
});

it("shows without a mouse whatever the other styles only show under one", () => {
  const hidden = Object.entries(styles).flatMap(([file, css]) => {
    if (file.endsWith("phone.css")) return [];
    // Buttons that stay unseen until the pointer rests on their row.
    // Rules asked only where a mouse hovers never reach a phone.
    const touch = css.replace(/@media \(hover:\s*hover\)[^{]*\{(?:[^{}]*\{[^{}]*\})*[^{}]*\}/g, "");
    return [...touch.matchAll(/(?:^|\})\s*([^{}]*:hover[^{}]*)\{[^{}]*opacity:\s*1\b/g)].flatMap((m) =>
      m[1].split(",").filter((s) => s.includes(":hover ")).map((s) => s.split(":hover ")[1].trim()));
  });
  expect(hidden.length).toBeGreaterThan(2);
  const shown = /& #app :is\(([^)]*)\) \{opacity:1\}/.exec(bare)![1].split(",");
  expect(hidden.filter((name) => !shown.some((s) => s.endsWith(name)))).toEqual([]);
});

const icons = import.meta.glob<string>("../../public/icon-*.png", { query: "?inline", import: "default", eager: true });

/** The colour of one point of a PNG written without filters. */
async function pixels(src: string) {
  const file = Uint8Array.from(atob(icons["../../public" + src].split(",")[1]), (c) => c.charCodeAt(0));
  const view = new DataView(file.buffer);
  const size = view.getUint32(16);
  const parts: Uint8Array[] = [];
  for (let at = 8; at < file.length; at += 12 + view.getUint32(at))
    if (String.fromCharCode(...file.subarray(at + 4, at + 8)) === "IDAT") parts.push(file.subarray(at + 8, at + 8 + view.getUint32(at)));
  const bytes = new ReadableStream({
    start(to) {
      parts.forEach((part) => to.enqueue(new Uint8Array(part)));
      to.close();
    },
  });
  const unpacked = bytes.pipeThrough(new DecompressionStream("deflate"));
  const rows = new Uint8Array(await new Response(unpacked).arrayBuffer());
  return {
    size,
    at: (x: number, y: number) => {
      const start = Math.round((y * size) / 72) * (size * 3 + 1) + 1 + Math.round((x * size) / 72) * 3;
      return "#" + [...rows.subarray(start, start + 3)].map((part) => part.toString(16).padStart(2, "0")).join("").toUpperCase();
    },
  };
}

it("can be put on a home screen with our own mark", async () => {
  const app = JSON.parse(manifest);
  expect(app).toMatchObject({ name: "Mercury", start_url: "/", display: "standalone" });
  for (const page of [index, signIn, join]) {
    expect(page).toContain('rel="manifest" href="/mercury.webmanifest"');
    expect(page).toContain('rel="apple-touch-icon" href="/icon-180.png"');
  }
  const [back, bar, dot] = [/rx="18" fill="(#\w+)"/, /<g fill="(#\w+)"/, /<circle[^>]*fill="(#\w+)"/].map((r) => r.exec(mark)![1]);
  for (const src of ["/icon-180.png", ...app.icons.map((icon: { src: string }) => icon.src)]) {
    const icon = await pixels(src);
    expect(src).toContain(String(icon.size));
    // Full to the corners, then the middle bar and the dot where the mark has them.
    expect([icon.at(1, 1), icon.at(36, 39), icon.at(51, 44.4)]).toEqual([back, bar, dot]);
  }
});
