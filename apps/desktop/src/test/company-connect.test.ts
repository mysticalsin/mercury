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
