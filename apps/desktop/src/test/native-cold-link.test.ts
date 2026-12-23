import { waitFor } from "@testing-library/react";
import { expect, it } from "vitest";
import { open, signal } from "./mac.ts";

it("keeps a link that started Mercury until the workspace is there", async () => {
  location.hash = "#agents";
  await open("main");
  // The app hands the link over at the first word of the page, which comes before the workspace.
  const { s } = await import("../shell/state.js");
  expect((s as { ws: unknown }).ws).toBeFalsy();
  signal({ type: "link", kind: "chat", id: "mercury" });
  await waitFor(() => expect(location.hash).toBe("#agents/mercury"));
  expect(document.body).not.toHaveTextContent("This is no longer here.");
});
