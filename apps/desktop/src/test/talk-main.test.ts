import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeAll, expect, it } from "vitest";
import { actions, answers, called, change, open, signal, workspace } from "./mac.ts";

const desk = () => (called("sync").at(-1) as { desk: { askKey: string | null } }).desk;

beforeAll(async () => {
  await open("main");
  await waitFor(() => expect(called("sync")).not.toHaveLength(0));
});

it("sends the chosen key to the app, or none when it is switched off", async () => {
  expect(desk().askKey).toBe("Meta+Shift+Space");
  await change(() => Object.assign(workspace.personal, { askKey: "Control+Alt+J" }));
  await waitFor(() => expect(desk().askKey).toBe("Control+Alt+J"));
  await change(() => Object.assign(workspace.personal, { askShortcut: false }));
  await waitFor(() => expect(desk().askKey).toBeNull());
});

it("says when the key does not work", async () => {
  answers.sync = ["Control+Alt+K"];
  await change(() => Object.assign(workspace.personal, { askShortcut: true, askKey: "Control+Alt+K" }));
  location.hash = "#settings/mercury";
  await waitFor(() => expect(document.querySelector("#app")).toHaveTextContent("Not working: macOS or another app uses it."));
  expect(document.querySelector("#app")).not.toHaveTextContent("Hey Mercury");
});

it("starts talking from the menu, and draws no strip while the notch window does", async () => {
  actions.length = 0;
  signal({ type: "talk" });
  await waitFor(() => expect(actions.map((action) => action.path)).toContain("talk/start"));
  window.dispatchEvent(new CustomEvent("talk-state", { detail: { live: true, work: [], held: [], phase: "listening" } }));
  expect(screen.queryByRole("region", { name: "Talking with Mercury" })).toBeNull();
});

it("changes the key from the settings for talking", async () => {
  fireEvent.click(await screen.findByRole("button", { name: "Change the Ask Mercury shortcut" }));
  fireEvent.keyDown(await screen.findByText("Press the new keys"), { code: "KeyL", key: "l", ctrlKey: true, altKey: true });
  actions.length = 0;
  fireEvent.click(screen.getByRole("button", { name: "Save shortcut" }));
  await waitFor(() =>
    expect(actions[0]?.body).toMatchObject({ group: "personal", values: { askKey: "Control+Alt+L" }, previous: { askKey: "Control+Alt+K" } }),
  );
});
