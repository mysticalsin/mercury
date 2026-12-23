/// <reference types="vite/client" />
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

class Stream extends EventTarget {
  static CLOSED = 2;
  readyState = 0;
  close() {}
}

const { workspace } = structuredClone(fixture);
const entries = workspace.entries as Record<string, any>[];
const session = structuredClone(fixture.session) as any;
const catalog = {
  discoveryRules: [],
  agents: [{ name: "Recruiter", title: "Specialist", face: "star", purpose: "Screen people.", apps: ["Gmail"] }],
  teams: [],
  skills: [],
  apps: [{ name: "Gmail", category: "Email" }],
  areas: {},
  kinds: [],
  faces: ["star"],
};
const sent: [string, any][] = [];
const actions = () => sent.map(([name]) => name);
const body = (name: string) => sent.find(([sentName]) => sentName === name)?.[1];
const changed = () => {
  workspace.revision += 1;
};

function act(name: string, data: any) {
  sent.push([name, data]);
  if (name === "agent.hire") {
    const agent = { ...entries[0], id: "new1", lead: false, name: data.name, purpose: data.purpose, version: 1 };
    entries.push(agent, { ...entries[1], id: "thread-new1", target: "new1" });
    changed();
    return agent;
  }
  if (name === "catalog.hire") return { id: "new2", version: 1, model: "Local tools" };
  if (name === "job.send") return { id: "asked" };
  return {};
}

const q = <T extends Element = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const dialog = () => q<HTMLDialogElement>("#dialog");
const step = (title: string) => waitFor(() => expect(q("#dialog.first-run h2")).toHaveTextContent(title));
const press = (name: string | RegExp) => fireEvent.click(within(dialog()).getByRole("button", { name }));
const next = () => fireEvent.submit(q("#dialog form"));

async function palette(term: string) {
  const { fire } = await import("../shell/ui.js" as string);
  await fire("search", "");
  const box = q<HTMLInputElement>("#dialog [name=term]");
  fireEvent.input(box, { target: { value: term } });
  return { box, rows: () => [...document.querySelectorAll<HTMLButtonElement>(".matches button")] };
}

beforeAll(async () => {
  document.body.innerHTML = page.split("<body>")[1].split("<script")[0];
  vi.stubGlobal("EventSource", Stream);
  vi.stubGlobal("ResizeObserver", class {
    observe() {}
    disconnect() {}
  });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    const path = url.replace("/api/", "");
    if (path === "catalog") return Response.json(catalog);
    if (path === "session") return Response.json(session);
    if (path === "w/studio") return Response.json(workspace);
    if (path === "w/studio/revision") {
      return Response.json({ workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 });
    }
    if (path.startsWith("search?q=")) return Response.json({ results: [] });
    if (path.startsWith("w/studio/action/")) {
      return Response.json(act(path.split("/").at(-1)!, JSON.parse(String(init?.body))));
    }
    return Response.json({ detail: "Not here." }, { status: 404 });
  });
  Element.prototype.scrollIntoView = () => {}; // jsdom has no scrolling.
  workspace.personal.setup = false;
  location.hash = "#agents";
  await import("../shell/main.js" as string);
  await step("About you");
}, 60_000);

it("continues setup at the step it stopped on, with the earlier choices", async () => {
  next();
  await step("Your company");
  next();
  await step("Here is what I learned");
  next();
  await step("How agents think");
  next();
  await step("Apps");
  fireEvent.click(q('#dialog input[value="Gmail"]'));

  // Quitting loses everything held in memory. The next launch starts from what was saved.
  window.dispatchEvent(new Event("workspace-changing"));
  dialog().close();
  dialog().replaceChildren();
  const { draw } = await import("../shell/state.js" as string);
  draw();
  await step("Apps");
  expect(q<HTMLInputElement>('#dialog input[value="Gmail"]').checked).toBe(true);

  next();
  await step("Your first agents");
  press("Skip setup");
  await waitFor(() => expect(actions()).toContain("setup.finish"));
  await waitFor(() => expect(localStorage.getItem("setup-" + workspace.actor + "/studio")).toBeNull());

  const { refresh } = await import("../shell/state.js" as string);
  workspace.personal.setup = true;
  changed();
  await refresh();
  expect(dialog().open).toBe(false);
});

it("runs setup again from Settings and only adds what was chosen", async () => {
  sent.length = 0;
  location.hash = "#settings/mercury";
  fireEvent.click(await screen.findByRole("button", { name: "Run setup again" }));
  await step("About you");
  // Closing changes nothing, and setup stays closed.
  press("Close");
  await waitFor(() => expect(dialog().open).toBe(false));
  expect(sent).toEqual([]);

  fireEvent.click(screen.getByRole("button", { name: "Run setup again" }));
  await step("About you");
  next();
  await step("Your company");
  expect(within(dialog()).queryByRole("checkbox")).toBeNull();
  next();
  await step("Here is what I learned");
  next();
  await step("How agents think");
  next();
  await step("Apps");
  next();
  await step("Your first agents");
  fireEvent.click(q('#dialog input[value="Recruiter"]'));
  next();
  await step("Your first task");
  next();
  await waitFor(() => expect(dialog().open).toBe(false));
  expect(actions()).toEqual(["catalog.hire"]);
  expect(body("catalog.hire")).toEqual({ template: "Recruiter" });
  expect(localStorage.getItem("setup-" + workspace.actor + "/studio")).toBeNull();
});

it("finds settings by plain words and opens the first match with Enter", async () => {
  location.hash = "#agents";
  for (const [term, label] of [["dark", "Look"], ["language", "Language"]]) {
    const { box, rows } = await palette(term);
    expect(rows()[0]).toHaveTextContent(label);
    expect(rows()[0]).toHaveTextContent("Appearance");
    expect(rows().at(-1)).toHaveTextContent(`Ask Mercury about “${term}”`);
    fireEvent.keyDown(box, { key: "Enter" });
    await waitFor(() => expect(location.hash).toMatch(/^#settings\/appearance\/\d+$/));
    await waitFor(() => expect(document.activeElement).toHaveTextContent(label));
    location.hash = "#agents";
    await waitFor(() => expect(q(".setting-scroll")).toBeNull());
  }
  expect(actions()).not.toContain("job.send");
});

it("still asks Mercury with Command Enter, and with Enter when nothing matches", async () => {
  for (const [term, keys] of [["dark", { metaKey: true }], ["zzqx nothing like it", {}]] as const) {
    sent.length = 0;
    const { box } = await palette(term);
    fireEvent.keyDown(box, { key: "Enter", ...keys });
    await waitFor(() => expect(body("job.send")).toMatchObject({ prompt: term }));
    await waitFor(() => expect(dialog().open).toBe(false));
  }
});

it("drafts a schedule from a hiring sentence and creates it only when asked", async () => {
  sent.length = 0;
  location.hash = "#agents";
  const { fire } = await import("../shell/ui.js" as string);
  await fire("hire", "");
  fireEvent.input(q("#dialog textarea"), { target: { value: "Chase late invoices every Monday at 9." } });
  next();
  await waitFor(() => expect(q("#dialog [name=schedule]")).not.toBeNull());
  expect(q<HTMLInputElement>("#dialog [name=name]").value).toBe("Chase late invoices");
  expect(q<HTMLTextAreaElement>("#dialog [name=instructions]").value).toBe("Chase late invoices");
  expect(dialog()).toHaveTextContent("Mon · 09:00");
  next();
  await waitFor(() => expect(q("#dialog.schedule-editor")).not.toBeNull());
  expect(body("agent.hire")).not.toHaveProperty("schedule");
  expect(q<HTMLTextAreaElement>("#dialog [name=prompt]").value).toBe("Chase late invoices");
  expect(q<HTMLInputElement>("#dialog [name=at]").value).toBe("09:00");
  expect(q<HTMLSelectElement>("#dialog [name=agent]").value).toBe("new1");
  expect(actions()).not.toContain("schedule.save");
  next();
  await waitFor(() => expect(body("schedule.save")).toMatchObject({ agent: "new1", frequency: "Weekdays", days: [0], at: "09:00" }));
});

it("reads a cadence anywhere in a sentence and proposes none without one", async () => {
  const { findSchedule } = await import("../shell/schedule-language.js" as string);
  expect(findSchedule("Every weekday at 8:30 am, sort my inbox")).toEqual({
    settings: { frequency: "Weekdays", days: [0, 1, 2, 3, 4], at: "08:30" },
    task: "Sort my inbox",
  });
  expect(findSchedule("Sort my inbox every day at 9 p.m.")?.settings.at).toBe("21:00");
  expect(findSchedule("Answer every support ticket")).toBeUndefined();
  expect(findSchedule("Check the site every Monday")).toBeUndefined();
});

const hostile = [
  "| <img src=x onerror=alert(1)> | [x](javascript:alert(1)) |",
  "|:--|--:|",
  '| <script>alert(1)</script> | javascript:alert(1) "><b onclick=x>q</b> |',
  "| a \\| b | https://example.org/page |",
  "",
  "- [ ] <iframe srcdoc=x></iframe>",
  '- [x] **done** `<a href="data:text/html,x">`',
].join("\n");

it("draws tables and task lists, keeping model text inert", async () => {
  const { prose } = await import("../shell/conversation.js" as string);
  const box = document.createElement("div");
  box.innerHTML = prose(hostile);
  expect(box.querySelectorAll("img,script,iframe,b,a,input,[onclick],[onerror]")).toHaveLength(0);
  const table = box.querySelector(".table-scroll table")!;
  expect(table.querySelectorAll("thead th")).toHaveLength(2);
  expect([...table.querySelectorAll("tbody tr")].map((row) => row.querySelectorAll("td").length)).toEqual([2, 2]);
  expect(table.querySelector("th")).toHaveTextContent("<img src=x onerror=alert(1)>");
  expect(table.querySelector("tbody td")).toHaveTextContent("<script>alert(1)</script>");
  expect(table).toHaveTextContent("a | b");
  expect(table.querySelector("td.to-right [data-cmd=open-web]")).toHaveAttribute("data-key", "https://example.org/page");
  expect([...box.querySelectorAll("[data-cmd]")]).toHaveLength(1);
  const tasks = [...box.querySelectorAll("li.task")];
  expect(tasks.map((task) => task.querySelector("[role=img]")!.getAttribute("aria-label"))).toEqual(["To do", "Done"]);
  expect(tasks[0]).toHaveTextContent("<iframe srcdoc=x></iframe>");
  expect(tasks[1].querySelector("strong")).toHaveTextContent("done");
});

it("leaves pipes in ordinary text and code alone", async () => {
  const { prose } = await import("../shell/conversation.js" as string);
  expect(prose("a | b\nnot a rule")).toBe("<p>a | b\nnot a rule</p>");
  expect(prose("Title\n---")).not.toContain("<table");
  expect(prose("```\n| a |\n|---|\n- [ ] x\n```")).toBe("<pre>| a |\n|---|\n- [ ] x</pre>");
  const wide = "|" + " a |".repeat(33) + "\n|" + "---|".repeat(33);
  expect(prose(wide)).not.toContain("<table");
});
