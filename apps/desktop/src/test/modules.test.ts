import { afterEach, expect, it } from "vitest";
import { day, summarize } from "../shell/activity-data.js";
import { readAgents } from "../shell/import-reader.js";
import { useZone } from "../shell/time.js";

afterEach(() => useZone("Automatic"));

it("reads only plain instructions from a chosen folder", async () => {
  const opened: string[] = [];
  const files = [
    "Sample/AGENTS.md",
    "Sample/lookup.py",
    "Sample/tokens/skill.md",
    "Sample/.env",
    "Sample/private/SOUL.md",
    "Sample/.git/agent.json",
    "Sample/auth/AGENTS.md",
    "Sample/.github/copilot-instructions.md",
    "Sample/.claude/agents/reader.md",
  ].map((path) => ({
    webkitRelativePath: path,
    size: 40,
    arrayBuffer: async () => {
      opened.push(path);
      return new TextEncoder().encode("Keep a travel journal.").buffer;
    },
  }));
  const { roles } = await readAgents(files, true);
  expect(opened).toEqual(["Sample/AGENTS.md", "Sample/.github/copilot-instructions.md", "Sample/.claude/agents/reader.md"]);
  expect(roles.map((role: { origin: string }) => role.origin)).toEqual(["Markdown", "Copilot", "Markdown"]);
});

it("counts a year of messages and reported usage across a 23-hour day", () => {
  useZone("America/Los_Angeles");
  const at = Date.parse("2025-03-10T11:00Z");
  const start = Date.parse("2025-03-09T08:00Z");
  const today = Date.parse("2025-03-10T07:00Z");
  const mine = { owner: "a", prompt: "Hello", created: start, id: "test", agentName: "Reader" };
  const year = summarize(
    [
      { ...mine, created: start - 1 },
      { ...mine, answer: "A reply", answerAt: today },
      { ...mine, created: today - 1, usage: { prompt_eval_count: 2, eval_count: 8 }, usageAt: today },
      { ...mine, created: at - 364 * day },
      { ...mine, created: at - 365 * day },
      { ...mine, created: at + 1 },
      { ...mine, schedule: "once", usage: { prompt_eval_count: 4, eval_count: 0 }, usageAt: today },
      { ...mine, retryOf: "x", usage: { prompt_eval_count: 3 }, usageAt: today },
      { ...mine, parentJob: "x" },
      { ...mine, toolCall: { name: "Read" } },
      { ...mine, proposal: { tool: "email" } },
      { ...mine, owner: "b", usage: { prompt_eval_count: 99, eval_count: 22 }, usageAt: today },
    ],
    "a",
    at,
  );
  expect(year).toMatchObject({ messages: 5, active: 4, streak: 3, tokens: 14, counts: 2, incomplete: 1, peak: { messages: 2 } });
  expect(year.days).toHaveLength(365);
  expect(year.days.slice(-3).map((d: { messages: number }) => d.messages)).toEqual([1, 2, 1]);
  expect(summarize([mine], "a", at).streak).toBe(1);
});
