/// <reference types="vite/client" />
// What the status bar and the factory page say about protection and about work is known, never assumed.
import { fireEvent, waitFor } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

class Stream extends EventTarget {
  static CLOSED = 2;
  readyState = 0;
  onopen = () => {};
  onerror = () => {};
  close() {}
}

const workspace = structuredClone(fixture.workspace) as any;
const agent = workspace.entries.find((e: any) => e.kind === "agent");
const entry = (kind: string, id: string, more: object) => ({
  kind, id, version: 1, owner: workspace.actor, workspace: "studio", scope: "private", created: 1, updated: 1, ...more,
});
const job = (id: string, more: object) => entry("job", id, {
  agent: agent.id, agentName: agent.name, thread: "", prompt: `Task ${id}`, steps: [], attachments: [], citations: [], ...more,
});
const wholeTitle = Array(8).fill("Compare the offers").join(" and ");
workspace.entries.push(
  job("finished", { status: "completed" }),
  job("draft", { status: "waiting", wait: "draft" }),
  job("asleep", { status: "waiting", wait: "sleep" }),
  job("theirs", { status: "waiting", wait: "approval", owner: "member@example.com", scope: "workspace" }),
  job("room", { status: "waiting", wait: "room", roomApprover: "member@example.com" }),
  job("long", { status: "queued", prompt: "Summarise the meeting ".repeat(20) }),
  entry("todo", "task", { title: wholeTitle, state: "open", type: "todo" }),
);

interface Protection { cutOff?: boolean; airGapped?: boolean; valid?: boolean; holds?: number }
const posture = ({ cutOff = false, airGapped = cutOff, valid = true, holds = 0 }: Protection = {}) => ({
  ok: true, deploymentMode: "local", isolationModel: "pooled", cutOff,
  tenant: { id: "tnt_local", slug: "local", config: { airGapped } },
  auditChain: { valid, totalEvents: 3 }, activeLegalHoldsCount: holds,
});
const proven = { onDeviceOnly: true, wormAuditValid: true, wormAuditEvents: 3, actionRecordValid: true, actionRecordEntries: 5 };
/** The factory page's data as the server gives it, with these words about protection. */
const data = (governance: object, notes = 1) => ({
  workspace: { id: "studio", name: "Studio", actor: workspace.actor, members: 1 },
  summary: {
    completed: 0, verifying: 0, todo: 0, reverted: 0, contributors: 2, activeAgents: 1, rules: 0, skills: 0, schedules: 0,
    revertRatePct: 0,
  },
  governance: { deploymentMode: "local", ...governance }, vault: { available: true, unlockedNotes: notes, lockedNotes: 0 },
  daily: [], waffle: [], board: { todo: [], inProgress: [], merged: [] }, layers: [], factoryRoles: [], factoryRoom: { exists: false },
  recentReceipts: [],
});

const session = structuredClone(fixture.session) as any;
session.workspaces.push({ ...session.workspaces[0], id: "second", name: "Second Bank" });

/** What the server knows. Null is a refusal, and a promise is an answer that takes its time. */
const server: { posture: unknown; factory: unknown; held: unknown; gone: boolean } = { posture: null, factory: null, held: null, gone: false };

function answer(path: string): unknown {
  if (path === "session") return session;
  if (path === "w/studio") return structuredClone(workspace);
  if (path === "w/second") return { ...structuredClone(workspace), id: "second", name: "Second Bank" };
  if (path.endsWith("/revision")) {
    return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 };
  }
  if (path === "enterprise/posture") return server.posture;
  if (path.endsWith("/factory")) return server.factory;
  if (path === "privacy") return { modelMode: "on_device_only", managed: !!server.held, held: server.held };
  if (path === "model-setup") return { keys: [], others: [], onDeviceOnly: true };
  if (path === "model-setup/programs") return { programs: [] };
  return {};
}

const q = (selector: string) => document.querySelector<HTMLElement>(selector)!;
const badge = () => q('[data-testid="shell-posture-badge"]');
const strip = () => q(".fac-gov-strip").textContent;
const PROTECTION = /Air-Gapped|On-device only|Cloud|✓|!/;
/** Everything the page says, to the eye and to a screen reader. */
const words = () =>
  [q("#page").textContent, ...[...q("#page").querySelectorAll("[title],[aria-label]")].flatMap((el) => [el.getAttribute("title"), el.getAttribute("aria-label")])].join("\n");
const asked = (path: string) => vi.mocked(fetch).mock.calls.filter(([at]) => at === `/api/${path}`).length;
/** An answer that comes when the test says so. */
function late() {
  let come = (_: unknown) => {};
  const answer = new Promise((done) => (come = done));
  return { answer, come };
}
const settled = () => new Promise((done) => setTimeout(done, 20));

const clock = performance.now.bind(performance);
let ahead = 0;
/** Time passes without waiting for it. */
const later = (ms: number) => (ahead += ms);

let state: any;
const tell = (next: unknown) => {
  server.posture = next;
  window.dispatchEvent(new Event("mercury-posture-changed"));
};
const work = () => {
  workspace.revision += 1;
  return state.refresh();
};
const visit = async (route: string) => {
  location.hash = route;
  await waitFor(() => expect(state.s.page).toBe(route.slice(1).split("/")[0]));
};
/** The factory page, opened anew, with this answer of the server. */
const open = async (next: unknown) => {
  server.factory = next;
  await visit("#agents");
  await visit("#factory");
};

beforeAll(async () => {
  document.body.innerHTML = new DOMParser().parseFromString(page, "text/html").body.innerHTML;
  vi.stubGlobal("EventSource", Stream);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.stubGlobal("fetch", vi.fn(async (input: string) => {
    if (server.gone) throw new TypeError("Failed to fetch");
    const said = await answer(input.replace("/api/", ""));
    return new Response(JSON.stringify(said ?? { detail: "Not for you." }), { status: said ? 200 : 403, headers: { "Content-Type": "application/json" } });
  }));
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  vi.spyOn(performance, "now").mockImplementation(() => clock() + ahead);
  location.hash = "#factory";
  await import("../shell/main.js" as string);
  state = await import("../shell/state.js" as string);
  await waitFor(() => expect(q(".fac-title-row h1")?.textContent).toContain("Software Factory"));
});
beforeEach(() => document.querySelector<HTMLDialogElement>("dialog[open]")?.close());

it("claims no protection while none is known", async () => {
  await waitFor(() => expect(asked("enterprise/posture") && asked("w/studio/factory")).toBeTruthy());
  expect(badge()).toBeNull();
  expect(strip()).not.toMatch(PROTECTION);
  expect(strip()).not.toContain("Local");
});

it("asks about the protection again every minute, also after a refusal", async () => {
  server.posture = posture();
  later(61_000);
  await waitFor(() => expect(badge()?.textContent).toBe("Local·Audit ✓"), { timeout: 3000 });
  // Somebody else changed it, in a window of their own.
  server.posture = posture({ valid: false });
  later(61_000);
  await waitFor(() => expect(badge().textContent).toBe("Local·Audit !"), { timeout: 3000 });
});

it("says Air-Gapped only while everything that could leave is held back", async () => {
  // The lock of one tenant, on a server where agents follow the rule of the whole server.
  tell(posture({ airGapped: true, holds: 1 }));
  await waitFor(() => expect(badge().textContent).toBe("Local·1 Hold·Audit ✓"));
  expect(strip()).toContain("Local");
  expect(strip()).not.toContain("Air-Gapped");

  // A legal hold does not hide a broken audit record.
  tell(posture({ cutOff: true, valid: false, holds: 2 }));
  await waitFor(() => expect(badge().textContent).toBe("Local · Air-Gapped·2 Holds·Audit !"));
  expect(strip()).toContain("Local · Air-Gapped");
  expect(strip()).toContain("Audit Alert !");
});

it("goes by the last question, not by the answer that comes last", async () => {
  const slow = late();
  tell(slow.answer);
  tell(posture({ holds: 3 }));
  await waitFor(() => expect(badge().textContent).toBe("Local·3 Holds·Audit ✓"));
  slow.come(posture({ cutOff: true }));
  await settled();
  expect(badge().textContent).toBe("Local·3 Holds·Audit ✓");
});

it("says nothing about the last tenant once another one is chosen", async () => {
  tell(posture({ cutOff: true }));
  await waitFor(() => expect(badge().textContent).toContain("Air-Gapped"));
  const next = late();
  server.posture = next.answer;
  window.dispatchEvent(new Event("mercury-tenant-switched"));
  expect(badge()).toBeNull();
  expect(strip()).not.toMatch(PROTECTION);
  next.come(posture());
  await waitFor(() => expect(badge()?.textContent).toBe("Local·Audit ✓"));
});

it("says nothing about protection while the server is gone, and asks when it is back", async () => {
  tell(posture({ cutOff: true }));
  await open(data(proven));
  await waitFor(() => expect(strip()).toContain("On-device only"));
  server.gone = true;
  later(2_000);
  await waitFor(() => expect(state.s.offline).toBe(true), { timeout: 3000 });
  expect(badge()).toBeNull();
  expect(strip()).not.toMatch(PROTECTION);
  expect(q(".fac-live-pill").textContent).toBe("Offline");
  const times = asked("w/studio/factory");
  state.draw();
  await settled();
  expect(asked("w/studio/factory")).toBe(times);

  // Nothing changed in the workspace, but a note came in from outside.
  server.factory = data(proven, 2);
  server.gone = false;
  later(61_000);
  await waitFor(() => expect(badge()?.textContent).toBe("Local · Air-Gapped·Audit ✓"), { timeout: 3000 });
  await waitFor(() => expect(strip()).toMatch(/On-device only[^]*2 notes[^]*WORM Proof ✓/));
  expect(q(".fac-live-pill").textContent).toBe("Live");
});

it("keeps what the server said while its next answer is on its way, and asks again if work went on", async () => {
  tell(posture());
  await open(data(proven));
  await waitFor(() => expect(strip()).toMatch(/On-device only[^]*1 note[^]*WORM Proof ✓/));
  const slow = late();
  server.factory = slow.answer;
  await work();
  expect(strip()).toMatch(/On-device only[^]*1 note[^]*WORM Proof ✓/);
  // The next step of the work comes before that answer, which is then too old.
  server.factory = data(proven, 2);
  await work();
  slow.come(data(proven));
  await waitFor(() => expect(strip()).toContain("2 notes"));
});

it("says nothing of the last answer once the next one is refused, or in another workspace", async () => {
  await open(data(proven));
  await waitFor(() => expect(strip()).toContain("On-device only"));
  server.factory = null;
  await work();
  await waitFor(() => expect(q(".fac-sync-warn")?.textContent).toBe("Local view"));
  expect(strip()).not.toMatch(PROTECTION);

  await open(data(proven));
  await waitFor(() => expect(strip()).toContain("On-device only"));
  const slow = late();
  server.factory = slow.answer;
  await state.switchWorkspace("second", true);
  await waitFor(() => expect(q(".fac-title-row h1").textContent).toContain("Second Bank"));
  expect(strip()).not.toMatch(PROTECTION);
  expect(strip()).not.toContain("note");
  slow.come(null);
});

it("follows the switch for cloud models", async () => {
  await state.switchWorkspace("studio", true);
  await open(data(proven));
  await waitFor(() => expect(strip()).toContain("On-device only"));
  // Switched somewhere else in the window. The work itself did not change.
  await open(data({ ...proven, onDeviceOnly: false }));
  await waitFor(() => expect(strip()).toContain("Cloud opt-in"));
  expect(strip()).not.toContain("On-device only");
  // Switched by the question that opens over this page.
  server.factory = data(proven);
  window.dispatchEvent(new Event("mercury-privacy-chosen"));
  await waitFor(() => expect(strip()).toContain("On-device only"));
});

const proof = async () => {
  fireEvent.click(q('[data-cmd="factory-proof"]'));
  await waitFor(() => expect(q("dialog").textContent).toContain("Enterprise WORM Audit Chain"));
  return [...document.querySelectorAll("dialog .fac-proof-box strong")].map((el) => el.textContent);
};

it("shows no tick in the proof window for a check that did not run", async () => {
  await open(data(proven));
  await waitFor(() => expect(strip()).toContain("WORM Proof ✓"));
  // What the page was told before is no proof now.
  server.factory = null;
  expect(await proof()).toEqual(["Not checked", "Not checked"]);
  expect(q("dialog").textContent).not.toContain("✓");
});

it.each([
  ["both are whole", proven, ["Verified intact ✓", "Hash chain intact ✓"], "WORM Proof ✓"],
  ["the audit record is broken", { ...proven, wormAuditValid: false, wormFailure: "Sequence gap at 2." }, ["Chain alert !", "Hash chain intact ✓"], "Audit Alert !"],
  ["the Keychain could not be read", { ...proven, actionRecordValid: null }, ["Verified intact ✓", "Not checked"], "Proof"],
  ["the record asks something", { ...proven, actionRecordValid: false, actionRecordQuestions: ["Entry 4: missing entries."] }, ["Verified intact ✓", "Please confirm"], "Audit Alert !"],
  ["an entry was changed", { ...proven, actionRecordValid: false, actionRecordProblems: ["Entry 1 was changed."] }, ["Verified intact ✓", "1 issue"], "Audit Alert !"],
])("says in the proof window what the check found: %s", async (_, governance, verdicts, pill) => {
  await open(data(governance));
  await waitFor(() => expect(q('.fac-gov-strip [data-cmd="factory-proof"]').textContent).toBe(pill));
  expect(await proof()).toEqual(verdicts);
  for (const why of ["Sequence gap at 2.", "Entry 1 was changed.", "Entry 4: missing entries."])
    expect(q("dialog").textContent!.includes(why)).toBe(JSON.stringify(governance).includes(why));
});

it("calls finished work done, says Needs you only to the one who decides, and never that something was verified", async () => {
  await open(null);
  await waitFor(() => expect(q('[data-factory-card="finished"]')).not.toBeNull());
  const label = (id: string) => q(`[data-factory-card="${id}"] .fac-stage`).textContent;
  expect(label("finished")).toBe("Done");
  expect(label("draft")).toBe("Needs you");
  expect(label("asleep")).toBe("Sleeping");
  // A colleague's run, and one's own that waits for the owner of a room.
  expect([label("theirs"), label("room")]).toEqual(["Waiting", "Waiting"]);
  expect(q('[data-cmd="factory-stage"][data-key="verifying"] .fac-stage-name').textContent).toBe("Waiting");
  expect(words()).not.toMatch(/verif(ied|ying)|merged|reverted/i);
});

it("shows the whole title of a task, and ends a long request after a whole word", () => {
  const title = (id: string) => q(`[data-factory-card="${id}"] .fac-ticket-title`).textContent!;
  expect(title("task")).toBe(wholeTitle);
  expect(title("long")).toMatch(/ the meeting…$/);
  expect(title("long").length).toBeGreaterThan(150);
});

it("counts the rules that there are", () => {
  const row = [...document.querySelectorAll("tr.fac-row")].find((el) => el.textContent!.includes("Policy & Privacy Firewall"))!;
  expect(row.querySelector(".fac-sig")!.textContent).toBe("0 rules");
});

it.each([
  { why: "Air-Gapped is on.", who: "An owner can switch it off under Mercury mind, Enterprise." },
  { why: "Set by your organization: on-device only.", who: "Only your administrator can change this." },
])("says who holds everything back, and who can change it: $why", async (held) => {
  server.held = held;
  const words = `${held.why} ${held.who}`;
  const { sayOffline } = await import("../shell/websites.js" as string);
  const box = document.body.appendChild(document.createElement("form"));
  await sayOffline(box);
  expect(box.textContent).toBe(`${words} Until then Mercury reads no websites.`);
  box.remove();

  // What was read about another workspace is forgotten, as when somebody changes to this one.
  window.dispatchEvent(new Event("workspace-changing"));
  await visit("#agents");
  await visit("#settings/plans");
  const row = () => [...document.querySelectorAll(".setting-row")].find((el) => el.querySelector("h4")?.textContent === "On-device only")!;
  await waitFor(() => expect(row().textContent).toContain(words));
  // Nothing is asked while it is held: it is refused.
  expect(row().textContent).not.toContain("asks you first");
  expect(row().querySelector("[role=switch]")).toBeNull();
  expect(row().querySelector(".setting-value")!.textContent).toBe("On");
});
