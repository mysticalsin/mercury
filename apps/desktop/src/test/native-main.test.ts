import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import { actions, answers, called, calls, change, entries, job, open, signal, workspace } from "./mac.ts";

const id = "a".repeat(32);

beforeAll(async () => {
  location.hash = "#agents";
  await open("main");
  await screen.findByRole("navigation", { name: "Main" });
});
beforeEach(() => {
  calls.length = 0;
  actions.length = 0;
});

it("leaves the dock and the notch to their own windows and makes room for the window buttons", async () => {
  expect(document.querySelector(".agent-dock, .notch")).toBeNull();
  expect(document.documentElement.style.getPropertyValue("--window-inset")).toBe("78px");
  signal({ type: "inset", left: 0 });
  await waitFor(() => expect(document.documentElement.style.getPropertyValue("--window-inset")).toBe("0px"));
  expect(document.querySelector(".top")).toHaveAttribute("data-tauri-drag-region", "deep");
});

it("tells the app about settings and work, once per change", async () => {
  await change(() => entries.push(job({ id, prompt: "Compare\n suppliers" })));
  await waitFor(() => expect(called("sync")).toHaveLength(1));
  expect(called("sync")[0].desk).toEqual({
    dock: "Right",
    notch: true,
    notchKey: "Alt+Space",
    askKey: "Meta+Shift+Space",
    askBeforeQuitting: true,
    badge: 0,
    waiting: [],
    working: [{ id, title: "Mercury · Compare suppliers" }],
    paused: false,
  });
  await change(() => {});
  await new Promise((done) => setTimeout(done, 50));
  expect(called("sync")).toHaveLength(1);
});

it("hides what agents work on while details are hidden", async () => {
  await change(() => (workspace.personal.discreet = true));
  await waitFor(() => expect(called("sync")).toHaveLength(1));
  expect(called("sync")[0].desk).toMatchObject({ badge: 0, working: [{ id, title: "Details are hidden" }] });
  await change(() => (workspace.personal.discreet = false));
});

it("says when another app already uses a shortcut", async () => {
  answers.sync = ["Alt+Space"];
  await change(() => (workspace.personal.quitWarning = false));
  expect(await screen.findByText(/Another app uses ⌥ Space/)).toBeInTheDocument();
  answers.sync = [];
});

it("opens what was chosen in the menu bar", async () => {
  signal({ type: "go", route: "settings/notch" });
  await waitFor(() => expect(location.hash).toBe("#settings/notch"));
  signal({ type: "show", id });
  await waitFor(() => expect(location.hash).toBe("#agents/mercury/main"));
  signal({ type: "show", id: "b".repeat(32) });
  expect(await screen.findByText("This is no longer here.")).toBeInTheDocument();
});

it("pauses and resumes notifications from the menu bar", async () => {
  signal({ type: "pause", until: "hour" });
  await waitFor(() => expect(actions).toHaveLength(1));
  const { group, values } = actions[0].body as { group: string; values: { pause: number } };
  expect(group).toBe("personal");
  expect(values.pause / 60000 - Date.now() / 60000).toBeCloseTo(60, 0);
  signal({ type: "pause", until: "off" });
  await waitFor(() => expect(actions).toHaveLength(2));
  expect(actions[1].body.values).toEqual({ pause: 0 });
});

it("shows a banner only when notifications.js would, and never in quiet hours", async () => {
  vi.spyOn(document, "hasFocus").mockReturnValue(false);
  const finish = (version: number, status: string) =>
    change(() => entries.splice(entries.findIndex((item) => item.id === id), 1, job({ id, version, status, result: "Done" })));
  await change(() => Object.assign(workspace.personal, { banners: true, dropCards: false, notify: "Everything" }));
  await finish(2, "completed");
  await waitFor(() => expect(called("notify")).toEqual([{ id: "studio-" + id, title: "Mercury Local", body: "An agent finished" }]));

  signal({ type: "show", id: "studio-" + id });
  await waitFor(() => expect(called("withdraw")).toEqual([{ id: "studio-" + id }]));

  const minutes = new Date().getUTCHours() * 60 + new Date().getUTCMinutes();
  const clock = (value: number) => {
    const at = (value + 1440) % 1440;
    return `${String(Math.floor(at / 60)).padStart(2, "0")}:${String(at % 60).padStart(2, "0")}`;
  };
  await finish(3, "running");
  await change(() => Object.assign(workspace.personal, { zone: "UTC", quiet: "Custom", quietStart: clock(minutes - 60), quietEnd: clock(minutes + 60) }));
  calls.length = 0;
  await finish(4, "failed");
  await new Promise((done) => setTimeout(done, 80));
  expect(called("notify")).toEqual([]);
  vi.mocked(document.hasFocus).mockRestore();
});

it("sets up this computer and asks macOS for access", async () => {
  Object.assign(answers, {
    computer: { openAtLogin: false, keepAwake: "off", awake: false },
    permission: "missing",
    ask_permission: "granted",
  });
  location.hash = "#settings/devices";
  const login = await screen.findByRole("switch", { name: "Open when you log in" });
  expect(screen.getByText(/^Only files you add/), "the Mac app has no server to start").toHaveTextContent(/are available here\.$/);
  await waitFor(() => expect(screen.getByRole("switch", { name: "Open when you log in" })).toBeEnabled());
  expect(login).toHaveAttribute("aria-checked", "false");
  fireEvent.click(screen.getByRole("switch", { name: "Open when you log in" }));
  await waitFor(() => expect(called("computer")).toContainEqual({ change: { openAtLogin: true } }));
  fireEvent.change(screen.getByRole("combobox", { name: "Keep this Mac awake" }), { target: { value: "pluggedIn" } });
  await waitFor(() => expect(called("computer")).toContainEqual({ change: { keepAwake: "pluggedIn" } }));

  const row = screen.getByText("Microphone").closest(".setting-row") as HTMLElement;
  await waitFor(() => expect(row.isConnected ? row : screen.getByText("Microphone").closest(".setting-row")).toHaveTextContent("Not allowed yet"));
  fireEvent.click((screen.getByText("Microphone").closest(".setting-row") as HTMLElement).querySelector("button") as HTMLElement);
  await waitFor(() => expect(called("ask_permission")).toEqual([{ kind: "microphone" }]));
});

it("offers to show a finished download in Finder", async () => {
  signal({ type: "downloaded", path: "/Users/me/Downloads/report.pdf", done: true });
  fireEvent.click(await screen.findByRole("button", { name: "Show in Finder" }));
  await waitFor(() => expect(called("reveal")).toEqual([{ path: "/Users/me/Downloads/report.pdf" }]));
  signal({ type: "downloaded", path: "", done: false });
  expect(await screen.findByText("The download did not finish.")).toBeInTheDocument();
});

it("never calls a finished download a failure", async () => {
  document.querySelector("#alerts")!.replaceChildren();
  signal({ type: "downloaded", path: "", done: true });
  expect(await screen.findByText("Saved to your Downloads folder.")).toBeInTheDocument();
  expect(screen.queryByText("The download did not finish.")).toBeNull();
  expect(screen.queryByRole("button", { name: "Show in Finder" })).toBeNull();
});

it("says that Mercury goes on after the first close, where macOS allows notices", async () => {
  answers.permission = "granted";
  signal({ type: "closed" });
  await waitFor(() => expect(called("notify")).toHaveLength(1));
  expect(called("notify")[0].title).toBe("Mercury is still running");
  answers.permission = "missing";
  signal({ type: "closed" });
  await waitFor(() => expect(called("permission")).toHaveLength(2));
  expect(called("notify")).toHaveLength(1);
});

it("sends a test card to the notch window", async () => {
  location.hash = "#settings/notch";
  fireEvent.click(await screen.findByRole("button", { name: "Send a test" }));
  await waitFor(() => expect(called("test_card")).toHaveLength(1));
});

it("adds, toggles saves on, and removes a Mac folder via native pickFolder", async () => {
  answers.pick_folder = "/Users/me/Documents/BoardDocs";
  location.hash = "#settings/devices";
  await screen.findByRole("button", { name: "Manage folders" });
  // Wait for async storage/tidy status redraw before clicking.
  await waitFor(() => expect(screen.getByRole("button", { name: "Manage folders" }).isConnected).toBe(true));
  fireEvent.click(screen.getByRole("button", { name: "Manage folders" }));
  await waitFor(() => expect(location.hash).toBe("#brain/folders"));

  fireEvent.click(await screen.findByRole("button", { name: /Add folder from this computer/i }));
  fireEvent.click(await screen.findByRole("button", { name: /Choose folder/i }));
  await waitFor(() => expect(called("pick_folder")).toHaveLength(1));

  const pathInput = screen.getByLabelText("Folder path") as HTMLInputElement;
  const labelInput = screen.getByLabelText("Display label") as HTMLInputElement;
  await waitFor(() => expect(pathInput.value).toBe("/Users/me/Documents/BoardDocs"));
  expect(labelInput.value).toBe("BoardDocs");

  fireEvent.submit(pathInput.closest("form") as HTMLFormElement);
  expect(await screen.findByText("/Users/me/Documents/BoardDocs")).toBeInTheDocument();

  fireEvent.click(await screen.findByRole("button", { name: "Allow saves" }));
  await waitFor(() => expect(screen.getByRole("button", { name: "Turn off saves" })).toBeInTheDocument());

  fireEvent.click(screen.getByRole("button", { name: "Remove BoardDocs" }));
  fireEvent.click(await screen.findByRole("button", { name: "Remove folder" }));
  await waitFor(() => expect(screen.queryByText("/Users/me/Documents/BoardDocs")).toBeNull());
});
