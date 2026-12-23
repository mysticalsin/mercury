// An agent's own browser beside its chat, as the Mac app shows it.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it } from "vitest";
import { actions, answers, called, calls, change, entries, job, open, workspace } from "./mac.ts";

const q = (selector: string) => document.querySelector<HTMLElement>(selector)!;
const own = () => within(q(".agent-browser"));
const click = (el: Element) => new Promise((done) => (fireEvent.click(el), setTimeout(done, 0)));
const posted = (op: string) => actions.filter((a) => a.path === "w/studio/action/" + op).map((a) => a.body);
const lead = () => entries.find((e) => e.kind === "agent" && e.lead) as Record<string, any>;

beforeAll(async () => {
  location.hash = "#agents";
  await open("main");
  await screen.findByRole("navigation", { name: "Main" });
  await change(() => Object.assign(lead(), { owner: workspace.actor, scope: "private", tools: ["Browser"] }));
  await click(q('.tool-rail [aria-label="Browser"]'));
  await waitFor(() => expect(q(".agent-browser")).not.toBeNull());
});
beforeEach(() => {
  calls.length = 0;
  actions.length = 0;
});

it("opens the agent's window, loads an address and steps back and forward", async () => {
  expect(own().getByRole("status")).toHaveTextContent("Not in use");
  await click(own().getByRole("button", { name: "Open browser" }));
  fireEvent.input(own().getByRole("textbox", { name: "Address for own browser" }), { target: { value: "example.com" } });
  fireEvent.submit(q(".own-address"));
  for (const name of ["Back", "Forward", "Reload"])
    await click(own().getByRole("button", { name: new RegExp("^" + name) }));
  await waitFor(() => expect(called("browse")).toEqual([{ agent: lead().id, url: "https://example.com" }]));
  expect(called("browser_go").map((args) => args.step)).toEqual(["show", "back", "forward", "reload"]);
});

it("shows what the agent is doing and lets the person take over", async () => {
  const running = job({ agent: lead().id, agentPage: { agent: lead().id, doing: "Reading example.com" } });
  await change(() => entries.push(running));
  expect(own().getByRole("status")).toHaveTextContent("Reading example.com");
  expect(own().getByRole("textbox")).toBeDisabled();
  await click(own().getByRole("button", { name: "Clear browser data" }));
  expect(called("clear_browser")).toEqual([]);
  await click(own().getByRole("button", { name: "Take over" }));
  await waitFor(() => expect(posted("browser.hold")).toEqual([{ agent: lead().id, held: true }]));
  await waitFor(() => expect(own().getByRole("textbox")).toBeEnabled());
  expect(own().getByRole("status")).toHaveTextContent("You have the browser.");
  await click(own().getByRole("button", { name: "Hand back" }));
  await waitFor(() => expect(posted("browser.hold")).toHaveLength(2));
  await change(() => Object.assign(running, { status: "completed" }));
});

it("stops at a sign-in with a card that opens the window, continues or goes on without", async () => {
  const id = "b".repeat(32);
  const asked = job({ id, agent: lead().id, status: "waiting", wait: "approval", question: "Allow ask you to sign in?",
    modelCall: { id: "c", name: "web_sign_in" },
    proposal: { tool: "web_sign_in", name: "Ask you to sign in", text: "Website: example.com\nSign in yourself." } });
  await change(() => entries.push(asked));
  const card = () => within(screen.getAllByRole("region", { name: "Sign in needed" })[0]);
  await waitFor(() => card());
  expect(screen.getAllByRole("region", { name: "Sign in needed" })[0]).toHaveTextContent("Website: example.com");
  await click(card().getByRole("button", { name: "Open browser" }));
  expect(called("browser_go")).toEqual([{ agent: lead().id, step: "show" }]);
  await click(card().getByRole("button", { name: "Go on without" }));
  await waitFor(() => expect(posted("browser.without")).toEqual([{ id, version: 1 }]));
  await click(card().getByRole("button", { name: "Continue" }));
  await waitFor(() => expect(posted("job.respond")).toEqual([{ id, version: 1, choice: "approve" }]));
});

it("lists the sites that keep cookies and signs an agent out", async () => {
  answers.browser_sites = ["example.com", "shop.example.org"];
  location.hash = "#settings/privacy";
  await waitFor(() => expect(q("[data-cookie-sites]")).toHaveTextContent("example.com, shop.example.org"));
  await click(within(q("[data-cookie-sites]")).getByRole("button", { name: "Sign out of all" }));
  answers.browser_sites = [];
  await click(within(q("#dialog")).getByRole("button", { name: "Clear" }));
  await waitFor(() => expect(called("clear_browser")).toEqual([{ agent: lead().id }]));
  await waitFor(() => expect(q("[data-cookie-sites]")).toHaveTextContent("No cookies kept"));
});
