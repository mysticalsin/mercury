import { fireEvent, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, expect, it, vi } from "vitest";
import { askOnce } from "../mercury/ask";

// A dialog stand-in: a form of the method "dialog" closes it unless somebody cancels the form, and Escape closes it
// with no answer. The shell cancels every form.
beforeAll(async () => {
  await import("../shell/ui.js" as string);
  HTMLDialogElement.prototype.showModal = function showModal() {
    this.open = true;
    this.addEventListener("click", (event) => {
      const button = (event.target as Element).closest("button");
      if (button?.type !== "submit" || button.form?.getAttribute("method") !== "dialog") return;
      event.preventDefault();
      if (button.form.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }))) this.close(button.value);
    });
    this.addEventListener("keydown", (event) => {
      if (event.key === "Escape") this.close();
    });
  };
  HTMLDialogElement.prototype.close = function close(value?: string) {
    this.open = false;
    if (value !== undefined) this.returnValue = value;
    this.dispatchEvent(new Event("close"));
  };
});
afterEach(() => vi.unstubAllGlobals());

const box = () => document.querySelector<HTMLDialogElement>("dialog")!;
const press = (name: string) => fireEvent.click(within(box()).getByRole("button", { name }));
const escape = () => fireEvent.keyDown(box(), { key: "Escape" });

it.each([
  ["yes", () => press("Allow once"), true],
  ["no", () => press("Cancel"), false],
  ["Escape", escape, false],
])("answers %s and leaves no box behind", async (_, answer, allowed) => {
  const asked = askOnce("This would contact https://example.com. Allow it this once?");
  expect(box()).toHaveTextContent("https://example.com");
  answer();
  expect(await asked).toBe(allowed);
  expect(box()).toBeNull();
});

it.each([
  ["yes", () => press("Allow once"), 2],
  ["no", () => press("Cancel"), 1],
  ["Escape", escape, 1],
])("repeats a refused request only after %s allows it", async (_, answer, requests) => {
  const address = "https://example.com/page";
  const sent: (string | undefined)[] = [];
  vi.stubGlobal("fetch", async (_url: string, init: RequestInit) => {
    const allow = (init.headers as Record<string, string>)["X-Mercury-Allow"];
    sent.push(allow);
    return allow
      ? Response.json({ read: true })
      : Response.json({ detail: "Allow it this once?", ask: address }, { status: 403 });
  });
  const { api } = await import("../shell/api.js" as string);
  const done = api("w/studio/read-page", { url: address }).then(
    () => "read",
    (error: Error) => error.message,
  );
  await waitFor(() => expect(box()).not.toBeNull());
  answer();
  expect(await done).toBe(requests === 2 ? "read" : "Allow it this once?");
  expect(sent).toHaveLength(requests);
  expect(sent[1]).toBe(requests === 2 ? encodeURIComponent(address) : undefined);
});
