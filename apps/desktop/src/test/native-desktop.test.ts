import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it } from "vitest";
import { actions, answers, called, calls, change, entries, job, open, signal, workspace } from "./mac.ts";

const dialog = () => document.querySelector("#dialog[open]") as HTMLElement;
const close = () => fireEvent.click(document.querySelector('#dialog[open] [data-cmd="dismiss"]') as HTMLElement);

beforeAll(async () => {
  location.hash = "#agents";
  Object.assign(answers, {
    computer: { openAtLogin: false, keepAwake: "off", awake: false },
    permission: "missing",
    ask_permission: "missing",
    diagnostics: { files: [], logs: 2048 },
    displays: [{ id: 1, name: "Studio", frame: { x: 0, y: 0, width: 2560, height: 1440 }, menuBar: 24, notch: null }],
  });
  await open("main");
  await screen.findByRole("navigation", { name: "Main" });
});
beforeEach(() => {
  calls.length = 0;
  actions.length = 0;
});

it("sends the icon, the displays and the window material to the app", async () => {
  await change(() => Object.assign(workspace.personal, { icon: "Sage", dockDisplay: "Studio", notchEvery: true }));
  await waitFor(() => expect(called("sync").at(-1)?.desk).toMatchObject({ icon: "Sage", dockDisplay: "Studio", notchEvery: true, notchShown: true, glass: true }));
  await change(() => (workspace.personal.look = "Light"));
  await waitFor(() => expect(called("sync").at(-1)?.desk).toMatchObject({ glass: false }));
  await change(() => (workspace.personal.look = "Graphite"));
});

it("keeps the notch and the dock inside the window when asked, with no windows of their own", async () => {
  expect(document.querySelector(".agent-dock, .notch")).toBeNull();
  await change(() => Object.assign(workspace.personal, { notchPlace: "Window", dockPlace: "Window" }));
  await waitFor(() => expect(document.querySelector(".notch")).not.toBeNull());
  expect(document.querySelector(".agent-dock")).not.toBeNull();
  expect(called("sync").at(-1)?.desk).toMatchObject({ notch: false, dock: null, notchKey: null, notchShown: true });
  await change(() => Object.assign(workspace.personal, { notchPlace: "Screen", dockPlace: "Screen" }));
  await waitFor(() => expect(document.querySelector(".agent-dock, .notch")).toBeNull());
});

it("marks the material, and only shows details again when the screen is no longer mirrored", async () => {
  signal({ type: "glass", on: true });
  await waitFor(() => expect(document.documentElement).toHaveAttribute("data-glass"));
  signal({ type: "glass", on: false });
  await waitFor(() => expect(document.documentElement).not.toHaveAttribute("data-glass"));
  await change(() => entries.push(job({ id: "c".repeat(32), prompt: "Secret plan" })));
  signal({ type: "presenting", mirrored: true, fullScreen: false });
  await waitFor(() => expect(called("sync").at(-1)?.desk).toMatchObject({ working: [{ title: "Details are hidden" }] }));
  signal({ type: "presenting", mirrored: false, fullScreen: false });
  await waitFor(() => expect(JSON.stringify(called("sync").at(-1)?.desk)).toContain("Secret plan"));
});

it("turns the notch off from the View menu", async () => {
  signal({ type: "notch", on: false });
  await waitFor(() => expect(actions).toHaveLength(1));
  expect(actions[0].body).toMatchObject({ group: "personal", values: { notch: false } });
});

it("opens what a link names and nothing else", async () => {
  signal({ type: "link", kind: "chat", id: "mercury" });
  await waitFor(() => expect(location.hash).toBe("#agents/mercury"));
  signal({ type: "link", kind: "page", id: "mercury" });
  expect(await screen.findByText("This is no longer here.")).toBeInTheDocument();
  expect(actions).toEqual([]);
});

it("says inside the app that closing the window keeps Mercury running", async () => {
  signal({ type: "closed" });
  await waitFor(() => expect(dialog()).toHaveTextContent("Closing the window does not quit"));
  close();
});

it("shows what is new from the Help menu", async () => {
  signal({ type: "help", page: "new" });
  await waitFor(() => expect(dialog()).toHaveTextContent("Answer an approval card in the notch"));
  close();
  signal({ type: "help", page: "guide" });
  await waitFor(() => expect(dialog()).toHaveTextContent("Before you start"));
  close();
});

it("undoes a change to this Mac", async () => {
  location.hash = "#settings/devices";
  await waitFor(() => expect(screen.getByRole("switch", { name: "Open when you log in" })).toBeEnabled());
  expect(screen.getByText("Version 0.1.0")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("switch", { name: "Open when you log in" }));
  fireEvent.click(await screen.findByRole("button", { name: "Undo" }));
  await waitFor(() => expect(called("computer")).toContainEqual({ change: { openAtLogin: false } }));
});

it("shows how much the logs hold and clears them only after a yes", async () => {
  const row = () => screen.getByText("Logs and caches").closest(".setting-row") as HTMLElement;
  await waitFor(() => expect(row()).toHaveTextContent("2.05 KB"));
  fireEvent.click(screen.getByRole("button", { name: "Clear logs" }));
  await waitFor(() => expect(dialog()).toHaveTextContent("Clear the logs?"));
  expect(actions).toEqual([]);
  answers.diagnostics = { files: [], logs: 0 };
  fireEvent.click(dialog().querySelector('[type="submit"]') as HTMLElement);
  await waitFor(() => expect(row()).toHaveTextContent("Nothing to clear"));
  expect(actions.map((action) => action.path)).toEqual(["diagnostics/clear"]);
});

it("chooses the display of the dock, the built-in choice first", async () => {
  location.hash = "#settings/dock";
  // The page is drawn again once the app has named the displays, so look the list up each time.
  const list = () => screen.getByRole("combobox", { name: "Dock display" }) as HTMLSelectElement;
  const texts = () => [...list().options].map((option) => option.textContent);
  await waitFor(() => expect(texts()).toContain("Studio"));
  expect(texts()[0]).toBe("With the Mercury window");
  fireEvent.change(list(), { target: { value: "" } });
  await waitFor(() => expect(actions.at(-1)?.body).toMatchObject({ values: { dockDisplay: "" } }));
});

it("says where the notch really is", async () => {
  location.hash = "#settings/notch";
  const row = () => screen.getByRole("switch", { name: "Show the notch" }).closest(".setting-row") as HTMLElement;
  await waitFor(() => expect(row()).toHaveTextContent("above other apps"));
  await change(() => (Object.assign(workspace.personal, { notchPlace: "Window" })));
  await waitFor(() => expect(row()).toHaveTextContent("Within this window"));
  expect(row()).not.toHaveTextContent("above other apps");
  await change(() => (Object.assign(workspace.personal, { notchPlace: "Screen" })));
});

it("counts agents at work in the foot bar, not their tasks", async () => {
  await change(() => entries.push(job({ id: "d".repeat(32) }), job({ id: "e".repeat(32) })));
  await waitFor(() => expect(document.querySelector(".statusbar")).toHaveTextContent("1 working"));
});

it("offers to reopen once a permission that needs it has been asked for", async () => {
  const row = () => screen.getByText("Screen Recording").closest(".setting-row") as HTMLElement;
  location.hash = "#settings/devices";
  await waitFor(() => expect(row()).toHaveTextContent("Not allowed yet"));
  expect(row()).not.toHaveTextContent("Reopen to finish");
  fireEvent.click(row().querySelector('[data-cmd="allow-access"]') as HTMLElement);
  await waitFor(() => expect(row()).toHaveTextContent("Reopen to finish"));
  expect(row()).toHaveTextContent("remove it with the minus button");
  // The Microphone list of macOS has switches only.
  const microphone = () => screen.getByText("Microphone").closest(".setting-row") as HTMLElement;
  calls.length = 0;
  fireEvent.click(microphone().querySelector('[data-cmd="allow-access"]') as HTMLElement);
  await waitFor(() => expect(called("ask_permission")).toHaveLength(1));
  await waitFor(() => expect(called("permission").length).toBeGreaterThanOrEqual(4));
  expect(microphone()).not.toHaveTextContent("minus button");
  fireEvent.click(row().querySelector('[data-cmd="reopen-mac"]') as HTMLElement);
  await waitFor(() => expect(dialog()).toHaveTextContent(/tasks? (is|are) running and stop/));
  fireEvent.click(screen.getByRole("button", { name: "Quit and reopen" }));
  await waitFor(() => expect(called("reopen")).toHaveLength(1));
});

it("marks a shortcut that another app holds until macOS accepts it", async () => {
  answers.sync = ["Meta+Shift+Space"];
  location.hash = "#settings/profile";
  await change(() => (workspace.personal.quitWarning = false));
  expect(await screen.findByText(/Not working: macOS or another app uses it/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("switch", { name: "Ask Mercury shortcut" }));
  await waitFor(() => expect(actions.at(-1)?.body).toMatchObject({ values: { askShortcut: false } }));
  answers.sync = [];
});

it("turns the quit question off and quits when the person asks not to be asked again", async () => {
  signal({ type: "stopAsking" });
  await waitFor(() => expect(called("quit")).toHaveLength(1));
  expect(actions[0].body).toMatchObject({ values: { quitWarning: false } });
});

it("keeps every text colour at 4.5 to 1 over the window material, whatever lies behind", async () => {
  const [base, material] = await Promise.all([import("../shell/style.css?raw"), import("../shell/native.css?raw")]);
  const tint = Number(material.default.match(/var\(--chrome\) (\d+)%,transparent/)?.[1]) / 100;
  expect(tint).toBeGreaterThan(0);
  const light = (rgb: number[]) =>
    rgb.map((c) => c / 255).map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4))
      .reduce((sum, c, at) => sum + c * [0.2126, 0.7152, 0.0722][at], 0);
  const rgb = (hex: string) => [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));
  const rules = base.default.match(/^:root[^{]*\{[^}]*\}/gm) ?? [];
  const value = (rule: string, name: string) => rule.match(new RegExp(`--${name}:(#[0-9a-f]{6})`))?.[1];
  const dark = rules.filter((rule) => !rule.includes('"Light"') && value(rule, "chrome"));
  expect(dark.length).toBeGreaterThanOrEqual(4);
  for (const rule of dark)
    for (const name of ["text", "soft", "muted", "quiet"]) {
      const text = value(rule, name) ?? value(rules[0] ?? "", name) ?? "";
      // The brightest thing the material can let through is white.
      const behind = rgb(value(rule, "chrome") ?? "").map((c) => c * tint + 255 * (1 - tint));
      expect((light(rgb(text)) + 0.05) / (light(behind) + 0.05), `${name} in ${rule.slice(0, 30)}`).toBeGreaterThanOrEqual(4.5);
    }
});
