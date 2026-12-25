/// <reference types="vite/client" />
// The guide for a server names buttons and pages. Each has to be there under exactly that name.
import { expect, it, vi } from "vitest";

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

// The sentences of the server too, read as files: the build does not serve them.
type Files = {
  readFileSync(path: string, encoding: "utf8"): string;
  readdirSync(path: string, options: { recursive: true; encoding: "utf8" }): string[];
};
const { readFileSync, readdirSync } = await vi.importActual<Files>("node:fs");
const rust = (crate: string): string[] => {
  const folder = decodeURIComponent(new URL("../../../../crates/" + crate + "/src/", import.meta.url).pathname);
  return readdirSync(folder, { recursive: true, encoding: "utf8" })
    .filter((name) => name.endsWith(".rs"))
    .map((name) => readFileSync(folder + name, "utf8"));
};
const react = read(import.meta.glob("../mercury/**/*.tsx", { query: "?raw", import: "default", eager: true }));
const said = [...[...shell, ...react].map(([, text]) => text), ...rust("local-brain-server"), ...rust("crew-core")].join("\n").replaceAll("recovery key", "backup key");

it("quotes only sentences that are really shown", () => {
  const quoted = pages.flatMap(([file, text]) =>
    [...text.matchAll(/"([A-Z][^"\n]{12,})"/g)]
      .map((found) => found[1])
      .filter((words) => /[.:?]$/.test(words) || words.startsWith("Open this link"))
      .map((words) => [file.split("/").at(-1), words]),
  );
  expect(quoted.length).toBeGreaterThan(2);
  expect(quoted.filter(([, words]) => !said.includes(words!))).toEqual([]);
});

it("quotes only names that are on a page of Mercury or are a heading of the guide", () => {
  const headings = pages.flatMap(([, text]) => [...text.matchAll(/^#+ (.+)$/gm)].map((found) => found[1]));
  const names = pages.flatMap(([file, text]) =>
    [...text.matchAll(/"([A-Z][^"\n]*[^"\n.:?])"/g)].map((found) => [file.split("/").at(-1), found[1]]));
  expect(names.length).toBeGreaterThan(8);
  expect(names.filter(([, words]) => !said.includes(words!) && !headings.includes(words!))).toEqual([]);
});

it("sends the owner to Connected agents for the keys of AI tools", () => {
  const trouble = pages.find(([file]) => file.endsWith("what-to-do.md"))![1];
  expect(trouble).toMatch(/Settings, Connected agents,[^\n]*Manage AI tools/);
  expect(trouble).not.toMatch(/Settings, Connections,[^\n]*Manage AI tools/);
});
