// Choosing a team as who may see something: who is offered it, what is said first and what is sent.
import { beforeEach, expect, it, vi } from "vitest";

const ws = { actor: "ana@example.invalid", admin: false };
const teams = [
  { id: "t1", kind: "group", name: "Harbour", people: ["ana@example.invalid"] },
  { id: "t2", kind: "group", name: "Ledger", people: ["ben@example.invalid"] },
];
const things: Record<string, any> = {};
const action = vi.fn(async () => ({}));
vi.mock("../shell/state.js", () => ({
  s: { ws },
  all: () => teams,
  get: (id: string) => things[id] || teams.find((team) => team.id === id),
  mine: (item: any) => item?.owner === ws.actor,
  who: (address: string) => address.split("@")[0],
  action,
}));
const { teamButton, teamRows, retaughtNote } = await import("../shell/team-share.js");
const { scopeLabel } = await import("../shell/records.js");

const agent = { id: "a1", kind: "agent", owner: ws.actor, scope: "private", version: 3 };

beforeEach(() => {
  action.mockClear();
  things.a1 = { ...agent };
  document.body.innerHTML = '<div id="tip"></div><div id="alerts"></div><dialog id="dialog"></dialog>';
});

const press = (selector: string) =>
  (document.querySelector(selector) as HTMLElement).dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));

it("offers only the teams of this person, and only for what could be shared with one", () => {
  expect(teamRows(agent)).toContain("Harbour");
  expect(teamRows(agent)).not.toContain("Ledger");
  for (const no of [{ lead: true }, { permission: "Just do it" }, { scope: "workspace" }, { owner: "ben@example.invalid" }])
    expect(teamButton({ ...agent, ...no })).toBe("");
  expect(teamButton({ id: "k", kind: "knowledge", owner: ws.actor, scope: "private", state: "review" })).toBe("");
});

it("says what changes and then sends the choice", async () => {
  document.body.insertAdjacentHTML("beforeend", teamButton(things.a1));
  press('[data-cmd="team-menu"]');
  const row = '[data-cmd="team-share"][data-key="a1|t1"]';
  await vi.waitFor(() => expect(document.querySelector(row)).not.toBeNull());
  press(row);
  await vi.waitFor(() => expect(document.querySelector("#dialog")!.textContent).toContain("Everyone in Harbour can see this."));
  expect(action).not.toHaveBeenCalled();
  (document.querySelector("#dialog form") as HTMLFormElement).requestSubmit();
  await vi.waitFor(() => expect(action).toHaveBeenCalledWith("team.share", { id: "a1", version: 3, team: "t1" }));
});

it("names the team where it says who can see something", () => {
  expect(scopeLabel({ ...agent, sharedTeam: "t1" })).toBe("Team: Harbour");
  expect(teamButton({ ...agent, sharedTeam: "t1" })).toContain("Team: Harbour");
});

it("a colleague's agent that was told something new says so, and no other agent does", () => {
  const theirs = { ...agent, owner: "ben@example.invalid", name: "Helper" };
  expect(retaughtNote(theirs)).toBe("");
  expect(retaughtNote({ ...theirs, retaught: true })).toContain("ben changed what Helper is told since you last used it.");
});
