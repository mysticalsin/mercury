// Connect to a company in the Mac app: the switcher, the code, the company's own window, Disconnect.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it } from "vitest";
import { actions, answers, called, calls, open } from "./mac";

const acme = { id: "a1", address: "https://mercury.acme.example", name: "mercury.acme.example", person: "robin@acme.example" };
const q = <T extends Element = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const press = (name: string | RegExp, within_ = document.body) => fireEvent.click(within(within_).getByRole("button", { name }));
const pick = (text: string, menu: HTMLElement) => fireEvent.click(within(menu).getByText(text).closest("button")!);
const posted = () => actions.filter((a) => a.path.startsWith("company"));
const switcher = async () => {
  fireEvent.click(q("[data-cmd=switcher]"));
  await waitFor(() => expect(q("#popover")).toBeTruthy());
  return q("#popover");
};

beforeAll(async () => {
  location.hash = "#settings/workspace";
  await open("main");
  await screen.findByRole("button", { name: "Connect…" });
}, 60_000);

beforeEach(() => {
  calls.length = 0;
  actions.length = 0;
});

it("connects with the address and the code and opens the company's own window", async () => {
  const menu = await switcher();
  expect(menu).toHaveTextContent("This Mac");
  pick("Connect to a company", menu);
  const dialog = q("#dialog");
  await waitFor(() => expect(dialog).toHaveTextContent("Connect to a company"));
  fireEvent.input(within(dialog).getByLabelText("Address"), { target: { value: "mercury.acme.example" } });
  fireEvent.input(within(dialog).getByLabelText("Code"), { target: { value: "K7QM-2HXP" } });
  answers["POST company/connect"] = { company: acme, replaced: null };
  answers.company = { companies: [acme] };
  fireEvent.submit(dialog.querySelector("form")!);
  await waitFor(() => expect(called("company_window")).toEqual([{ id: "a1" }]));
  expect(posted()).toEqual([
    { path: "company/connect", body: { address: "mercury.acme.example", code: "K7QM-2HXP", device: "My Mac" } },
    { path: "company/a1/open", body: {} },
  ]);
  expect(called("company_forget")).toEqual([]);
  expect(await screen.findByRole("button", { name: "Open mercury.acme.example" })).toBeInTheDocument();
});

it("lists a connected company in the switcher, and opening it opens its window", async () => {
  const menu = await switcher();
  expect(menu).toHaveTextContent("Companies");
  pick("mercury.acme.example", menu);
  await waitFor(() => expect(called("company_window")).toEqual([{ id: "a1" }]));
});

it("disconnects after a yes, forgets the window, and says when the server could not be told", async () => {
  answers.company = { companies: [acme] };
  const menu = await switcher();
  pick("Workspace settings", menu);
  press("Disconnect mercury.acme.example");
  await waitFor(() => expect(q("#dialog")).toHaveTextContent("stored are removed"));
  expect(posted()).toEqual([]);
  answers["POST company/a1/disconnect"] = { told: false };
  answers.company = { companies: [] };
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(called("company_forget")).toEqual([{ id: "a1" }]));
  expect(posted()).toEqual([{ path: "company/a1/disconnect", body: {} }]);
  await waitFor(() => expect(q("#alerts")).toHaveTextContent("could not be told"));
  expect(screen.queryByRole("button", { name: "Disconnect mercury.acme.example" })).toBeNull();
});

it("removes what the window stored when the server has ended this Mac", async () => {
  answers.company = { companies: [acme] };
  press("Connect…");
  await waitFor(() => expect(q("#dialog")).toHaveTextContent("Connect to a company"));
  answers["POST company/connect"] = { company: acme, replaced: null };
  fireEvent.input(within(q("#dialog")).getByLabelText("Address"), { target: { value: "mercury.acme.example" } });
  fireEvent.input(within(q("#dialog")).getByLabelText("Code"), { target: { value: "K7QM-2HXP" } });
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(called("company_window")).toHaveLength(1));
  const open_ = await screen.findByRole("button", { name: "Open mercury.acme.example" });
  calls.length = 0;
  answers.company = { companies: [] };
  answers["POST company/a1/open"] = Response.json({ detail: "This Mac was signed out of mercury.acme.example." }, { status: 409 });
  fireEvent.click(open_);
  await waitFor(() => expect(called("company_forget")).toEqual([{ id: "a1" }]));
  expect(called("company_window")).toEqual([]);
  await waitFor(() => expect(q("#alerts")).toHaveTextContent("signed out of"));
});

const copy = { id: "a1", address: acme.address, name: acme.name, connected: true, folder: "/Volumes/Disk", hasKey: true,
  last: { made: Date.UTC(2026, 11, 20, 12), size: 2_500_000, opened: true }, running: false, problem: "", outOfDateSince: 0 };
const redraw = async (copies: unknown[]) => {
  answers.company = { companies: [acme], copies };
  window.dispatchEvent(new CustomEvent("mercury:companies"));
};

it("keeps a copy of a company's backups after the password, and says what the last one is", async () => {
  await redraw([]);
  answers["company/a1/copy"] = { copy: null, owner: true };
  fireEvent.click(await screen.findByRole("button", { name: "Keep a copy for mercury.acme.example" }));
  await waitFor(() => expect(q("#dialog")).toHaveTextContent("Keep a copy of the backups on this Mac"));
  const dialog = within(q("#dialog"));
  fireEvent.input(dialog.getByLabelText("Folder"), { target: { value: "/Volumes/Disk" } });
  fireEvent.input(dialog.getByLabelText("Your password on that server"), { target: { value: "correct horse battery" } });
  answers.company = { companies: [acme], copies: [copy] };
  answers["POST company/a1/copy"] = { copies: [copy] };
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(q(".day-lines")).toHaveTextContent("2.5 MB. Opened with the backup key and checked."));
  expect(posted()).toEqual([
    { path: "company/a1/copy", body: { folder: "/Volumes/Disk", password: "correct horse battery", key: "" } },
  ]);
  expect(q(".day-lines")).toHaveTextContent("Folder: /Volumes/Disk");
});

it("says since when a copy is out of date and why, and that it was not opened without a key", async () => {
  const late = { ...copy, hasKey: false, last: { ...copy.last, opened: false }, outOfDateSince: copy.last.made,
    problem: "There is not enough free room for the copy." };
  await redraw([late]);
  await waitFor(() => expect(q(".day-lines [role=alert]")).toHaveTextContent("Out of date since"));
  expect(q(".day-lines [role=alert]")).toHaveTextContent("not enough free room");
  expect(q(".day-lines")).toHaveTextContent("It was not opened with a backup key.");
  fireEvent.click(screen.getByRole("button", { name: "Copy now for mercury.acme.example" }));
  answers["POST company/a1/copy/off"] = { told: true };
  fireEvent.click(screen.getByRole("button", { name: "Switch off copies for mercury.acme.example" }));
  await waitFor(() => expect(posted().map((a) => a.path)).toEqual(["company/a1/copy/now", "company/a1/copy/off"]));
});

it("lets the person look again while a copy is being made", async () => {
  await redraw([{ ...copy, running: true }]);
  await waitFor(() => expect(q(".day-lines")).toHaveTextContent("Copying now."));
  answers.company = { companies: [acme], copies: [copy] };
  fireEvent.click(screen.getByRole("button", { name: "Look again for mercury.acme.example" }));
  await waitFor(() => expect(q(".day-lines")).not.toHaveTextContent("Copying now."));
});

it("shows no form to somebody the server does not call its owner", async () => {
  await redraw([]);
  answers["company/a1/copy"] = { copy: null, owner: false };
  fireEvent.click(await screen.findByRole("button", { name: "Keep a copy for mercury.acme.example" }));
  await waitFor(() => expect(q("#dialog")).toHaveTextContent("Only the owner of that server"));
  expect(q("#dialog form")).toBeNull();
});
