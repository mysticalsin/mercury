/// <reference types="vite/client" />
// The guide for a server names buttons and pages. Each has to be there under exactly that name.
import { expect, it } from "vitest";

const read = (files: Record<string, unknown>) => Object.entries(files as Record<string, string>);
const pages = read(import.meta.glob("../../../../docs/hosting/*.md", { query: "?raw", import: "default", eager: true }));
const shell = read(import.meta.glob("../shell/*.js", { query: "?raw", import: "default", eager: true }));
const code = shell.map(([, text]) => text).join("\n");

// Words of the hosts' own pages, read there in December 2026.
const HOSTS = [
  "New", "Blueprint", "Blueprint Path", "Deploy Blueprint", "Environment", "Logs", "Settings", "Custom Domains",
  "Manual Deploy", "Deploy latest commit", "Rollback", "Shell",
];
// Words that stand out for another reason.
const STRONG = /[.:?]$/;

it("names only buttons that exist", () => {
  expect(pages.length).toBe(4);
  const missing = pages.flatMap(([file, text]) =>
    [...text.matchAll(/\*\*([^*]+)\*\*/g)]
      .map((found) => found[1])
      .filter((words) => !STRONG.test(words) && !HOSTS.includes(words) && !code.includes(words))
      .map((words) => `${file.split("/").at(-1)}: ${words}`),
  );
  expect(missing).toEqual([]);
});

it("names only pages of the settings that exist", () => {
  // The list at the left of the settings, such as `plans:'Models and keys'`.
  const groups = /'You':\{[\s\S]*?\n\}/.exec(shell.find(([file]) => file.endsWith("/shell.js"))![1])![0];
  const names = [...groups.matchAll(/[a-z]+:'([^']+)'/g)].map((found) => found[1]);
  const after = pages.flatMap(([, text]) => [...text.matchAll(/(?<!\*)Settings, ([A-Z][^\n]{0,24})/g)].map((found) => found[1]));
  expect(after.length).toBeGreaterThan(15);
  expect(after.filter((words) => !names.some((name) => words.startsWith(name)))).toEqual([]);
});
