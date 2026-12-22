/** Where each part of the section lives: what follows `#mind/` in the address. */
export const places = {
  notes: "notes",
  meetings: "meetings",
  tasks: "tasks",
  graph: "graph",
  brain: "graph/brain",
  mind: "graph/ask",
  genui: "graph/canvas",
  orbs: "automations",
  alerts: "automations/alerts",
  connections: "connections",
  mac: "connections/mac",
  mcp: "connections/mcp",
  gateway: "enterprise",
} as const;

export type Place = keyof typeof places;

export type BrainMotionMode = "balanced" | "high" | "reduced";
