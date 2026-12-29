// Notes in step, from a company's row in Settings: what is in step, what waits, and choosing a folder.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it } from "vitest";
import { actions, answers, open } from "./mac";

const acme = { id: "a1", address: "https://mercury.acme.example", name: "mercury.acme.example", person: "robin@acme.example" };
const nothing = { here: [] as string[], there: [] as string[] };
const folder = (more: object) => ({ folder: "Projects", since: null, last: null, problem: null, waiting: nothing, copies: [], skipped: {}, files: 0, stays: [], ...more });
const page = (folders: object[], more: object = {}) => ({ name: acme.name, folders, here: ["Notes", "Projects"], there: ["Shared"], there_problem: null, keep: [], keepable: [], ...more });
const q = <T extends Element = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const dialog = () => q("#dialog");
const press = (name: string | RegExp, within_ = dialog()) => fireEvent.click(within(within_).getByRole("button", { name }));
const posted = () => actions.filter((a) => a.path.startsWith("company/a1/step"));
const shown = async (answer: object) => {
  answers["company/a1/step"] = answer;
  fireEvent.click(await screen.findByRole("button", { name: "Notes in step with mercury.acme.example" }));
  await waitFor(() => expect(dialog()).toHaveTextContent("Notes in step with mercury.acme.example"));
};

beforeAll(async () => {
  answers.company = { companies: [acme] };
  location.hash = "#settings/workspace";
  await open("main");
  await screen.findByRole("button", { name: "Notes in step with mercury.acme.example" });
}, 60_000);

beforeEach(() => {
  actions.length = 0;
  dialog().querySelector<HTMLButtonElement>('[data-cmd="dismiss"]')?.click();
});

it("chooses nothing by itself, offers the folders of both sides and asks before it sends one", async () => {
  await shown(page([]));
  expect(dialog()).toHaveTextContent("Nothing is sent for a folder until you choose it");
  expect([...dialog().querySelectorAll("#step-folders option")].map((o) => o.getAttribute("value"))).toEqual(["Notes", "Projects", "Shared"]);
  expect(within(dialog()).queryByRole("button", { name: "Check now" })).toBeNull();
  fireEvent.input(within(dialog()).getByLabelText("Folder to keep in step"), { target: { value: "Projects" } });
  press("Keep in step…");
  await waitFor(() => expect(dialog()).toHaveTextContent("Its files are sent to mercury.acme.example"));
  expect(posted()).toEqual([]);
  answers["POST company/a1/step"] = page([folder({ since: "2026-12-24T09:30:00Z", last: "2026-12-24T09:30:00Z" })]);
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(dialog()).toHaveTextContent("In step since December 24"));
  expect(posted()).toEqual([{ path: "company/a1/step", body: { folder: "Projects", on: true, background: true } }]);
});

it("shows live Sending N of M progress during a background round and polls until in step", async () => {
  await shown(page([]));
  fireEvent.input(within(dialog()).getByLabelText("Folder to keep in step"), { target: { value: "Projects" } });
  press("Keep in step…");
  await waitFor(() => expect(dialog()).toHaveTextContent("Its files are sent to mercury.acme.example"));
  answers["POST company/a1/step"] = page([folder({ running: true, progress: { done: 3, total: 10 } })]);
  answers["company/a1/step"] = page([folder({ running: false, progress: null, since: "2026-12-24T09:30:00Z", last: "2026-12-24T09:30:00Z" })]);
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(dialog()).toHaveTextContent("Sending, 3 of 10"));
  expect(within(dialog()).getByRole("button", { name: "Checking…" })).toBeDisabled();
  await waitFor(() => expect(dialog()).toHaveTextContent("In step since December 24"), { timeout: 3000 });
  expect(within(dialog()).getByRole("button", { name: "Check now" })).toBeEnabled();
});

it("shows deletions that wait, and deletes them only after a yes", async () => {
  await shown(page([folder({ waiting: { here: ["Projects/a.md", "Projects/b.md"], there: [] } })]));
  expect(dialog()).toHaveTextContent("Waiting for your answer");
  expect(dialog()).toHaveTextContent("2 files would be deleted on this Mac: Projects/a.md, Projects/b.md");
  press("Delete them");
  await waitFor(() => expect(dialog()).toHaveTextContent("2 files on this Mac"));
  expect(dialog()).toHaveTextContent("moved to the trash");
  expect(posted()).toEqual([]);
  answers["POST company/a1/step/answer"] = page([folder({ since: "2026-12-24T09:30:00Z" })]);
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted()).toEqual([{ path: "company/a1/step/answer", body: { folder: "Projects", delete: true, waiting: { here: ["Projects/a.md", "Projects/b.md"], there: [] } } }]));
});

it("says why a folder is not in step, what was copied, and keeps a note on this Mac", async () => {
  const problem = "This folder is not there on this Mac, so nothing is changed or deleted.";
  const copy = "Projects/Plan (from My Mac, 2026-12-24).md";
  await shown(page([folder({ problem, copies: [copy] })], { keepable: ["Projects/Diary.md"] }));
  expect(dialog()).toHaveTextContent(problem);
  expect(dialog()).toHaveTextContent(copy);
  fireEvent.input(within(dialog()).getByLabelText("Note or folder to keep on this Mac"), { target: { value: "Projects/Diary.md" } });
  answers["POST company/a1/step/keep"] = page([folder({})], { keep: ["Projects/Diary.md"] });
  press("Keep on this Mac");
  await waitFor(() => expect(dialog()).toHaveTextContent("Stays on this Mac"));
  expect(posted()).toEqual([{ path: "company/a1/step/keep", body: { path: "Projects/Diary.md", on: true } }]);
});

it("names the files that stay because of a lock, and sends one again only after a yes", async () => {
  await shown(page([folder({ stays: ["Projects/Plan.md"] })], { there: [], there_problem: "The server cannot be reached." }));
  expect(dialog()).toHaveTextContent("Projects/Plan.md");
  expect(dialog()).toHaveTextContent("The server cannot be reached.");
  press("Send Projects/Plan.md again");
  await waitFor(() => expect(dialog()).toHaveTextContent("in the open"));
  expect(posted()).toEqual([]);
  answers["POST company/a1/step/send"] = page([folder({})]);
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted()).toEqual([{ path: "company/a1/step/send", body: { folder: "Projects", path: "Projects/Plan.md" } }]));
});

it("asks before an open copy of a note locked elsewhere goes, and says what stays readable", async () => {
  const waiting = { ...nothing, locked: ["Projects/Plan.md"] };
  await shown(page([folder({ waiting })]));
  expect(dialog()).toHaveTextContent("Waiting for your answer");
  expect(dialog()).toHaveTextContent("Locked on another computer and still open on this Mac, where agents can read them until you answer: Projects/Plan.md");
  press("Delete them");
  await waitFor(() => expect(dialog()).toHaveTextContent("removed from this Mac for good"));
  expect(dialog()).not.toHaveTextContent("moved to the trash");
  expect(posted()).toEqual([]);
  answers["POST company/a1/step/answer"] = page([folder({})]);
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(posted()).toEqual([{ path: "company/a1/step/answer", body: { folder: "Projects", delete: true, waiting } }]));
});
