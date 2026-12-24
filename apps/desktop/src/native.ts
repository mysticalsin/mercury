// What the Mac app adds to the interface. In a browser every ability is missing and every call
// answers "unavailable", so ask `can` before showing a control.
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type Ability =
  | "dock"
  | "notch"
  | "ask"
  | "menuBar"
  | "shortcuts"
  | "notifications"
  | "permissions"
  | "openAtLogin"
  | "keepAwake"
  | "links"
  | "reveal"
  | "pickFolder"
  | "browser"
  | "confirm"
  | "frontApp"
  | "displays"
  | "computerSound"
  | "haptics"
  | "glass"
  | "reopen"
  | "quit"
  | "tryServer"
  | "companies"
  /** This is a company's window: the page is its server's, and the Mac sends it nothing. */
  | "company"
  | "badge";

export type View = "main" | "dock" | "notch" | "ask" | "browser";
export type Permission = "microphone" | "screenRecording" | "accessibility" | "fullDiskAccess" | "notifications";
export type Access = "granted" | "missing" | "denied";
export type KeepAwake = "off" | "pluggedIn" | "battery" | "always";
export type Unavailable = "unavailable";
export type Native<T> = Promise<T | Unavailable>;

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Item {
  id: string;
  title: string;
}

/** Everything the Mac app needs to know from the interface. Send all of it whenever one part changes. */
export interface Desk {
  /** The screen edge of the dock window, or null to hide it. */
  dock: "Left" | "Right" | null;
  notch: boolean;
  /** Shortcuts that work in every app, written like `Alt+Space`. */
  notchKey: string | null;
  askKey: string | null;
  recordKey: string | null;
  captureKey: string | null;
  askBeforeQuitting: boolean;
  /** The number on the app icon and in the menu bar. Zero shows none. */
  badge: number;
  waiting: Item[];
  working: Item[];
  /** Notifications are paused. */
  paused: boolean;
  /** The notch is turned on, wherever it is drawn. `notch` says that it floats above other apps. */
  notchShown: boolean;
  /** The system material behind the workspace. */
  glass: boolean;
  /** Which of the six icons the Dock and the menu bar show. */
  icon: string;
  /** The display of the dock: empty for the one with the workspace, or a display's name. */
  dockDisplay: string;
  /** The display of the notch: empty for the one with the camera, `window`, or a display's name. */
  notchDisplay: string;
  /** A capsule on every other display too. */
  notchEvery: boolean;
  /** Ask "Record this?" when a microphone comes into use. */
  noticeCalls: boolean;
}

export interface Computer {
  openAtLogin: boolean;
  keepAwake: KeepAwake;
  /** It is being kept awake right now. */
  awake: boolean;
  /** Every window of Mercury asks to be left out of screen sharing. */
  hideFromSharing: boolean;
}

export interface Display {
  id: number;
  name: string;
  frame: Rect;
  menuBar: number;
  /** The camera housing, on displays that have one. */
  notch: Rect | null;
  /** The window that asked is on this display. */
  here?: boolean;
}

export interface FrontApp {
  name: string;
  bundle: string;
  pid: number;
}

export type Signal =
  /** Open an item that was chosen in the menu bar or on a banner. */
  | { type: "show"; id: string }
  | { type: "go"; route: string }
  | { type: "pause"; until: "hour" | "tomorrow" | "always" | "off" }
  /** The window was closed for the first time and Mercury keeps running. */
  | { type: "closed" }
  /** A recording started, paused, went on by a second or ended. */
  | { type: "recording"; on: boolean; paused: boolean; seconds: number }
  /** Room the window buttons need at the left of the top bar. */
  | { type: "inset"; left: number }
  | { type: "downloaded"; path: string; done: boolean }
  | { type: "toggle" }
  /** Talking was chosen in a menu. */
  | { type: "talk" }
  /** Show the sample card. */
  | { type: "test" }
  | { type: "pointer"; inside: boolean; x: number; y: number }
  | { type: "asked"; key: boolean }
  /** Quick capture was asked for, with words to put in it. */
  | { type: "capture"; text: string }
  /** The workspace window is in front of other apps, or no longer is. */
  | { type: "front"; front: boolean }
  | { type: "displays" }
  /** A `mercury://` address. */
  | { type: "link"; kind: "chat" | "page" | "card"; id: string }
  /** The person answered the quit question with "do not ask again". */
  | { type: "stopAsking" }
  /** Show Notch was chosen in the menu. */
  | { type: "notch"; on: boolean }
  | { type: "help"; page: "new" | "guide" }
  | { type: "glass"; on: boolean }
  | { type: "presenting"; mirrored: boolean; fullScreen: boolean };

interface About {
  view: Exclude<View, "browser">;
  /** The name of this window, where there are several of one view. */
  label?: string;
  platform: string;
  version: string;
  inset: number;
  abilities: Ability[];
}

declare global {
  interface Window {
    readonly __MERCURY__?: About;
  }
}

const about = window.__MERCURY__;

export const unavailable: Unavailable = "unavailable";
export const view: View = about?.view ?? "browser";
export const platform = about?.platform ?? "browser";
export const version = about?.version ?? "";
export const inset = about?.inset ?? 0;
export const can = (ability: Ability): boolean => !!about?.abilities.includes(ability);

const floating = view === "dock" || view === "notch" || view === "ask";

async function call<T>(allowed: boolean, command: string, args?: Record<string, unknown>): Native<T> {
  return allowed ? invoke<T>(command, args) : unavailable;
}

/** Messages from the Mac app to this window. Returns a function that stops them. */
export function onSignal(handle: (signal: Signal) => void): () => void {
  if (!about || can("company")) return () => {};
  const listening = listen<Signal>("mercury", (event) => handle(event.payload), {
    target: { kind: "WebviewWindow", label: about.label ?? view },
  });
  return () => void listening.then((stop) => stop());
}

/** Returns the shortcuts that another app already uses. */
export const sync = (desk: Desk) => call<string[]>(can("menuBar"), "sync", { desk });

/** Starts a recording after the question about consent, or stops, pauses or resumes the one under way. */
export const record = (action: "toggle" | "stop" | "pause" | "resume") =>
  call<null>(floating || can("menuBar"), "record", { action });

/** Says which parts of a floating window show something. Clicks elsewhere reach the app behind it. */
export const surface = (parts: Rect[]) => call<null>(floating, "surface", { parts });
/** Hides the quick-ask window, or gives the keyboard back to the app the person was using. */
export const letGo = () => call<null>(floating, "let_go");
/** Brings the workspace forward, with an item or a page to show. */
export const showMain = (what: { item?: string; route?: string } = {}) => call<null>(floating, "show_main", what);
export const toggleAsk = () => call<null>(can("ask"), "toggle_ask");
/** Drops a sample card from the notch. */
export const testCard = () => call<null>(can("notch"), "test_card");

/** Shows a silent banner. The same id replaces the earlier one. Decide about quiet hours first. */
export const notify = (notice: { id: string; title: string; body: string }) =>
  call<null>(can("notifications"), "notify", notice);
export const withdraw = (id: string) => call<null>(can("notifications"), "withdraw", { id });

export const permission = (kind: Permission) => call<Access>(can("permissions"), "permission", { kind });
/** Asks where macOS lets an app ask. Opens System Settings where it does not. */
export const askPermission = (kind: Permission) => call<Access>(can("permissions"), "ask_permission", { kind });
export const permissionSettings = (kind: Permission) => call<null>(can("permissions"), "permission_settings", { kind });

/** The settings that belong to this computer, after an optional change. */
export const computer = (change?: Partial<Pick<Computer, "openAtLogin" | "keepAwake" | "hideFromSharing">>) =>
  call<Computer>(can("openAtLogin"), "computer", { change });

/** Opens a website or mail address in the person's own app. */
export const openLink = (url: string) => call<null>(can("links"), "open_link", { url });
export const reveal = (path: string) => call<null>(can("reveal"), "reveal", { path });
/** Null when the person cancels. */
export const pickFolder = (title?: string) => call<string | null>(can("pickFolder"), "pick_folder", { title });

/** Shows a website in the browser window of one agent. */
export const browse = (agent: string, url: string) => call<null>(can("browser"), "browse", { agent, url });
/** Shows that window, or moves it back, forward or loads the page again. */
export const browserGo = (agent: string, step: "show" | "back" | "forward" | "reload") =>
  call<null>(can("browser"), "browser_go", { agent, step });
/** The websites that keep cookies in one agent's browser. */
export const browserSites = (agent: string) => call<string[]>(can("browser"), "browser_sites", { agent });
/** Removes the cookies, storage and history of one agent's browser. */
export const clearBrowser = (agent: string) => call<null>(can("browser"), "clear_browser", { agent });

/** Asks for Touch ID or the login password. With `opening`, a pass is no proof for a sensitive change. */
export const confirm = (reason: string, opening?: boolean) => call<boolean>(can("confirm"), "confirm", { reason, opening });
export const frontApp = () => call<FrontApp>(can("frontApp"), "front_app");
export const displays = () => call<Display[]>(can("displays"), "displays");

/** Streams what the computer plays as 16 kHz mono samples until `stopHearing`. `ended` means macOS stopped it. */
export function hearComputer(heard: (samples: Float32Array) => void, ended: () => void): Native<null> {
  const sound = new Channel<ArrayBuffer>((bytes) => {
    if (bytes.byteLength) heard(new Float32Array(bytes));
    else ended();
  });
  return call(can("computerSound"), "hear_computer", { sound });
}
export const stopHearing = () => call<null>(can("computerSound"), "stop_hearing");

/** Quits, after a question while agents work. */
export const quit = () => call<null>(can("quit"), "quit");

/** One light tap on the trackpad. */
export const tap = () => call<null>(floating && can("haptics"), "tap");
/** Keeps quick ask open while a file picker has the keyboard. */
export const keepOpen = (keep: boolean) => call<null>(view === "ask", "keep_open", { keep });
/** Closes Mercury and opens it again. */
export const reopen = () => call<null>(can("reopen"), "reopen");

/** The number on the app icon, in a company's window. */
export const badge = (count: number) => call<null>(can("badge"), "badge", { count });
/** Opens the window of a company whose connection was just checked. */
export const companyWindow = (id: string) => call<null>(can("companies"), "company_window", { id });
/** Closes that window and removes what it stored. */
export const companyForget = (id: string) => call<null>(can("companies"), "company_forget", { id });

export interface TriedServer {
  address: string;
  /** The one-time link of the first owner, until there is one. */
  link: string | null;
}
/** A server on this Mac only, to try one out. `start` starts or stops it; without it, only asks. */
export const tryServer = (start?: boolean) => call<TriedServer | null>(can("tryServer"), "try_server", { start });
