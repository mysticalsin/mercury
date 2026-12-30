/// <reference types="vite/client" />
// What a browser without layout cannot show: that the cards of the factory page keep their size and their words.
import { expect, it } from "vitest";
import styles from "../shell/factory.css?raw";
import shell from "../shell/style.css?raw";

const rule = (name: string) => styles.match(new RegExp(`^\\.${name} \\{([^}]*)\\}`, "m"))?.[1] ?? "";

it("shows every title in full, however many cards a column holds", () => {
  // A card in a column shrinks with every further card unless it is told not to. The list scrolls instead.
  expect(rule("fac-col-list")).toMatch(/overflow:auto/);
  expect(rule("fac-col-list")).toMatch(/flex-direction:column/);
  expect(rule("fac-ticket")).toContain("flex:none");
  // factory.js gives a title of at most 180 characters. No second limit here, and a long address breaks inside the card.
  expect(rule("fac-ticket-title")).not.toMatch(/line-clamp|overflow:hidden/);
  expect(rule("fac-ticket-title")).toContain("overflow-wrap:anywhere");
});

it("knows the height of every card, so the list does not jump while it scrolls", () => {
  const guessed = [...shell.matchAll(/([^{}]*)\{[^}]*content-visibility:auto/g)].map((m) => m[1]).join();
  expect(guessed).toContain(".roster-row");
  expect(guessed).not.toContain(".fac-ticket");
});

it("shows which card and which stage has the keyboard", () => {
  // The ring lies 2 points outside, where the card and the strip of stages cut it off.
  expect(rule("fac-ticket")).toContain("overflow:hidden");
  expect(rule("fac-ticket-main:focus-visible")).toContain("outline-offset:-2px");
  expect(rule("fac-pipeline-track")).toMatch(/overflow-x:auto.*padding:4px;margin:-4px/);
});
