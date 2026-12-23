/// <reference types="vite/client" />
// Mac permissions during setup, with a recorded native side.
import { fireEvent, waitFor, within } from "@testing-library/react";
import { beforeAll, expect, it } from "vitest";
import { answers, called, open, workspace } from "./mac.ts";

const q = <T extends Element = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const step = (title: string) => waitFor(() => expect(q("#dialog.first-run h2")).toHaveTextContent(title));
const next = () => fireEvent.submit(q("#dialog form"));
const row = (name: string) => q(`#dialog [data-permission="${name}"]`);

beforeAll(async () => {
  workspace.personal.setup = false;
  localStorage.clear();
  answers.permission = "missing";
  answers.ask_permission = "missing";
  location.hash = "#agents";
  await open("main");
  await step("About you");
}, 60_000);

it("asks for a Mac permission only on a press and ticks it without a reopen", async () => {
  next();
  await step("Your company");
  next();
  await step("Here is what I learned");
  next();
  await step("How agents think");
  next();
  await step("Apps");
  next();
  await step("Mac permissions");
  for (const name of ["accessibility", "microphone", "screenRecording", "fullDiskAccess"]) {
    await waitFor(() => expect(row(name)).toHaveTextContent("Not allowed yet"));
  }
  expect(row("microphone")).toHaveTextContent("Dictate and record meetings.");
  expect(called("ask_permission")).toEqual([]);

  fireEvent.click(within(row("microphone")).getByRole("button", { name: "Allow for Microphone" }));
  await waitFor(() => expect(called("ask_permission")).toEqual([{ kind: "microphone" }]));

  // The person turns it on in System Settings and comes back.
  answers.permission = "granted";
  window.dispatchEvent(new Event("focus"));
  await waitFor(() => expect(row("microphone")).toHaveTextContent("Allowed"));
  expect(within(row("microphone")).queryByRole("button")).toBeNull();
});

it("goes on without any permission", async () => {
  answers.permission = "denied";
  window.dispatchEvent(new Event("focus"));
  await waitFor(() => expect(within(row("accessibility")).getByRole("button")).toHaveTextContent("Open System Settings"));
  expect(q("#dialog [data-missing]")).toHaveTextContent("Still missing: Accessibility");
  next();
  await step("Your first agents");
});
