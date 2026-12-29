// Files, as a person uses them in Artifacts: drawn by the real shell.
import { fireEvent, waitFor } from "@testing-library/react";
import { afterAll, beforeAll, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

const me = fixture.workspace.actor;
const record = (id: string, more: object = {}) => ({
  kind: "artifact", id, workspace: "studio", owner: me, scope: "private", version: 3, created: 1, updated: 1, size: 4,
  name: id, room: "", agent: "", maker: "", job: "", ...more,
});
const offer = record("offer.docx", { type: "Documents", uploaded: true, mime: "application/x" });
const plan = record("Plan", { type: "Pages", uploaded: false });
const now = "# Plan\n\nBudget is **120**.\n\nSame line.";
const history = [{ version: 2, saved: 1, actor: me, values: { name: "Plan", text: "# Plan\n\nBudget is **90**.\n\nSame line." } },
  { version: 1, values: { name: "Plan", text: "Old" } }];

function answer(path: string): unknown {
  if (path === "session") return fixture.session;
  if (path === "w/studio") return { ...fixture.workspace, entries: [...fixture.workspace.entries, offer, plan] };
  if (path === "w/studio/revision") return { workspace: fixture.workspace.revision, user: fixture.workspace.userRevision, listener: 1 };
  if (path === "catalog") return { agents: [], teams: [], skills: {}, apps: [], discoveryRules: {}, areas: [],
    kinds: ["Pages", "Documents"], faces: ["orbit"] };
  if (path === "models") return { status: "ready", enabled: true, available: [], missing: [], models: ["Local tools"] };
  if (path === "w/studio/item/offer.docx") return { ...offer, text: "Offer" };
  if (path === "w/studio/item/Plan") return { ...plan, text: now };
  if (path === "w/studio/history/Plan") return history;
  return undefined;
}

const q = <T extends HTMLElement = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const click = (selector: string) => new Promise((done) => { fireEvent.click(q(selector)); setTimeout(done, 0); });

beforeAll(async () => {
  document.body.innerHTML = page.split("<body>")[1].split("<script")[0];
  vi.stubGlobal("EventSource", class extends EventTarget { close() {} });
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    const path = url.replace("/api/", "").split("?")[0];
    if (path === "w/studio/upload") {
      const file = (init!.body as FormData).get("file") as File;
      return file.size ? Response.json({ id: file.name }) : Response.json({ detail: "Choose a nonempty file." }, { status: 422 });
    }
    const body = answer(path);
    return body ? Response.json(body) : Response.json({ detail: "Not here." }, { status: 404 });
  });
  location.hash = "#artifacts";
  await import("../shell/main.js" as string);
  await waitFor(() => expect(q('[data-cmd="preview"][data-key="Plan"]')).toBeTruthy());
}, 60_000);
afterAll(() => vi.unstubAllGlobals());

it("uploads the good files and names each one that was refused", async () => {
  await click('[data-cmd="file-menu"][data-key="more"]');
  await click('[data-cmd="upload-files"]');
  const files = [new File(["a"], "first.txt"), new File([], "empty.txt"), new File(["b"], "last.txt")];
  fireEvent.change(q('#dialog [name="files"]'), { target: { files } });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(q("#dialog .refused-files")).toHaveTextContent("2 added. 1 refused:"));
  expect(q("#dialog .refused-files")).toHaveTextContent("empty.txt: Choose a nonempty file.");
  q<HTMLDialogElement>("#dialog").close();
});

it("lets any file go into a folder and change who sees it, as a page does", async () => {
  await click('[data-cmd="preview"][data-key="offer.docx"]');
  await waitFor(() => expect(q('#dialog [data-cmd="file-sharing"]')).toBeTruthy());
  expect(q('#dialog [data-cmd="page-move"]')).toBeTruthy();
  await click('#dialog [data-cmd="file-sharing"]');
  expect(q("#popover").textContent).toContain("Everyone in the workspace");
  expect(q("#popover").getAttribute("aria-label")).toBe("Who can see this file?");
  q<HTMLDialogElement>("#dialog").close();
});

it("shows what changed since an earlier version, and says nothing it does not know", async () => {
  await click('[data-cmd="preview"][data-key="Plan"]');
  await waitFor(() => expect(q('#dialog [data-cmd="history"]')).toBeTruthy());
  await click('#dialog [data-cmd="history"]');
  await waitFor(() => expect(document.querySelectorAll("#dialog .revision")).toHaveLength(2));
  const [first, unknown] = document.querySelectorAll("#dialog .revision");
  expect(first.querySelector(".removed")).toHaveTextContent("Budget is 90.");
  expect(first.querySelector(".added")).toHaveTextContent("Budget is 120.");
  expect(first.textContent).not.toContain("**");
  expect(unknown.querySelector("summary")!.textContent).toBe("Plan · v1");
});
