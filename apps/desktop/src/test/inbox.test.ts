// What a person sees of the things in their connected apps: the switch with what is read, the
// entries in Needs you, the reply and Check now.
import { fireEvent, waitFor, within } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";
import { actions, change, entries, open, workspace } from "./mac";

const entry = {
  kind: "incoming", id: "in:1", owner: workspace.actor, workspace: "studio", scope: "private", version: 1,
  created: Date.now(), updated: Date.now(), app: "Gmail", account: "c1", about: "mail", from: "Ann",
  sender: "ann@client.example", title: "Can you send it?", excerpt: "Hello <b>Lea</b>",
  link: "https://mail.google.com/mail/#all/1", at: Date.now(),
};
const $ = (selector: string) => document.querySelector<HTMLElement>(selector)!;
const dialog = () => $("#dialog[open]");
const press = (name: string | RegExp, scope: HTMLElement = document.body) =>
  fireEvent.click(within(scope).getByRole("button", { name }));
// What the server answers to the page. Every other write is answered as `mac.ts` does.
let pageAnswer: unknown = null;
const choose = (name: string) =>
  waitFor(() => fireEvent.click(within($("#popover")).getByRole("menuitem", { name })));
const posted = (op: string) => actions.filter(({ path }) => path.endsWith("/action/" + op)).map(({ body }) => body);

beforeAll(async () => {
  Object.assign(workspace.member, { layout: [{ name: "Needs you", width: 6, height: 2 }] });
  await open("main");
  const rest = globalThis.fetch;
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    const answered = await rest(url, init);
    return url.endsWith("/action/inbox.page") ? Response.json(pageAnswer) : answered;
  });
  location.hash = "#canvas";
  window.dispatchEvent(new HashChangeEvent("hashchange"));
  await change(() => {
    entries.push(entry);
    Object.assign(workspace.inbox, {
      ids: ["in:1"], apps: { looked: Date.now() - 3 * 3_600_000, stale: true, why: "Gmail: Gmail answered 502." },
      marks: { hidden: [], pinned: [] },
    });
  });
});

it("lists what arrived as plain text, and says since when a list is old", async () => {
  await waitFor(() => expect($(".attention-tickets")).toHaveTextContent("Can you send it?"));
  expect($(".attention-tickets")).toHaveTextContent("Ann · Gmail");
  expect($(".stale-apps")).toHaveTextContent(/Connected apps last read .* Gmail answered 502/);
  press(/Can you send it\?/, $(".attention-tickets"));
  await waitFor(() => expect(dialog()).toHaveTextContent("Hello <b>Lea</b>"));
  expect(dialog().querySelector("b")).toBeNull();
  press("Draft a reply", dialog());
  await waitFor(() => expect(dialog()).toHaveTextContent("Nothing leaves until you press Send on the card."));
  fireEvent.change(within(dialog()).getByLabelText("Message"), { target: { value: "Today." } });
  actions.length = 0;
  press("Make the card", dialog());
  await waitFor(() => expect(posted("inbox.reply")).toEqual([{ id: "in:1", subject: "Re: Can you send it?", text: "Today." }]));
});

it("says what is read before an account is switched on", async () => {
  pageAnswer = {
    accounts: [{ id: "c1", app: "Gmail", name: "lea@acme.example", reads: "sender, subject, the first lines and the date.", on: false },
      { id: "c2", app: "GitLab", name: "lea", cannot: "Connect it with a token under Connected apps." }],
    model: null, closed: [], muted: ["@client.example"],
  };
  press("Needs you options");
  await choose("Look in connected apps…");
  await waitFor(() => expect(dialog()).toHaveTextContent("Reads: sender, subject, the first lines and the date."));
  expect(dialog()).toHaveTextContent("at most once an hour");
  expect(dialog()).toHaveTextContent("No model on this Mac is ready");
  expect(dialog()).toHaveTextContent("Muted: @client.example");
  // An account that cannot be read says why and has no switch: the one switch is Gmail's.
  expect(dialog()).toHaveTextContent("Connect it with a token under Connected apps.");
  actions.length = 0;
  press("Switch on", dialog());
  await waitFor(() => expect(posted("inbox.watch")).toEqual([{ account: "c1", on: true, cloud: false }]));
});

it("Check now asks the apps too", async () => {
  press("Close", dialog());
  actions.length = 0;
  press("Needs you options");
  await choose("Check now");
  await waitFor(() => expect(posted("inbox.check")).toEqual([{}]));
});
