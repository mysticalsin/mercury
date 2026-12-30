/** Where each part of the section lives: what follows `#mind/` in the address. */
export const places = {
  notes: "notes",
  vault: "notes/vault",
  style: "notes/style",
  meetings: "meetings",
  tasks: "tasks",
  today: "tasks/today",
  graph: "graph",
  brain: "graph/brain",
  mind: "graph/ask",
  genui: "graph/canvas",
  recall: "graph/recall",
  orbs: "automations",
  alerts: "automations/alerts",
  connections: "connections",
  mac: "connections/mac",
  mcp: "connections/mcp",
  models: "connections/models",
  signIn: "connections/sign-in",
  shares: "connections/shares",
  gateway: "enterprise",
} as const;

/** The page that shows something found in the vault, if there is one. */
export function sourceRoute(kind: string, id: string): string | null {
  if (kind === "note") return `notes/open:${encodeURIComponent(id)}`;
  if (kind === "meeting") return `meetings/open:${encodeURIComponent(id)}`;
  if (kind === "task") return places.tasks;
  if (kind === "orb") return places.orbs;
  if (kind === "enterprise") return places.gateway;
  return null;
}

export type Place = keyof typeof places;

export type BrainMotionMode = "balanced" | "high" | "reduced";
