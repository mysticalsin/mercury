import { beforeEach, expect, it, vi } from "vitest";

vi.mock("../shell/api.js", () => ({ api: vi.fn(), ApiError: class extends Error {} }));
vi.mock("../shell/state.js", () => ({ s: { ws: { id: "studio" } }, get: () => null }));
const { api } = await import("../shell/api.js");
const { levelOf, levelBody, levelSelect, saveLevels, heldLevel } = await import("../shell/levels.js");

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

beforeEach(() => vi.mocked(api).mockReset());

const put = (tag: "form" | "div") => {
  const box = document.createElement(tag);
  box.innerHTML = levelSelect({ ...app, levels: { a1: "read" } }, { id: "a1" }, "Ledger");
  const alerts = document.createElement("div");
  alerts.id = "alerts";
  document.body.replaceChildren(box, alerts);
  return [box, box.querySelector("select")!] as const;
};
const choose = (list: HTMLSelectElement, value: string) => {
  list.value = value;
  list.dispatchEvent(new Event("change", { bubbles: true }));
};

it("sends a level chosen in a form only when the form is saved", async () => {
  const [form, list] = put("form");
  choose(list, "all");
  expect(api).not.toHaveBeenCalled();
  await saveLevels(form);
  expect(api).toHaveBeenCalledWith("connections/c1/agents", { workspace: "studio", agent: "a1", level: "all" });
  vi.mocked(api).mockClear();
  choose(list, "read");
  await saveLevels(form);
  expect(api).not.toHaveBeenCalled();
});

it("applies a level at once outside a form", () => {
  vi.mocked(api).mockResolvedValue({});
  choose(put("div")[1], "send");
  expect(api).toHaveBeenCalledWith("connections/c1/agents", { workspace: "studio", agent: "a1", level: "send" });
});

it("offers Read alone only where reading can be told from changing", () => {
  const values = (kind: string) => {
    document.body.innerHTML = levelSelect({ ...app, kind }, { id: "a1" }, "Ledger");
    return [...document.querySelectorAll("option")].map((option) => option.value);
  };
  expect(values("app")).toContain("read");
  expect(values("server")).not.toContain("read");
});

it("says the level the default account holds, not what was chosen at hiring", () => {
  const first = { ...app, levels: { a1: "read" } };
  const second = { ...app, id: "c2", isDefault: true, levels: { a1: "all" } };
  expect(heldLevel([first, second], "Ledger", chose("ask"))).toBe("all");
  expect(heldLevel([first], "Ledger", chose("ask"))).toBe("read");
  expect(heldLevel([], "Ledger", chose("ask"))).toBe("");
});
