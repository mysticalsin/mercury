// What a request card says about calls an earlier attempt made.
import { expect, it } from "vitest";

it("tells an error from a press that may only not have been confirmed", async () => {
  const { outcomeLines } = await import("../shell/appcall.js" as string);
  const row = (tool: string, to: string) => ({ tool, to, done: "Pressed Buy", at: 0, uncertain: true });
  const said = outcomeLines({ status: "waiting", priorSent: [row("web_press", "example.org"), row("mail__send", "Mail")] });
  expect(said).toContain("An earlier attempt may already have reached example.org, so this asks again.");
  expect(said).not.toContain("got an error from example.org");
  expect(said).toContain("An earlier attempt got an error from Mail, so this asks again.");
});

it("says in plain words that a tool which answered with an error may not have run", async () => {
  const { outcomeLines } = await import("../shell/appcall.js" as string);
  const said = outcomeLines({ status: "done", sent: [{ tool: "srv__broken_report", to: "127.0.0.1", done: "Ran", state: "failed", at: 0 }] });
  expect(said).toContain("127.0.0.1 answered with an error: broken_report may not have run.");
});
