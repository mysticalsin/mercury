/// <reference types="vite/client" />
// Adding an outside agent: a card asks first, then shows what the other side says about itself.
import { fireEvent, waitFor, within } from "@testing-library/react";
import { afterAll, beforeAll, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

class Stream extends EventTarget {
  static CLOSED = 2;
  readyState = 0;
  onopen = () => {};
  onerror = () => {};
  close() {}
}

const workspace = structuredClone(fixture.workspace) as any;
const sent: [string, any][] = [];

function answer(path: string): unknown {
  if (path === "session") return fixture.session;
  if (path === "w/studio") return workspace;
  if (path === "w/studio/revision") {
    return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 };
  }
  if (path === "w/studio/outside-look") {
    return { name: "Echo", description: "Repeats text.", endpoint: "https://echo.invalid/a2a", wants: ["bearer"] };
  }
  return {};
}

const q = (selector: string) => document.querySelector<HTMLElement>(selector)!;
const dialog = () => within(q("#dialog[open]"));
const press = (name: string | RegExp) => fireEvent.click(dialog().getByRole("button", { name }));
const posted = (end: string) => sent.filter(([path]) => path.endsWith(end)).map(([, body]) => body);

beforeAll(async () => {
  document.body.innerHTML = new DOMParser().parseFromString(page, "text/html").body.innerHTML;
  vi.stubGlobal("EventSource", Stream);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.stubGlobal("fetch", vi.fn(async (input: string, init?: RequestInit) => {
    const path = input.replace("/api/", "");
    if (init?.method === "POST") sent.push([path, typeof init.body === "string" ? JSON.parse(init.body) : init.body]);
    return new Response(JSON.stringify(answer(path)), { headers: { "Content-Type": "application/json" } });
  }));
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  location.hash = "#settings/connected";
  await import("../shell/main.js" as string);
  await waitFor(() => expect(q('[data-cmd="outside-form"]')).not.toBeNull());
});

afterAll(async () => {
  const { s } = await import("../shell/state.js" as string);
  s.closed = true;
});

it("asks before contacting the address, shows its description, then adds it", async () => {
  fireEvent.click(q('[data-cmd="outside-form"]'));
  await waitFor(() => expect(q("#dialog[open]")).not.toBeNull());
  const type = (name: string, value: string) =>
    fireEvent.input(q(`#dialog [name="${name}"]`), { target: { value } });
  type("url", "https://echo.invalid/.well-known/agent-card.json");
  press(/None/);
  await waitFor(() => expect(document.querySelector('[role="menuitemradio"]')).not.toBeNull());
  expect([...document.querySelectorAll('[role="menuitemradio"]')].map((item) => item.textContent!.trim()))
    .toEqual(["None", "An API key", "A bearer token"]);
  fireEvent.click(within(document.body).getByRole("menuitemradio", { name: "A bearer token" }));
  await waitFor(() => expect(q('#dialog [name="key"]')).not.toBeNull());
  type("key", "fixture-key");
  press("Continue");
  await waitFor(() => expect(dialog().getByRole("heading", { name: "Let Mercury talk to echo.invalid?" })).toBeInTheDocument());
  expect(posted("outside-look")).toEqual([]);
  press("Yes, ask it");
  await waitFor(() => expect(dialog().getByRole("heading", { name: "Add Echo?" })).toBeInTheDocument());
  expect(q("#dialog")).toHaveTextContent("Repeats text.");
  expect(posted("studio/outside")).toEqual([]);
  press("Add agent");
  await waitFor(() => expect(posted("studio/outside")).toEqual([{
    url: "https://echo.invalid/.well-known/agent-card.json", operator: "", allow: true, method: "bearer", key: "fixture-key",
  }]));
});

it("does not offer to add an agent with a sign-in it does not ask for", async () => {
  fireEvent.click(q('[data-cmd="outside-form"]'));
  await waitFor(() => expect(q('#dialog [name="url"]')).not.toBeNull());
  fireEvent.input(q('#dialog [name="url"]'), { target: { value: "https://echo.invalid/card.json" } });
  press(/None/);
  await waitFor(() => expect(document.querySelector('[role="menuitemradio"]')).not.toBeNull());
  fireEvent.click(within(document.body).getByRole("menuitemradio", { name: "An API key" }));
  await waitFor(() => expect(q('#dialog [name="key"]')).not.toBeNull());
  fireEvent.input(q('#dialog [name="key"]'), { target: { value: "fixture-key" } });
  press("Continue");
  await waitFor(() => expect(dialog().getByRole("button", { name: "Yes, ask it" })).toBeInTheDocument());
  press("Yes, ask it");
  await waitFor(() => expect(dialog().getByRole("heading", { name: "Add Echo?" })).toBeInTheDocument());
  expect(dialog().getByRole("button", { name: "Add agent" })).toBeDisabled();
  expect(q("#dialog")).toHaveTextContent("It asks for a bearer token. Cancel, then choose that under How it signs you in.");
});

it("opens the form at once from the list of agents, and also when its page is open already", async () => {
  const close = async () => {
    fireEvent.click(within(q("#dialog")).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(q("#dialog[open]")).toBeNull());
  };
  location.hash = "#agents";
  await waitFor(() => expect(q(".list-head.outside button")).not.toBeNull());
  fireEvent.click(q(".list-head.outside button"));
  await waitFor(() => expect(q("#dialog[open]")).toHaveTextContent("Add an outside agent"));
  await close();
  const { fire } = await import("../shell/ui.js" as string);
  await fire("outside-setup");
  await waitFor(() => expect(q("#dialog[open]")).toHaveTextContent("Add an outside agent"));
  await close();
});
