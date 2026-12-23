import { expect, it, vi } from "vitest";

vi.mock("../shell/api.js", () => ({ api: vi.fn(), ApiError: class extends Error {} }));
vi.mock("../shell/state.js", () => ({ s: { ws: { id: "studio" } }, get: () => null }));
const { levelOf, levelBody } = await import("../shell/levels.js");

const app = { id: "c1", name: "Ledger", kind: "app", app: "Ledger", who: ["a1"], levels: {} };
const chose = (access: string) => ({ id: "a1", apps: [{ name: "Ledger", access }] });

// The same table as the server applies, so both pages show what is enforced.
it("starts from what was chosen at hiring until a level is set on the connection", () => {
  expect(levelOf({ ...app, who: [] }, chose("ask"))).toBe("");
  expect(levelOf(app, { id: "a1" })).toBe("all");
  expect(levelOf(app, chose("none"))).toBe("");
  expect(levelOf(app, chose("read"))).toBe("read");
  expect(levelOf({ ...app, kind: "server", app: null }, chose("read"))).toBe("");
  expect(levelOf(app, chose("ask"))).toBe("ask");
  expect(levelOf({ ...app, levels: { a1: "send" } }, chose("none"))).toBe("send");
});

it("sends a level, or takes the agent off the connection", () => {
  expect(levelBody("c1|a1", "change")).toEqual({ workspace: "studio", agent: "a1", level: "change" });
  expect(levelBody("c1|a1", "")).toEqual({ workspace: "studio", agent: "a1", allowed: false });
});
