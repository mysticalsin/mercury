// The two links from outside as a person on a server finds them, and nowhere on a Mac.
import { beforeEach, expect, it } from "vitest";
import { learn } from "../place";

const load = () => import("../shell/outside-links.js" as string);
const page = { id: "p1", type: "Pages" };

beforeEach(() => learn({}));

it("offers neither on a Mac", async () => {
  const { outsideSettings, hookLine, publicButton } = await load();
  expect([outsideSettings(), hookLine({ id: "s1" }), publicButton(page)]).toEqual(["", "", ""]);
});

it("offers both on a server, but no public link for a table", async () => {
  learn({ server: { name: "Acme", owner: false }, capabilities: { desk: false } });
  const { hookLine, publicButton } = await load();
  expect(hookLine({ id: "s1" })).toContain('data-cmd="hook-setup"');
  expect(publicButton(page)).toContain('data-cmd="page-public"');
  expect(publicButton({ ...page, table: {} })).toBe("");
});
