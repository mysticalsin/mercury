/// <reference types="vite/client" />
import { fireEvent, waitFor, within } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

class Stream extends EventTarget {
  static CLOSED = 2;
  readyState = 0;
  close() {}
}

const { workspace } = structuredClone(fixture) as any;
const entries = workspace.entries as Record<string, any>[];
const session = structuredClone(fixture.session) as any;
const specialist = (name: string, group: string, apps: string[] = []) =>
  ({ name, group, face: "star", title: "Specialist", purpose: name + " work.", apps });
const catalog = {
  discoveryRules: [],
  agents: [specialist("Research partner", "Operations"), specialist("Recruiter", "People and support"),
    specialist("Collections", "Money", ["Gmail"])],
  teams: [],
  skills: [],
  apps: [{ name: "Gmail", category: "Email" }, { name: "Slack", category: "Messaging & social" }],
  areas: {},
  kinds: [],
  faces: ["star"],
};
let available = ["Local tools"];
const modelMode = "on_device_only";
const sent: [string, any][] = [];
const actions = () => sent.map(([name]) => name);
const body = (name: string) => sent.find(([sentName]) => sentName === name)?.[1];
const main = () => entries.find((e) => e.kind === "thread" && e.type === "main")!;

function act(name: string, data: any) {
  sent.push([name, data]);
  if (name === "setup.finish") {
    workspace.personal.setup = true;
    if (data.apps?.length) {
      entries.push({ kind: "welcome", id: "welcome1", version: 1, owner: workspace.actor, site: "", agents: [], apps: data.apps });
    }
  }
  if (name === "setup.next") {
    const card = entries.find((e) => e.id === "welcome1")!;
    card.apps = card.apps.slice(1);
    card.version += 1;
  }
  workspace.revision += 1;
  return {};
}

const q = <T extends Element = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const dialog = () => q<HTMLDialogElement>("#dialog");
const step = (title: string) => waitFor(() => expect(q("#dialog.first-run h2")).toHaveTextContent(title));
const press = (name: string | RegExp) => fireEvent.click(within(dialog()).getByRole("button", { name }));
const next = () => fireEvent.submit(q("#dialog form"));
const tick = (value: string) => fireEvent.click(q(`#dialog input[value="${value}"]`));
const escape = () => fireEvent.keyDown(q("#dialog form"), { key: "Escape" });

/** A new person in this workspace, as after a first sign in. */
async function firstVisit() {
  const { refresh, draw, s } = await import("../shell/state.js" as string);
  window.dispatchEvent(new Event("workspace-changing"));
  localStorage.clear();
  sessionStorage.clear();
  s.drafts.clear();
  dialog().close();
  dialog().replaceChildren();
  sent.length = 0;
  workspace.personal.setup = false;
  workspace.revision += 1;
  await refresh();
  draw();
  await step("How agents think");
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
    if (path === "models") return Response.json({ status: "ready", models: available });
    if (path === "health") return Response.json({ workspacePath: "/Users/someone/Mercury" });
    if (path === "privacy") return Response.json({ modelMode, managed: false });
    if (path === "hover") return Response.json({ enabled: false });
    if (path === "w/studio") return Response.json(structuredClone(workspace));
    if (path === "w/studio/revision") {
      return Response.json({ workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 });
    }
    if (path.startsWith("w/studio/action/")) {
      return Response.json(act(path.split("/").at(-1)!, JSON.parse(String(init?.body))));
    }
    return Response.json({ detail: "Not here." }, { status: 404 });
  });
  Element.prototype.scrollIntoView = () => {};
  workspace.personal.setup = false;
  location.hash = "#agents";
  await import("../shell/main.js" as string);
  await step("How agents think");
}, 60_000);

it("says what each way of thinking needs and looks again when asked", async () => {
  expect(dialog()).toHaveTextContent("1 of 7");
  expect(dialog().querySelector("img[src='/mark.svg']")).not.toBeNull();
  expect(q<HTMLInputElement>('#dialog input[value="Local tools"]').checked).toBe(true);
  expect(dialog().querySelectorAll("input:disabled")).toHaveLength(0);
  expect(dialog()).toHaveTextContent(/Ollama or LM Studio.*Not found/);
  expect(dialog()).toHaveTextContent("press Check again");
  expect(dialog()).toHaveTextContent("Mind, Models");
  expect(dialog()).toHaveTextContent(/Claude or ChatGPT plan.*Mercury cannot use these plans yet/);

  available = ["Local tools", "Ollama · small:1b", "Anthropic · claude"];
  press("Check again");
  await waitFor(() => expect(q('#dialog input[value="Ollama · small:1b"]')).not.toBeNull());
  expect(dialog()).not.toHaveTextContent("Not found");
  expect(q('#dialog input[value="Anthropic · claude"]').closest("label")).toHaveTextContent("leave this computer");
  available = ["Local tools"];
  press("Check again");
  await waitFor(() => expect(q('#dialog input[value="Ollama · small:1b"]')).toBeNull());
});

it("says where notes live and what is off before anything is read", async () => {
  next();
  await step("This computer");
  await waitFor(() => expect(dialog()).toHaveTextContent("/Users/someone/Mercury"));
  expect(dialog()).toHaveTextContent("Nothing has been read");
  await waitFor(() => expect(q('#dialog [data-off="Hover"]')).toHaveTextContent("Off"));
  for (const name of ["Dictation", "Changing files"]) {
    expect(q(`#dialog [data-off="${name}"] .first-state`)).toHaveTextContent("Off");
  }
  await waitFor(() => expect(dialog()).toHaveTextContent("agents cannot browse or read websites"));
  expect(dialog()).toHaveTextContent("Mind, Connections, Models");
  expect(sent).toEqual([]);
});

it("suggests first agents for the chosen kinds of work, which can be accepted or skipped", async () => {
  next();
  await step("Your workspace");
  next();
  await step("Apps");
  tick("Gmail");
  tick("Slack");
  next();
  await step("Your work");
  tick("People and support");
  next();
  await step("Your first agents");
  const names = [...dialog().querySelectorAll<HTMLInputElement>("[name=templates]")].map((input) => input.value);
  expect(names).toEqual(["Recruiter", "Collections", "Research partner"]);
  expect(q('#dialog input[value="Recruiter"]').closest("label")).toHaveTextContent("Suggested for your work");
  expect(q('#dialog input[value="Research partner"]').closest("label")).not.toHaveTextContent("Suggested");
  expect([...dialog().querySelectorAll("input:checked")]).toEqual([]);
});

it("keeps an edited first task across a quit and only leaves it in the chat", async () => {
  next();
  await step("Your first task");
  const task = () => q<HTMLTextAreaElement>("#dialog textarea");
  expect(task().value).toMatch(/^\/draft /);
  expect(dialog()).toHaveTextContent("No AI model is chosen");
  expect(dialog()).toHaveTextContent("Choosing Gmail, Slack here connects nothing");
  expect(dialog()).toHaveTextContent("No files or notes are attached");
  expect(dialog()).toHaveTextContent("Nothing is sent");
  fireEvent.input(task(), { target: { value: "/draft Hello | From me" } });

  window.dispatchEvent(new Event("workspace-changing"));
  dialog().close();
  dialog().replaceChildren();
  const { draw } = await import("../shell/state.js" as string);
  draw();
  await step("Your first task");
  expect(task().value).toBe("/draft Hello | From me");

  press("Finish");
  await waitFor(() => expect(dialog().open).toBe(false));
  await waitFor(() => expect(q<HTMLTextAreaElement>(`.composer[data-thread="${main().id}"] textarea`).value)
    .toBe("/draft Hello | From me"));
  expect(actions()).toEqual(["setup.finish"]);
  expect(body("setup.finish")).toMatchObject({ apps: ["Gmail", "Slack"], templates: [], readSite: false,
    zone: Intl.DateTimeFormat().resolvedOptions().timeZone });
});

it("returns to each chosen app in Mercury's chat, one at a time", async () => {
  const card = () => q(".welcome-card");
  await waitFor(() => expect(card()).toHaveTextContent("Gmail"));
  expect(card()).not.toHaveTextContent("Slack");
  // The chat opens with who Mercury is, when it was made and a first message.
  expect(q(".intro h2")).toHaveTextContent("Mercury");
  expect(q(".intro")).toHaveTextContent("Made by");
  expect(q(".day")).not.toBeNull();
  fireEvent.click(within(card()).getByRole("button", { name: "Next" }));
  await waitFor(() => expect(card()).toHaveTextContent("Slack"));
});

it("skips one step, and Escape leaves setup without choosing anything", async () => {
  await firstVisit();
  next();
  await step("This computer");
  next();
  await step("Your workspace");
  fireEvent.input(q("#dialog [name=website]"), { target: { value: "https://example.org" } });
  press("Skip for now");
  await step("Apps");
  press(/Back/);
  await step("Your workspace");
  expect(q<HTMLInputElement>("#dialog [name=website]").value).toBe("");
  escape();
  await waitFor(() => expect(dialog().open).toBe(false));
  expect(sent).toEqual([["setup.finish", {}]]);
  expect(q<HTMLTextAreaElement>(`.composer[data-thread="${main().id}"] textarea`).value).toBe("");
});

it("shows a teammate who joins only what applies to them", async () => {
  workspace.admin = false;
  await firstVisit();
  expect(dialog()).toHaveTextContent("1 of 6");
  next();
  await step("This computer");
  next();
  await step("Apps");
  escape();
  await waitFor(() => expect(dialog().open).toBe(false));
  workspace.admin = true;
});

it("names the app a first task cannot reach and starts nothing", async () => {
  sent.length = 0;
  const lead = entries.find((e) => e.kind === "agent")!;
  const agent = { ...lead, id: "c".repeat(32), lead: false, name: "Collections", template: "Collections",
    tools: ["Attachments", "Brain", "Drafts"], setup: "" };
  entries.push(agent, { ...main(), id: "d".repeat(32), target: agent.id, firstJob: "Collections" });
  workspace.revision += 1;
  const { refresh, navigate } = await import("../shell/state.js" as string);
  await refresh();
  navigate("agents/" + agent.id);
  await waitFor(() => expect(q(".first-job")).toHaveTextContent("Uses Gmail once connected and allowed for this agent."));
  fireEvent.click(within(q(".first-job")).getByRole("button", { name: "Use prompt" }));
  await waitFor(() => expect(q<HTMLTextAreaElement>(`.composer[data-thread="${"d".repeat(32)}"] textarea`).value).toBe("/collections"));
  expect(sent).toEqual([]);
});

it("says on the website step that pages cannot be read, and how to change that", async () => {
  session.capabilities.anySite = true;
  await firstVisit();
  next();
  await step("This computer");
  next();
  await step("Your workspace");
  const url = q<HTMLInputElement>('#dialog input[name="website"]');
  const read = q<HTMLInputElement>('#dialog input[name="readSite"]');
  fireEvent.input(url, { target: { value: "https://example.org" } });
  await waitFor(() => expect(q("#dialog .first-site")).toHaveTextContent("Mind, Connections, Models"));
  expect(read.disabled).toBe(true);
  session.capabilities.anySite = false;
});
