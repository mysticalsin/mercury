// "Try a server on this Mac" in the Mac app: Start, the address, the one-time link, Stop.
import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";
import { answers, called, calls, open } from "./mac";

const listening = { address: "http://localhost:47300", link: "http://localhost:47300/join#abc" };
const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));

beforeAll(async () => {
  answers.try_server = null;
  location.hash = "#settings/workspace";
  await open("main");
  await waitFor(() => expect(screen.getByRole("button", { name: "Start" })).toBeInTheDocument());
}, 60_000);

it("starts, shows the address and the link with Copy and Open, and stops", async () => {
  const written = vi.fn(async (_text: string) => {});
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: written } });
  answers.try_server = listening;
  press("Start");
  const link = await screen.findByLabelText<HTMLInputElement>("One-time link for the first owner");
  expect(link.value).toBe(listening.link);
  expect(document.body).toHaveTextContent(listening.address);
  expect(called("try_server")).toContainEqual({ start: true });

  press("Copy");
  await waitFor(() => expect(written).toHaveBeenCalledWith(listening.link));
  press("Open in browser");
  await waitFor(() => expect(called("open_link")).toContainEqual({ url: listening.link }));

  answers.try_server = null;
  press("Stop");
  await waitFor(() => expect(screen.getByRole("button", { name: "Start" })).toBeInTheDocument());
  expect(called("try_server")).toContainEqual({ start: false });
  expect(screen.queryByLabelText("One-time link for the first owner")).toBeNull();
});

it("opens the server itself once the first owner has joined, and no longer offers the used link", async () => {
  answers.try_server = listening;
  press("Start");
  await screen.findByLabelText("One-time link for the first owner");
  calls.length = 0;
  // Joined in the browser while this page stayed open: the app now says there is no link.
  answers.try_server = { address: listening.address, link: null };
  press("Open in browser");
  await waitFor(() => expect(called("open_link")).toEqual([{ url: listening.address }]));
  expect(screen.queryByLabelText("One-time link for the first owner")).toBeNull();
});

it("looks again when the person comes back to the window", async () => {
  answers.try_server = null;
  press("Stop");
  await waitFor(() => expect(screen.getByRole("button", { name: "Start" })).toBeInTheDocument());
  answers.try_server = listening;
  press("Start");
  await screen.findByLabelText("One-time link for the first owner");
  answers.try_server = { address: listening.address, link: null };
  window.dispatchEvent(new Event("focus"));
  await waitFor(() => expect(screen.queryByLabelText("One-time link for the first owner")).toBeNull());
});
