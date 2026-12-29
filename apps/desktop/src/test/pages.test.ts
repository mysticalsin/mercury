/// <reference types="vite/client" />
// Pages, folders, templates and kept files, drawn by the real shell.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterAll, beforeAll, beforeEach, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

const catalog = { discoveryRules: {}, agents: [], teams: [], skills: {}, apps: [], areas: {}, faces: [],
  kinds: ["Pages", "Images", "Video", "Audio", "Documents", "Text and code", "Other"] };
const me = fixture.workspace.actor;
let connections: object[] = [];
const posted: [string, any][] = [];
let data: any;
const now = () => Date.now();
const record = (kind: string, id: string, more: object = {}) => ({
  kind, id, workspace: "studio", owner: me, scope: "private", version: 1,
  created: now() - 1000, updated: now() - 1000, ...more,
});
const file = (id: string, type: string, more: object = {}) =>
  record("artifact", id, { name: id, type, text: "", size: 10, mime: "text/plain", ...more });
let previewed: object = {};
let asked = "";
// The list of a workspace never carries the words of a file.
const listed = () => ({ ...data, entries: data.entries.map(({ text: _, ...e }: any) => e.kind === "artifact" ? e : { ...e, text: _ }) });

function answer(path: string, body?: any): unknown {
  if (body !== undefined) {
    const op = path.replace("w/studio/action/", "");
    posted.push([op, body]);
    // What is stored changes, so the page sees the version it made.
    const stored = data.entries.find((e: any) => e.id === body.id);
    if (stored && (op === "artifact.edit" || op === "artifact.template")) {
      const { id: _, version: __, on, ...words } = body;
      Object.assign(stored, words, op === "artifact.template" ? { template: on } : {},
        { version: stored.version + 1 });
      data.revision += 1;
      return { ...stored };
    }
    return { id: "made", version: (body.version ?? 0) + 1 };
  }
  if (path === "catalog") return catalog;
  if (path === "models") return { status: "ready", enabled: true, available: [], missing: [], models: ["Local tools"] };
  if (path === "session") return fixture.session;
  if (path === "apps") return { apps: [], onDeviceOnly: false };
  if (path === "connections") return { connections, pending: [], onDeviceOnly: false };
  if (path === "w/studio") return listed();
  if (path === "w/studio/revision") return { workspace: data.revision, user: data.userRevision, listener: 1 };
  if (path.startsWith("w/studio/preview/")) return (asked = path, previewed);
  if (path.startsWith("w/studio/item/")) return data.entries.find((e: any) => e.id === path.split("/").at(-1));
}

let refresh: (session?: boolean) => Promise<void>;
const q = <T extends HTMLElement = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const main = () => within(q("#app"));
const dialog = () => within(q("#dialog"));
// A command runs one turn after its click.
const click = (el: Element) => new Promise((resolve) => { fireEvent.click(el); setTimeout(resolve, 0); });
const press = (name: string | RegExp, scope = main()) => click(scope.getByRole("button", { name }));
const text = (el: Element) => el.textContent!.replace(/\s+/g, " ").trim();

/** Puts these records in the workspace and opens the page. */
async function go(route: string, records: object[] = [], more: object = {}) {
  Object.assign(data, more, { revision: data.revision + 1 });
  data.entries = [...structuredClone(fixture.workspace.entries), ...records];
  if (location.hash === "#" + route) window.dispatchEvent(new HashChangeEvent("hashchange"));
  else {
    // The browser announces the change later, and that closes dialogs.
    const moved = new Promise((resolve) => window.addEventListener("hashchange", resolve, { once: true }));
    location.hash = "#" + route;
    await moved;
  }
  await refresh();
}

beforeAll(async () => {
  data = structuredClone(fixture.workspace);
  document.body.innerHTML = page.split("<body>")[1].split("<script")[0];
  vi.stubGlobal("EventSource", class extends EventTarget { close() {} });
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    const body = answer(url.replace("/api/", ""), init?.body ? JSON.parse(String(init.body)) : undefined);
    return body ? Response.json(body) : Response.json({ detail: "Not here." }, { status: 404 });
  });
  // No polling: each test loads what it set up.
  const every = globalThis.setInterval;
  vi.stubGlobal("setInterval", (run: () => void, ms: number) => (ms === 380 ? 0 : every(run, ms)));
  location.hash = "#canvas";
  await import("../shell/main.js");
  refresh = (await import("../shell/state.js")).refresh as never;
  await waitFor(() => screen.getByRole("navigation", { name: "Main" }));
}, 60_000);

beforeEach(async () => {
  vi.useRealTimers();
  posted.length = 0;
  connections = [];
  const box = q<HTMLDialogElement>("#dialog");
  box.open = false;
  box.replaceChildren();
  document.querySelector("#popover")?.remove();
  data = { ...structuredClone(fixture.workspace), revision: data.revision };
});
afterAll(() => vi.unstubAllGlobals());

const sent = () => posted.filter(([op]) => op !== "settings");
const field = () => q<HTMLTextAreaElement>(".block-field");

it("asks what a new page is: a document, a table or one of your templates", async () => {
  await go("artifacts", [file("Weekly", "Pages", { template: true, text: "# Week" })]);
  await press("More");
  await click(screen.getByRole("menuitem", { name: "New page" }));
  for (const name of ["Document", "Table", "Weekly"])
    expect(dialog().getByRole("button", { name })).toBeInTheDocument();
  await press("Weekly", dialog());
  fireEvent.change(dialog().getByLabelText("Name"), { target: { value: "Week 2" } });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(sent()[0]).toEqual(["artifact.create",
    { name: "Week 2", text: "# Week", working: false, agent: "", room: "", scope: "private", type: "Pages" }]));
});

it("edits a page in blocks, keeps unsaved words and saves against the version seen", async () => {
  const note = file("note", "Pages", { text: "# Plan\n\nold\n", version: 3 });
  await go("pages/note", [note]);
  await waitFor(() => expect(q(".block-view h1")).toHaveTextContent("Plan"));
  expect(main().getByRole("button", { name: "Save" })).toBeDisabled();
  fireEvent.click(document.querySelectorAll(".block-view")[1]);
  fireEvent.input(field(), { target: { value: "new" } });
  expect(q(".page-state")).toHaveTextContent("Not saved");
  // A redraw keeps the field, and leaving the page keeps the words.
  await go("pages/note", [note]);
  expect(field().value).toBe("new");
  await go("artifacts", [note]);
  await go("pages/note", [{ ...note, version: 4, text: "# Plan\n\ntheirs\n" }]);
  await waitFor(() => expect(q(".page-conflict")).toHaveTextContent("nothing was overwritten"));
  expect(main().getByRole("button", { name: "Save" })).toBeDisabled();
  await press("Save mine as a copy");
  await waitFor(() => expect(sent()[0]).toEqual(["artifact.create",
    { name: "note (my copy)", text: "# Plan\n\nnew\n", type: "Pages" }]));
});

it("saves a page with its version", async () => {
  await go("pages/memo", [file("memo", "Pages", { text: "a\n", version: 7 })]);
  await waitFor(() => expect(q(".block-view")).toBeInTheDocument());
  fireEvent.click(q(".block-view"));
  fireEvent.input(field(), { target: { value: "b" } });
  await press("Save");
  await waitFor(() => expect(sent()[0]).toEqual(["artifact.edit",
    { id: "memo", version: 7, name: "memo", text: "b\n", working: false }]));
});

it("opens a table page as cells and offers values as CSV", async () => {
  await go("pages/costs", [file("costs", "Pages", { text: "2,=A1*3\n", table: { widths: [], heading: true } })]);
  await waitFor(() => expect(q('td[data-r="0"][data-c="1"]')).toHaveTextContent("6"));
  await press(/Export/);
  expect([...document.querySelectorAll("#popover button")].map(text)).toEqual(["CSV, values only"]);
  const excel = within(q("#popover")).getByRole("link", { name: "Excel, with formulas" });
  expect(excel.getAttribute("href")).toContain("fmt=xlsx");
});

it("keeps what a speaker says folded away on a slide", async () => {
  await go("pages/deck", [file("deck", "Pages", { text: "#!slides\n# One\n\n```notes\nSay <hello>.\n```\n", version: 1 })]);
  await waitFor(() => expect(q(".slides details.deck-notes")).toBeInTheDocument());
  expect(q(".deck-notes summary").textContent).toBe("Speaker notes");
  expect(q(".deck-notes p").textContent).toBe("Say <hello>.");
  expect(q<HTMLDetailsElement>(".deck-notes").open).toBe(false);
});

it("turns a Word or CSV file into a page that can be edited", async () => {
  previewed = { kind: "word", blocks: [["h2", "Terms"], ["bullet", "one"], ["bullet", "two"], ["table", [["a"], ["1"]]]] };
  const word = file("offer.docx", "Documents", { uploaded: true, fileFormat: "docx" });
  await go("artifacts", [word]);
  await click(q('[data-cmd="preview"][data-key="offer.docx"]'));
  await waitFor(() => expect(q("#dialog-title").textContent).toBe("offer.docx"));
  await press("Make an editable page", dialog());
  await waitFor(() => expect(sent()[0][1]).toMatchObject({ name: "offer", type: "Pages",
    text: "# Terms\n\n- one\n- two\n\n| a |\n| --- |\n| 1 |\n" }));
  posted.length = 0;
  const csv = file("rows.csv", "Text and code", { uploaded: true, fileFormat: "csv", text: "a,=1+1\n" });
  await go("artifacts", [csv]);
  await click(q('[data-cmd="preview"][data-key="rows.csv"]'));
  await waitFor(() => expect(q("#dialog-title").textContent).toBe("rows.csv"));
  await press("Make an editable table", dialog());
  await waitFor(() => expect(sent()[0][1]).toMatchObject({ name: "rows", text: "a,'=1+1\n", table: { heading: true } }));
});

it("says a file of an unknown kind is only kept, and offers no agent for it", async () => {
  await go("artifacts", [file("model.step", "Other", { uploaded: true, notice: "Mercury only keeps it." })]);
  await click(q('[data-cmd="preview"][data-key="model.step"]'));
  await waitFor(() => expect(q("#dialog")).toHaveTextContent("Mercury only keeps it."));
  expect(dialog().getByRole("link", { name: /Download/ })).toBeInTheDocument();
  expect(dialog().queryByRole("button", { name: /Ask Mercury|Add to Brain/ })).toBeNull();
});

it("orders pages in folders, by menu and by drag", async () => {
  const records = [file("plan", "Pages"), file("other", "Pages"),
    record("pageFolder", "f1", { name: "Clients", parent: "", pages: ["plan"] }),
    record("pageFolder", "f2", { name: "Acme", parent: "f1", pages: [] })];
  await go("artifacts", records);
  await press("Clients");
  await waitFor(() => expect([...document.querySelectorAll(".file-tile b")].map(text)).toEqual(["plan"]));
  await press("Folder actions: Acme");
  await click(screen.getByRole("menuitem", { name: "Delete folder" }));
  expect(q("#dialog")).toHaveTextContent("Nothing in it is deleted.");
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(sent()[0]).toEqual(["pagefolder.delete", { id: "f2", version: 1 }]));
  posted.length = 0;
  const carried = new Map<string, string>();
  const dataTransfer = { setData: (k: string, v: string) => carried.set(k, v), getData: (k: string) => carried.get(k) ?? "",
    get types() { return [...carried.keys()]; } };
  await press("Clients");
  await go("artifacts", records);
  fireEvent.dragStart(q('[data-page-id="other"]'), { dataTransfer });
  fireEvent.drop(q('[data-pfolder="f2"]'), { dataTransfer });
  await waitFor(() => expect(sent()[0]).toEqual(["pagefolder.put", { page: "other", folder: "f2" }]));
});

it("offers Keep in Files for a document an agent changed, not for code", async () => {
  const job = record("job", "j1", { thread: "main", agent: "mercury", agentName: "Mercury", status: "completed",
    prompt: "Write it", result: "Done", steps: [], attachments: [], citations: [], wait: "", permission: "Ask me first" });
  const change = (id: string, target: string) =>
    record("change", id, { job: "j1", thread: "main", target, status: "done" });
  await go("agents/mercury", [job, change("c1", "/p/report.md"), change("c2", "/p/build.rs")]);
  await waitFor(() => expect(main().getAllByRole("button", { name: "Keep in Files" })).toHaveLength(1));
  await press("Keep in Files");
  await waitFor(() => expect(sent()[0]).toEqual(["change.keep", { id: "c1" }]));
});

it("keeps words typed while saving, and drops them only when told to", async () => {
  const note = file("draft", "Pages", { text: "a\n", version: 7 });
  await go("pages/draft", [note]);
  await waitFor(() => expect(q(".block-view")).toBeInTheDocument());
  fireEvent.click(q(".block-view"));
  fireEvent.input(field(), { target: { value: "b" } });
  fireEvent.click(main().getByRole("button", { name: "Save" }));
  // The save has taken the words as they are by now.
  await null;
  fireEvent.input(field(), { target: { value: "c" } });
  await waitFor(() => expect(sent()).toHaveLength(1));
  await go("artifacts", [note]);
  await go("pages/draft", [{ ...note, version: 8, text: "b\n" }]);
  await waitFor(() => expect(q(".block-view")).toHaveTextContent("c"));
  expect(document.querySelector(".page-conflict")).toBeNull();
  await go("artifacts", [note]);
  await go("pages/draft", [{ ...note, version: 9, text: "theirs\n" }]);
  await waitFor(() => expect(q(".page-conflict")).toBeInTheDocument());
  await press("Discard my text");
  await waitFor(() => expect(q(".block-view")).toHaveTextContent("theirs"));
});

it("keeps the cursor, undo and scroll place when a page is saved or marked as a template", async () => {
  await go("pages/long", [file("long", "Pages", { text: "one\n\ntwo\n", version: 2 })]);
  await waitFor(() => expect(document.querySelectorAll(".block-view")).toHaveLength(2));
  const editor = q(".block-editor"), paper = q(".page-paper");
  const button = (name: string) => main().getByRole("button", { name });
  // Nothing was changed yet, so there is nothing to undo or redo.
  expect(button("Undo")).toBeDisabled();
  expect(button("Redo")).toBeDisabled();
  let top = 300;
  Object.defineProperty(paper, "scrollTop", { get: () => top, set: (v) => { top = v; }, configurable: true });
  fireEvent.scroll(paper);
  fireEvent.click(document.querySelectorAll(".block-view")[1]);
  fireEvent(field(), new InputEvent("beforeinput", { bubbles: true }));
  fireEvent.input(field(), { target: { value: "new" } });
  expect(button("Undo")).toBeEnabled();
  field().focus();
  top = 0;
  fireEvent.keyDown(field(), { key: "s", metaKey: true });
  await waitFor(() => expect(main().getByText("Version 3", { selector: "small" })).toBeInTheDocument());
  await waitFor(() => expect(q(".page-state")).toHaveTextContent(""));
  expect(q(".block-editor")).toBe(editor);
  expect(document.activeElement).toBe(field());
  expect(top).toBe(300);
  fireEvent.keyDown(field(), { key: "z", metaKey: true });
  expect(field().value).toBe("two");
  expect(q(".page-state")).toHaveTextContent("Not saved");
  expect(button("Redo")).toBeEnabled();
  // Marking it as a template is not somebody else's change.
  await press("Save as template");
  await waitFor(() => expect(main().getByRole("button", { name: "Remove from templates" })).toBeInTheDocument());
  await waitFor(() => expect(main().getByRole("button", { name: "Save" })).toBeEnabled());
  expect(q(".block-editor")).toBe(editor);
  expect(document.querySelector(".page-conflict")).toBeNull();
  posted.length = 0;
  await press("Save");
  await waitFor(() => expect(sent()[0][1]).toMatchObject({ version: 4, text: "one\n\ntwo\n" }));
});

it("keeps unsaved words through a workspace switch and a restart, against a newer version with the same words", async () => {
  const note = file("kept", "Pages", { text: "a\n", version: 2 });
  await go("pages/kept", [note]);
  await waitFor(() => expect(q(".block-view")).toBeInTheDocument());
  fireEvent.click(q(".block-view"));
  fireEvent.input(field(), { target: { value: "mine" } });
  window.dispatchEvent(new Event("workspace-changing"));
  const stored = Object.keys(localStorage).filter((k) => k.startsWith("mercury.pageDraft/"));
  expect(stored.filter((k) => k.endsWith("|kept"))).toHaveLength(1);
  await go("artifacts", [note]);
  await go("pages/kept", [{ ...note, version: 3, template: true }]);
  await waitFor(() => expect(q(".block-view")).toHaveTextContent("mine"));
  expect(document.querySelector(".page-conflict")).toBeNull();
  expect(main().getByRole("button", { name: "Save" })).toBeEnabled();
});

it("lets a page be marked as a working file, and keeps the source editor for slides", async () => {
  await go("pages/own", [file("own", "Pages", { text: "a\n", version: 1 })]);
  await waitFor(() => expect(q(".block-view")).toBeInTheDocument());
  await click(main().getByLabelText("Working file"));
  await press("Save");
  await waitFor(() => expect(sent()[0][1]).toMatchObject({ id: "own", working: true, text: "a\n" }));
  await go("pages/talk", [file("talk", "Pages", { text: "#!slides\n# One\n" })]);
  await waitFor(() => expect(q(".slides")).toBeInTheDocument());
  await press("Edit");
  await waitFor(() => expect(dialog().getByLabelText("Page content")).toHaveValue("#!slides\n# One\n"));
});

it("brings the values of an Excel sheet over, each row where it was", async () => {
  previewed = { kind: "grid", count: 1, width: 2, clipped: false, rows: [[1, ["2", "a"]], [3, ["2"]]] };
  await go("artifacts", [file("sum.xlsx", "Documents", { uploaded: true, fileFormat: "xlsx" })]);
  await click(q('[data-cmd="preview"][data-key="sum.xlsx"]'));
  await waitFor(() => expect(q("#dialog-title").textContent).toBe("sum.xlsx"));
  posted.length = 0;
  await press("Make an editable table", dialog());
  await waitFor(() => expect(sent()[0][1]).toMatchObject({ text: "2,a\n,\n2,\n" }));
  expect(asked).toContain("values=true");
});
