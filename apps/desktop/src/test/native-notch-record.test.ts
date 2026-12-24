import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeAll, expect, it } from "vitest";
import { called, open, signal } from "./mac.ts";

const trigger = () => screen.getByRole("button", { name: "Agent activity" });

beforeAll(async () => {
  await open("notch");
  await screen.findByRole("button", { name: "Agent activity" });
});

it("starts a recording, shows its time with a red mark, and stops it", async () => {
  fireEvent.click(trigger());
  fireEvent.click(await screen.findByRole("button", { name: "Record" }));
  await waitFor(() => expect(called("record")).toEqual([{ action: "toggle" }]));
  signal({ type: "recording", on: true, paused: false, seconds: 65 });
  await waitFor(() => expect(trigger()).toHaveTextContent("01:05"));
  expect(trigger().querySelector(".rec-dot")).not.toBeNull();
  signal({ type: "recording", on: true, paused: true, seconds: 66 });
  await waitFor(() => expect(trigger()).toHaveTextContent("Paused 01:06"));
  expect(screen.getByRole("button", { name: "Stop recording" })).toBeInTheDocument();
  signal({ type: "recording", on: false, paused: false, seconds: 0 });
  await waitFor(() => expect(trigger().querySelector(".rec-dot")).toBeNull());
});
