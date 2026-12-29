import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const mac = {
  view: "main",
  platform: "macos",
  version: "0.1.0",
  inset: 78,
  abilities: ["dock", "notch", "ask", "menuBar", "notifications", "permissions", "pickFolder", "browser", "computerSound"],
};

type Call = [string, Record<string, unknown> | undefined];
const calls: Call[] = [];
let answer: (command: string) => unknown = () => null;

/** Loads a fresh copy of the wrapper, as a page of the app or of a browser would. */
async function load(about?: object) {
  vi.resetModules();
  Object.defineProperty(window, "__MERCURY__", { value: about, configurable: true });
  Object.defineProperty(window, "__TAURI_INTERNALS__", {
    configurable: true,
    value: about && {
      invoke: async (command: string, args?: Record<string, unknown>) => {
        calls.push([command, args]);
        return answer(command);
      },
      transformCallback: () => 1,
      unregisterCallback: () => {},
    },
  });
  return import("../native.ts");
}

beforeEach(() => {
  calls.length = 0;
  answer = () => null;
});
afterEach(() => {
  Object.defineProperty(window, "__MERCURY__", { value: undefined, configurable: true });
});

describe("in a browser", () => {
  it("has no ability and answers unavailable to every call without trying it", async () => {
    const native = await load();
    expect(native.view).toBe("browser");
    expect(native.can("dock")).toBe(false);
    const answers = await Promise.all([
      native.sync({} as never),
      native.surface([]),
      native.letGo(),
      native.showMain(),
      native.toggleAsk(),
      native.testCard(),
      native.notify({ id: "a", title: "b", body: "c" }),
      native.withdraw("a"),
      native.permission("microphone"),
      native.askPermission("microphone"),
      native.permissionSettings("microphone"),
      native.computer(),
      native.openLink("https://example.com"),
      native.reveal("/a"),
      native.pickFolder(),
      native.browse("a", "https://example.com"),
      native.clearBrowser("a"),
      native.confirm("Open"),
      native.frontApp(),
      native.displays(),
      native.stopHearing(),
      native.quit(),
    ]);
    expect(new Set(answers)).toEqual(new Set(["unavailable"]));
    expect(calls).toEqual([]);
    native.onSignal(() => {})();
  });
});

describe("in the Mac app", () => {
  it("offers what the window can do and nothing else", async () => {
    const native = await load(mac);
    expect(native.can("dock")).toBe(true);
    expect(native.can("keepAwake")).toBe(false);
    expect(await native.confirm("Open")).toBe("unavailable");
    answer = (command) => (command === "pick_folder" ? "/Users/me/Plans" : null);
    expect(await native.pickFolder("Choose")).toBe("/Users/me/Plans");
    expect(calls).toEqual([["pick_folder", { title: "Choose" }]]);
  });

  it("keeps the calls of floating windows and of the workspace apart", async () => {
    const main = await load(mac);
    expect(await main.surface([])).toBe("unavailable");
    const dock = await load({ ...mac, view: "dock", abilities: ["links", "reveal"] });
    expect(await dock.sync({} as never)).toBe("unavailable");
    await dock.showMain({ route: "canvas" });
    expect(calls).toEqual([["show_main", { route: "canvas" }]]);
  });

  it("listens for signals to its own window only", async () => {
    const native = await load({ ...mac, view: "notch" });
    native.onSignal(() => {});
    await vi.waitFor(() => expect(calls).toHaveLength(1));
    expect(calls[0]).toEqual([
      "plugin:event|listen",
      { event: "mercury", target: { kind: "WebviewWindow", label: "notch" }, handler: 1 },
    ]);
  });
});

describe("in a company's window", () => {
  const theirs = { ...mac, abilities: ["company", "links", "notifications", "badge"], company: true };

  it("says banners and the number on the icon, and asks the Mac for nothing else", async () => {
    const native = await load(theirs);
    native.onSignal(() => {})();
    expect(await native.sync({} as never)).toBe("unavailable");
    expect(await native.companyWindow("a1")).toBe("unavailable");
    expect(await native.pickFolder()).toBe("unavailable");
    await native.badge(3);
    await native.notify({ id: "a", title: "b", body: "c" });
    expect(calls).toEqual([["badge", { count: 3 }], ["notify", { id: "a", title: "b", body: "c" }]]);
  });
});

describe("banners of the Mac app", () => {
  it("can be asked for the way a page asks for them", async () => {
    await load(mac);
    answer = (command) => (command === "permission" ? "missing" : command === "ask_permission" ? "granted" : null);
    await import("../shell/native-notices.js");
    expect(await Notification.requestPermission()).toBe("granted");
    expect(Notification.permission).toBe("granted");
  });
});
