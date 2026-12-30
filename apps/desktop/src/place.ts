// Where this window runs and what it may offer. It goes by what the session says, never by the address.
// Everything that needs the person's own computer is in DESK, and `offered` alone decides about it.

/** A server this window talks to. Null on the person's own Mac. */
export interface Server {
  name: string;
  /** This person is the owner of the server. */
  owner: boolean;
}

interface Session {
  server?: Server | null;
  capabilities?: { desk?: boolean };
  user?: { address?: string };
}

/** The controls that need the person's own computer. A server leaves every one of them out. */
export const DESK = {
  hover: "Control of the computer by asking: Settings, Hover, and its row in setup",
  notch: "The notch, its settings and its shortcut",
  dictation: "Dictating into a chat or a meeting, recording a meeting, speech models",
  talk: "Talking to Mercury",
  folders: "Folders of the computer: syncing them, saving into them, choosing the notes folder",
  localTools: "Addresses of local tools",
  computer: "Agents changing files on the computer",
  agentBrowser: "Agent browser windows and the sites that keep cookies",
  codingChats: "Reading the chats of coding assistants from disk",
  assistants: "Connecting Claude Desktop and other programs on the computer",
  macApps: "Copying from apps on the computer",
  localModels: "Model programs on the computer and the plans they sign in to",
  folderBackups: "Backups kept as files on the computer, and everything saved into a folder",
  calendar: "The private address that calendar apps on the computer read",
  openAtLogin: "Opening at login, staying awake, permissions, logs and updates of the computer",
  appLock: "Asking for Touch ID when Mercury opens and after a pause",
} as const;

let server: Server | null = null;
let desk = true;
let address = "";

/** Takes what a session answer says. A Mac says nothing about a server, and may say nothing about its desk. */
export function learn(session: Session): void {
  server = session.server ?? null;
  desk = session.capabilities?.desk !== false;
  address = session.user?.address ?? "";
}

export const onServer = (): Server | null => server;
/** The address this person signed in with, for password managers. */
export const signedInAs = (): string => address;
export const offered = (_control: keyof typeof DESK): boolean => desk;
/** Who holds "on-device only" on and who can change it, in the server's words. Empty while nobody does. */
export const heldBy = (privacy?: { held?: { why: string; who: string } | null } | null): string =>
  privacy?.held ? `${privacy.held.why} ${privacy.held.who}` : "";
/** Where Mercury itself runs, as the words of the interface say it. */
export const here = (): string => (server ? "this server" : "this computer");
/** What a run says while it has no slot yet. */
export const inLine = () => (onServer() ? 'Waiting for the server' : 'Waiting for this Mac')
export const productName = (): string => (server ? "Mercury" : "Mercury Local");
/** Models, privacy and backups belong to the whole server, so only its owner changes them there. */
export const runsTheCompany = (): boolean => !server || server.owner;

export const BACK = "mercury.back";

let ended = false;
/** The session is over, so leaving the page loses nothing and must not be asked about. */
export const sessionEnded = (): boolean => ended;

/** Nobody is signed in: remember where the person was, and ask who they are. */
export function toSignIn(): void {
  try {
    if (location.hash.length > 1) sessionStorage.setItem(BACK, location.hash);
  } catch {
    // Without storage the person lands on the start page.
  }
  ended = true;
  location.replace("/sign-in");
}
