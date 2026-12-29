/// <reference types="vite/client" />
// A schedule said in one sentence: the zone it names, and an honest word when the time was not read.
import { expect, it } from "vitest";

const propose = async (sentence: string) => {
  const { propose } = await import("../shell/schedule-language.js" as string);
  const agent = { id: "a1", name: "Mercury", lead: true, permission: "Ask first" };
  const found = propose(sentence, { agent, agents: [agent], models: [], folders: [], zone: "America/Bahia" });
  const [, runs, time] = found.why.find((row: string[]) => row[0] === "Time");
  return { ...found.values, runs, time };
};

it("reads the zone a sentence names", async () => {
  for (const sentence of ["every Monday at 9 Paris time review the sales pipeline",
    "every Friday at 17:00 (Europe/Paris) review the sales pipeline"]) {
    expect(await propose(sentence)).toMatchObject({ zone: "Europe/Paris", prompt: "review the sales pipeline",
      time: "The time and the zone you wrote." });
  }
  expect((await propose("every day at 9 check the mail")).zone).toBe("America/Bahia");
});

it("says that it could not read a time or a zone, and never that none was named", async () => {
  expect((await propose("tous les lundis à 8h30 prépare ma semaine")).time).toContain("I could not read the time");
  expect((await propose("every Monday at 9 Eastern time review the pipeline")).time).toContain("I could not read the time zone");
  expect((await propose("sort my inbox")).time).toContain("You named no time");
});

it("says on which days it would run", async () => {
  expect((await propose("every Monday at 9 review the pipeline")).runs).toBe("Mon · 09:00 · America/Bahia");
  expect((await propose("every 2 hours check the mail")).runs).toBe("Every 2 hours · 08:00–20:00 · America/Bahia");
  expect((await propose("sort my inbox")).runs).toBe("Daily · 07:00 · America/Bahia");
});

it("names the two things a schedule does about a missed time by what they do", async () => {
  const { awayWords } = await import("../shell/schedule-language.js" as string);
  expect(awayWords("Skip")).toBe("Wait until the next time is due");
  expect(awayWords("Wait")).toBe("Run it once when Mercury is back");
});

it("a zone after a time in the middle of the sentence is not passed over", async () => {
  for (const sentence of ["check the mail every day at 9 CET", "review the pipeline every Monday at 9 Eastern time",
    "check the mail every 2 hours UTC",
    "check the mail every day at 9 eastern time"]) {
    expect((await propose(sentence)).time).toContain("I could not read the time zone");
  }
});
