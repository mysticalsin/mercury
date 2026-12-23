// A file change under a reply, from the moment it is on record.
import { expect, it } from "vitest";
import { commandCards } from "../shell/computer.js";
import { s } from "../shell/state.js";

it("says nothing about a change until the file is written", () => {
  const change = (status: string) => ({ kind: "change", id: status, job: "j1", owner: "me", status, target: "/tmp/" + status });
  (s as any).ws = { actor: "me", entries: [change("writing"), change("done")] };
  const shown = commandCards({ id: "j1" });
  expect(shown).toContain("/tmp/done");
  expect(shown).not.toContain("/tmp/writing");
});
