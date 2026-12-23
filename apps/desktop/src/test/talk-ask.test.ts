import { screen, waitFor } from "@testing-library/react";
import { beforeAll, expect, it } from "vitest";
import { actions, change, open, signal, workspace } from "./mac.ts";

beforeAll(async () => {
  await open("ask");
  await screen.findByRole("region", { name: "Ask Mercury" });
});

it("opens ready to type unless the person chose listening", async () => {
  signal({ type: "asked" });
  await waitFor(() => expect(screen.getByRole("textbox")).toHaveFocus());
  expect(actions).toEqual([]);
});

it("starts listening in the lead's main chat when the person chose that", async () => {
  await change(() => Object.assign(workspace.personal, { talkStart: "Listening" }));
  signal({ type: "asked" });
  await waitFor(() => expect(actions).toEqual([{ path: "talk/start", body: { workspace: "studio", thread: "main" } }]));
});
