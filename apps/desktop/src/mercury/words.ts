// Plain names for the ids the server sends, and small text helpers shared by the pages.

const NAMES: Record<string, string> = {
  notes__search: "Search notes",
  links__scan_unlinked: "Find missing links",
  tasks__list: "Check open tasks",
  tasks__create: "Add tasks",
  skills__list: "List skills",
  mercury__remember: "Keep a memory",
  note: "Note",
  meeting: "Meeting",
  task: "Task",
  orb: "Automation",
  skill: "Skill",
  entity: "Name",
  world: "Knowledge",
  experience: "Activity",
  observation: "Pattern",
  mental_model: "Summary",
  causal: "Direct link",
  semantic: "Similar words",
  temporal: "Close in time",
  unlinked_mention: "Mention without a link",
  orb_owner: "Added by an automation",
  deadline: "Deadline",
  security: "Security",
  meeting_followup: "Meeting follow-up",
  enterprise_push: "To send",
  knowledge_bridge: "Possible link",
};

/** "tasks__create" reads "Add tasks". An id without a name of its own loses its underscores. */
export function plain(id: string): string {
  const words = id.replace(/_+/g, " ").trim();
  return NAMES[id] ?? words.charAt(0).toUpperCase() + words.slice(1);
}

/** What joins two items on a map. Here "entity" means both name the same thing. */
export const linkName = (kind: string) => (kind === "entity" ? "Same name" : plain(kind));

export const count = (n: number, thing: string, things = `${thing}s`) => `${n} ${n === 1 ? thing : things}`;

const STARTS: Record<string, string> = {
  "schedule */15 * * * *": "every 15 minutes",
  "schedule */30 * * * *": "every 30 minutes",
  "schedule 0 * * * *": "every hour",
  "event note.created": "when a note is added",
  "event task.created": "when a task is added",
  "event meeting.created": "when a meeting is added",
};
export const WEEKDAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/** "schedule 30 9 * * 1" reads "every Monday at 09:30". One without simple words stays as it is written. */
export function starts(trigger: string): string {
  const [, minute, hour, days] = /^schedule (\d+) (\d+) \* \* (\*|1-5|[0-7])$/.exec(trigger) ?? [];
  if (!days) return STARTS[trigger] ?? trigger;
  const day = days === "*" ? "every day" : days === "1-5" ? "Monday to Friday" : `every ${WEEKDAYS[Number(days) % 7]}`;
  return `${day} at ${hour.padStart(2, "0")}:${minute.padStart(2, "0")}`;
}

/** One line of plain text from Markdown, without a heading that repeats the title. */
export function preview(body: string, title: string): string {
  return body
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => {
      if (!l || l === "---") return false;
      return !(/^#{1,6}\s/.test(l) && l.replace(/^#+\s+/, "").toLowerCase() === title.trim().toLowerCase());
    })
    .map((l) =>
      l
        .replace(/^(?:>\s*)+(?:\[!\w+\][+-]?\s*)?/, "")
        .replace(/^#{1,6}\s+/, "")
        .replace(/^- \[[ xX]\]\s+/, "")
        .replace(/^[-*]\s+/, "")
        .replace(/\*\*([^*]+)\*\*/g, "$1")
        .replace(/`([^`]+)`/g, "$1")
        .replace(/\[\[([^\]|]+)(?:\|([^\]]+))?\]\]/g, (_, target, alias) => alias || target),
    )
    .join(" ");
}
