import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeAll, expect, it } from "vitest";
import { actions, answers, called, change, open, signal, workspace } from "./mac.ts";

const desk = () => (called("sync").at(-1) as { desk: { askKey: string | null } }).desk;

beforeAll(async () => {
  await open("main");
  await waitFor(() => expect(called("sync")).not.toHaveLength(0));
});

it("sends the chosen talk key to the app, or none when it is switched off", async () => {
  expect(desk().askKey).toBe("Meta+Shift+Space");
  await change(() => Object.assign(workspace.personal, { talkKey: "Control+Alt+J" }));
  await waitFor(() => expect(desk().askKey).toBe("Control+Alt+J"));
  await change(() => Object.assign(workspace.personal, { talkShortcut: false }));
  await waitFor(() => expect(desk().askKey).toBeNull());
});

it("says which talk key does not work", async () => {
  answers.sync = ["Control+Alt+K"];
  await change(() => Object.assign(workspace.personal, { talkShortcut: true, talkKey: "Control+Alt+K" }));
  location.hash = "#settings/mercury";
  await waitFor(() => expect(document.querySelector("#app")).toHaveTextContent("Not working: macOS or another app holds this key."));
  expect(document.querySelector("#app")).not.toHaveTextContent("Hey Mercury");
});

it("starts talking from the menu, and draws no strip while the notch window does", async () => {
  actions.length = 0;
  signal({ type: "talk" });
  await waitFor(() => expect(actions.map((action) => action.path)).toContain("talk/start"));
  window.dispatchEvent(new CustomEvent("talk-state", { detail: { live: true, work: [], held: [], phase: "listening" } }));
  expect(screen.queryByRole("region", { name: "Talking with Mercury" })).toBeNull();
});

it("changes the talk key from its settings", async () => {
  fireEvent.click(await screen.findByRole("button", { name: "Change" }));
  fireEvent.keyDown(await screen.findByText("Press the new keys"), { code: "KeyL", key: "l", ctrlKey: true, altKey: true });
  actions.length = 0;
  fireEvent.click(screen.getByRole("button", { name: "Save shortcut" }));
  await waitFor(() =>
    expect(actions[0]?.body).toMatchObject({ group: "personal", values: { talkKey: "Control+Alt+L" }, previous: { talkKey: "Control+Alt+K" } }),
  );
});
