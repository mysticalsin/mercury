// A mail card: what the person reads, what one press sends, and what they are told afterwards.
import { fireEvent, waitFor, within } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import { actions, change, entries, job, open } from "./mac";

const gmail = { id: "c1", app: "Gmail", address: "lea@example.com", send: true, draft: true, look: true };
const outlook = { ...gmail, id: "c2", app: "Outlook", address: "lea@work.example.com" };
const spec = { tool: "email", name: "Plan", to: ["ana@example.com"], cc: ["bo@example.com"], bcc: ["dee@example.com"], text: "Hello Ana,\nhere it is." };
const card = (more: object = {}) =>
  job({ status: "waiting", wait: "draft", written: true, prompt: "Email", question: "Plan", proposal: spec, senders: [gmail, outlook], ...more });
const delivery = (state: string, more: object = {}) =>
  ({ delivery: { state, mode: "send", account: "c1", app: "Gmail", from: "lea@example.com", why: "", ...more } });

const shown = () => document.querySelector<HTMLElement>(".transcript [data-job]")!;
const names = () => [...shown().querySelectorAll("[data-answers] button:not([hidden])")].map((b) => b.textContent);
const press = (name: string) => fireEvent.click(within(shown()).getByRole("button", { name }));
const posted = () => actions.filter(({ path }) => path.includes("/action/")).map(({ path, body }) => [path.split("/action/")[1], body]);

async function put(more: object = {}) {
  await change(() => {
    for (let at = entries.length; at--; ) if (entries[at].kind === "job") entries.splice(at, 1);
    entries.push(card(more));
  });
  await waitFor(() => expect(shown()).not.toBeNull());
  actions.length = 0;
}

beforeAll(async () => {
  // jsdom has no layout, and Send waits until the whole message is in sight.
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(100);
  vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockReturnValue(100);
  await open("main");
});
beforeEach(() => put());

it("shows the message as it will arrive, and one press sends it from the account shown, once", async () => {
  for (const words of ["From", "lea@example.com", "To", "ana@example.com", "Copy", "bo@example.com", "Blind copy", "dee@example.com", "Subject", "Plan", "Hello Ana,"])
    expect(shown()).toHaveTextContent(words);
  expect(shown().querySelector(".bubble.sent")).toBeNull();
  expect(names()).toEqual(["No", "Copy", "Edit", "Save as draft there", "Save as file", "Send"]);
  press("Send");
  press("Send");
  await waitFor(() => expect(posted()).toEqual([["mail.send", { id: "a".repeat(32), version: 1, account: "c1" }]]));
});

it("saves a draft there, or a file here, without sending", async () => {
  press("Save as draft there");
  await waitFor(() => expect(posted()).toEqual([["mail.send", { id: "a".repeat(32), version: 1, account: "c1", draft: true }]]));
  actions.length = 0;
  press("Save as file");
  await waitFor(() => expect(posted()).toEqual([["job.respond", { id: "a".repeat(32), version: 1, choice: "approve" }]]));
});

it("without an account offers to copy and to save, and says what connecting would add", async () => {
  const copied = vi.fn(async (_: string) => {});
  Object.defineProperty(navigator, "clipboard", { value: { writeText: copied }, configurable: true });
  await put({ senders: [] });
  expect(names()).toEqual(["No", "Copy", "Edit", "Save locally"]);
  expect(shown()).toHaveTextContent("connect Gmail or Outlook");
  press("Copy");
  await waitFor(() =>
    expect(copied).toHaveBeenCalledWith("To: ana@example.com\nCopy: bo@example.com\nBlind copy: dee@example.com\nSubject: Plan\n\nHello Ana,\nhere it is."));
});

it("says that a connection can only send", async () => {
  await put({ senders: [{ ...gmail, draft: false, look: false }] });
  expect(shown()).toHaveTextContent("This connection can only send.");
  expect(names()).not.toContain("Save as draft there");
  within(shown()).getByRole("button", { name: "Reconnect to add drafts" });
});

it("shows sending, then why it did not go, with Try again", async () => {
  await put(delivery("sending"));
  expect(shown()).toHaveTextContent("Sending…");
  expect(names()).toEqual([]);
  expect(within(shown()).queryByRole("button", { name: "Stop" })).toBeNull();
  await put(delivery("failed", { why: "Gmail answered 403: Daily limit reached" }));
  expect(shown()).toHaveTextContent("Not sent. Gmail answered 403: Daily limit reached");
  press("Try again");
  await waitFor(() => expect(posted()).toEqual([["mail.send", { id: "a".repeat(32), version: 1, account: "c1" }]]));
});

it("holds a mail that may have gone until the person says, with no shortcut that sends again", async () => {
  await put(delivery("unsure", { why: "The answer was lost on the way back." }));
  expect(shown()).toHaveTextContent("Not certain whether it was sent.");
  expect(shown()).toHaveTextContent("Look in Sent before you send it again.");
  expect(names()).toEqual(["Copy", "Check again", "It was sent", "Send again", "Close without knowing"]);
  fireEvent.keyDown(shown().querySelector(".request")!, { key: "Enter", metaKey: true });
  fireEvent.keyDown(shown().querySelector(".request")!, { key: "Escape" });
  expect(posted()).toEqual([]);
  press("Check again");
  await waitFor(() => expect(posted()).toEqual([["mail.check", { id: "a".repeat(32), version: 1 }]]));
  actions.length = 0;
  press("Send again");
  await waitFor(() => expect(posted()).toEqual([["mail.send", { id: "a".repeat(32), version: 1, account: "c1", again: true }]]));
});

it("shows where it went, with the service's link", async () => {
  await put({ status: "completed", wait: "", result: "Sent from lea@example.com.", ...delivery("sent", { link: "https://mail.google.com/mail/#all/1" }) });
  expect(shown()).toHaveTextContent("Sent from lea@example.com.");
  expect(within(shown()).getByRole("link", { name: "Open in Gmail" })).toHaveAttribute("href", "https://mail.google.com/mail/#all/1");
});

it("keeps naming the account a mail may have gone from once that account is gone", async () => {
  await put({ senders: [outlook], ...delivery("unsure", { why: "The answer was lost on the way back." }) });
  expect(shown()).toHaveTextContent("Fromlea@example.com · Gmail");
  expect(names()).toEqual(["Copy", "It was sent", "Send again from lea@work.example.com", "Close without knowing"]);
  press("Close without knowing");
  await waitFor(() => expect(posted()).toEqual([["mail.close", { id: "a".repeat(32), version: 1 }]]));
});

it("says why a connected account may not be used, and does not ask to connect one", async () => {
  await put({ senders: [], barred: "On-device only is on. Gmail would receive this request outside your computer." });
  expect(shown()).toHaveTextContent("On-device only is on. Gmail would receive this request");
  expect(shown()).not.toHaveTextContent("connect Gmail or Outlook");
});

it("says once that a closed card's mail may have gone, and offers no retry", async () => {
  await put({ status: "cancelled", wait: "", result: "Closed by you.", ...delivery("unsure") });
  expect(shown().textContent!.match(/Not certain whether it was sent/g)).toHaveLength(1);
  expect(within(shown()).queryByRole("button", { name: "Retry" })).toBeNull();
  within(shown()).getByRole("button", { name: "It was sent" });
});
