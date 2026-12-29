// Sending to a company from the Mac app: what is shown is what goes, what was cut stays, taking back
// says what it cannot reach, and a workspace moves only after what goes and stays was named.
import { fireEvent, waitFor, within } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it } from "vitest";
import { actions, answers, open } from "./mac";

const acme = { id: "a1", address: "https://mercury.acme.example", name: "mercury.acme.example", person: "robin@acme.example" };
const preview = {
  title: "Offer",
  keys: ["github_token"],
  parts: [],
  whole: null,
  notes: [],
  digest: "d1",
  lines: [
    { n: 1, cut: null, segments: [{ text: "For ", what: null }, { text: "Marie Dupont", what: "name" }] },
    { n: 2, cut: "About health", segments: [{ text: "Private: dentist", what: null }] },
    { n: 3, cut: null, segments: [{ text: "An aside", what: null }] },
  ],
};
const q = <T extends Element = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const press = (name: string | RegExp) => fireEvent.click(within(document.body).getByRole("button", { name }));
const posted = () => actions.filter((a) => a.path.startsWith("company"));

beforeAll(async () => {
  answers.company = { companies: [acme] };
  answers["company/sent"] = { items: [] };
  location.hash = "#settings/workspace";
  await open("main");
}, 60_000);

beforeEach(() => {
  actions.length = 0;
});

it("shows the text, marks what matters, and sends without the lines that were cut", async () => {
  answers["POST company/preview"] = preview;
  answers["company/a1/places"] = { places: [{ id: "w9", name: "Studio", role: "member" }] };
  answers["POST company/a1/send"] = { outcome: "new", waits: true };
  window.dispatchEvent(new CustomEvent("mercury:send-to-company", { detail: { kind: "note", id: "n1" } }));
  const dialog = q("#dialog");
  await waitFor(() => expect(dialog).toHaveTextContent("exactly what leaves this Mac"));
  expect(q("#dialog mark")).toHaveTextContent("Marie Dupont");
  expect(dialog).toHaveTextContent("Cut: About health");
  expect(dialog).toHaveTextContent("An admin there says yes");
  expect(dialog.querySelectorAll("[data-line]")).toHaveLength(2);
  fireEvent.click(dialog.querySelector("[data-line='3']")!);
  fireEvent.submit(dialog.querySelector("form")!);
  await waitFor(() => expect(q("#alerts")).toHaveTextContent("An admin there says yes"));
  expect(posted().at(-1)).toEqual({
    path: "company/a1/send",
    body: { kind: "note", id: "n1", workspace: "", parts: null, cut: [3], digest: "d1", place: "w9", place_name: "Studio", share: "workspace" },
  });
});

it("starts a line unticked that was left out the last time", async () => {
  const lines = preview.lines.map((line) => ({ ...line, left: line.n === 3 }));
  answers["POST company/preview"] = { ...preview, lines };
  window.dispatchEvent(new CustomEvent("mercury:send-to-company", { detail: { kind: "note", id: "n1" } }));
  await waitFor(() => expect(q<HTMLInputElement>("#dialog [data-line='3']").checked).toBe(false));
  expect(q<HTMLInputElement>("#dialog [data-line='1']").checked).toBe(true);
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted().at(-1)).toMatchObject({ path: "company/a1/send", body: { cut: [3] } }));
});

it("lists what left, offers the new version, and says what taking back cannot reach", async () => {
  const item = { from: "f1", place: "w9", placeName: "Studio", name: acme.name, company: "a1", kind: "note", id: "n1",
    workspace: "", parts: null, title: "Offer", share: "workspace", at: 1, gone: false, changed: true };
  answers["company/sent"] = { items: [item] };
  location.hash = "#home";
  await waitFor(() => expect(document.querySelector("[data-cmd=take-back]")).toBeNull());
  location.hash = "#settings/workspace";
  await waitFor(() => expect(q("[data-cmd=send-again]")).toBeTruthy());
  press("Take back Offer");
  await waitFor(() => expect(q("#dialog")).toHaveTextContent("cannot reach: copies"));
  expect(posted()).toEqual([]);
  answers["POST company/a1/take-back"] = { removed: 1 };
  answers["company/sent"] = { items: [] };
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(document.querySelector("[data-cmd=take-back]")).toBeNull());
  expect(posted()).toEqual([{ path: "company/a1/take-back", body: { from: "f1", place: "w9" } }]);
});

it("names what goes and what stays before a workspace moves, and lets it be taken back", async () => {
  answers["company/a1/move/studio"] = { name: "Studio", company: acme.name, goes: [["Notes", 3]], stays: ["Folders of this Mac (1)"] };
  press("Move to " + acme.name);
  await waitFor(() => expect(q("#dialog")).toHaveTextContent("Stays on this Mac"));
  expect(q("#dialog")).toHaveTextContent("Folders of this Mac (1)");
  expect(q("#dialog")).toHaveTextContent("Notes: 3");
  expect(posted()).toEqual([]);
  answers["POST company/a1/move/studio"] = { counts: { records: 3, versions: 0, files: 0 } };
  answers["company/moved"] = { moved: [{ workspace: "studio", name: "Studio", name_of_company: acme.name, address: acme.address, at: 1 }] };
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(document.body).toHaveTextContent("This workspace moved to " + acme.name));
  expect(document.querySelector("[data-cmd=move-workspace]")).toBeNull();
  // Said above the page too, with the way there.
  expect(document.querySelector("#page > .chat-notice")).toHaveTextContent("read only here");
  expect(document.querySelector("#page > .chat-notice [data-cmd=open-company]")).not.toBeNull();
  press("Change it here again");
  answers["company/moved"] = { moved: [] };
  await waitFor(() => expect(q("#dialog")).toHaveTextContent("What moved stays on the server"));
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted().at(-1)).toEqual({ path: "company/moved/studio/back", body: {} }));
});

it("wants a tick of its own for what an agent wrote from a locked note", async () => {
  answers["POST company/preview"] = { ...preview, locked: true };
  answers["POST company/a1/send"] = { outcome: "new", waits: false };
  window.dispatchEvent(new CustomEvent("mercury:send-to-company", { detail: { kind: "file", id: "f9", workspace: "w1" } }));
  await waitFor(() => expect(q("#dialog")).toHaveTextContent("a note that is locked now"));
  const tick = q<HTMLInputElement>("#dialog [name='anyway']");
  expect(tick.checked).toBe(false);
  expect(tick.required).toBe(true);
  fireEvent.click(tick);
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted().at(-1)).toMatchObject({ path: "company/a1/send", body: { anyway: true } }));
});

it("starts where it went last time, says so, and says why a line starts unticked", async () => {
  answers["company/a1/places"] = { places: [{ id: "w9", name: "Studio", role: "member" }, { id: "w2", name: "Lab", role: "member" }] };
  const lines = preview.lines.map((line) => ({ ...line, left: line.n === 3, why: line.n === 3 ? "Looks like a password or key" : null }));
  const before = [{ address: acme.address, place: "w2", placeName: "Lab", share: "private", parts: null, at: 5 }];
  answers["POST company/preview"] = { ...preview, lines, before };
  answers["POST company/a1/send"] = { outcome: "same", waits: false };
  window.dispatchEvent(new CustomEvent("mercury:send-to-company", { detail: { kind: "note", id: "n1" } }));
  await waitFor(() => expect(q("#dialog")).toHaveTextContent("Sent already to Lab at mercury.acme.example, only you"));
  expect(q("#dialog")).toHaveTextContent("Looks like a password or key");
  expect(q<HTMLSelectElement>("#dialog [name='place']").value).toBe("w2");
  expect(q<HTMLSelectElement>("#dialog [name='share']").value).toBe("private");
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted().at(-1)).toMatchObject({ body: { place: "w2", place_name: "Lab", share: "private", cut: [3] } }));
});

it("does not call a whole file exactly what was shown", async () => {
  answers["POST company/preview"] = { ...preview, whole: { name: "memo.docx", size: 2000 },
    notes: ["Comments, hidden text and properties of this file go too, and were not checked."] };
  window.dispatchEvent(new CustomEvent("mercury:send-to-company", { detail: { kind: "file", id: "f9", workspace: "w1" } }));
  await waitFor(() => expect(q("#dialog")).toHaveTextContent("The whole file goes"));
  expect(q("#dialog")).not.toHaveTextContent("exactly what leaves");
  expect(q("#dialog")).toHaveTextContent("were not checked");
});
