// A company with several people, in the Mac window: invitations, removing someone, teams, proof of
// identity, the export and a problem report.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import { answers, called, change, entries, open, session, workspace } from "./mac";

const ws = workspace as any;
const sent: [string, any][] = [];
const posted = (path: string) => sent.filter(([to]) => to === path).map(([, body]) => body);
/** Changes the server refuses until the app's own prompt has been passed. */
let asks: string[] = [];
let identity = { available: true, on: true, mayChange: true };
let exported: any = { state: "none" };

const day = 86_400_000;
const card = {
  address: "ana@example.com",
  takers: ["you@example.com", "cy@example.com"],
  shared: {
    rooms: { count: 2, names: ["Launch"] },
    agents: { count: 1, names: ["Scout"] },
    pages: { count: 0, names: [] },
    schedules: { count: 1, names: ["Morning"] },
    files: { count: 0, names: [] },
    other: { count: 3, names: [] },
    theirs: { count: 1, names: ["Minutes"] },
  },
};

const q = <T extends Element = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const modal = () => q<HTMLDialogElement>("#dialog");
const inDialog = () => within(modal());
const shows = async (words: string) => {
  await waitFor(() => expect(modal().open).toBe(true));
  await waitFor(() => expect(modal()).toHaveTextContent(words));
};
const row = (title: string) => {
  const found = [...document.querySelectorAll<HTMLElement>(".settings-page .setting-row")].find(
    (el) => el.querySelector("h4")?.textContent === title,
  );
  if (!found) throw new Error("No row " + title);
  return found;
};
const press = (name: string | RegExp, box: Element = modal()) =>
  fireEvent.click(within(box as HTMLElement).getByRole("button", { name }));
async function go(route: string) {
  const { navigate } = await import("../shell/state.js" as string);
  navigate(route);
  await waitFor(() => expect(q(".settings-page")?.dataset.section).toBe(route.split("/")[1]));
}
async function manage(name: string, item: string) {
  press("Manage " + name, q(".settings-page"));
  await waitFor(() => expect(document.querySelector("#popover")).not.toBeNull());
  fireEvent.click(within(q("#popover")).getByRole("menuitem", { name: item }));
}

beforeAll(async () => {
  Object.assign(session, {
    server: { name: "Fern", owner: true },
    invitations: [{ id: "third", name: "Field", inviter: "ana", role: "member", expires: Date.now() + 3 * day, expired: false }],
  });
  await open("main");
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    const path = url.replace("/api/", "");
    const body = init?.method === "POST" ? JSON.parse(String(init.body)) : undefined;
    if (body) sent.push([path, body]);
    if (body && asks.includes(path) && !called("confirm").length)
      return Response.json({ detail: "Confirm that it is you first.", proof: "change a role" }, { status: 403 });
    const reply = (): unknown => {
      if (path === "session") return session;
      if (path === "w/studio") return structuredClone(workspace);
      if (path === "w/studio/revision")
        return { workspace: ws.revision, user: ws.userRevision, archive: exported, listener: 1 };
      if (path === "identity") return body ? (Object.assign(identity, { on: body.on }), body) : identity;
      if (path === "exports") return body ? { state: "queued", id: "x1" } : exported;
      if (path === "diagnostics")
        return { files: [], version: "9.9.9", system: "macos 15.5 (aarch64)", errors: ["t ERROR mercury a.rs:1"] };
      if (path === "w/studio/action/people.shared") return card;
      if (path === "w/studio/action/group.save" && body.id) {
        Object.assign(entries.find((e) => e.id === body.id)!, { people: body.people, version: body.version + 1 });
        ws.revision += 1;
      }
      if (body) return {};
    };
    const made = reply();
    return made ? Response.json(made) : Response.json({ detail: "Not here." }, { status: 404 });
  });
});

beforeEach(async () => {
  const { dismiss } = await import("../shell/ui.js" as string);
  q("#alerts")?.replaceChildren();
  sent.length = 0;
  asks = [];
  dismiss();
});

it("shows a waiting invitation at the start, and Not now leaves it for next time", async () => {
  await shows("Field");
  expect(modal()).toHaveTextContent("Open until");
  press("Not now");
  await waitFor(() => expect(modal().open).toBe(false));
  expect(posted("invitations/third")).toEqual([]);
});

it("says until when an invitation is open, and renews one that expired", async () => {
  await change(() => {
    ws.members.push(
      { address: "ana@example.com", role: "member", name: "Ana Lima", title: "", manager: null },
      { address: "cy@example.com", role: "admin", name: "Cy Berg", title: "", manager: null },
    );
    ws.invitations = [
      { address: "bo@example.com", role: "member", expires: Date.now() + day, expired: false },
      { address: "di@example.com", role: "admin", expires: Date.now() - day, expired: true },
    ];
  });
  await go("settings/workspace");
  expect(row("bo@example.com")).toHaveTextContent("until");
  expect(row("di@example.com")).toHaveTextContent("Expired on");
  press("Renew", row("di@example.com"));
  await waitFor(() => expect(posted("w/studio/action/people.invite")).toEqual([{ address: "di@example.com", role: "admin" }]));
  session.invitations = [
    { id: "old", name: "Past", inviter: "ana", role: "member", expires: Date.now() - day, expired: true } as never,
  ];
  const { fire } = await import("../shell/ui.js" as string);
  await fire("invites");
  await shows("expired on");
  expect(inDialog().queryByRole("button", { name: "Join workspace" })).toBeNull();
  expect(inDialog().getByRole("button", { name: "Decline" })).toBeInTheDocument();
});

it("shows what a person shares before removing them, and who takes it over", async () => {
  await go("settings/workspace");
  await manage("Ana Lima", "Remove from workspace");
  await shows("Rooms they own: Launch, 1 more you can’t open");
  const stays = "In other people’s rooms, staying with each room’s owner: Minutes";
  const history = "Earlier versions from before something was shared are deleted";
  for (const words of ["Shared agents: Scout", "Schedules: Morning", "Other shared records: 3", "closed for 30 days", stays, history])
    expect(modal()).toHaveTextContent(words);
  expect(modal()).not.toHaveTextContent("Pages:");
  fireEvent.change(inDialog().getByLabelText("Taken over by"), { target: { value: "cy@example.com" } });
  expect(posted("w/studio/action/people.remove")).toEqual([]);
  fireEvent.submit(q("#dialog form"));
  await waitFor(() =>
    expect(posted("w/studio/action/people.remove")).toEqual([{ address: "ana@example.com", takeover: "cy@example.com" }]),
  );
});

it("asks for Touch ID when the server wants a proof, and changes nothing without it", async () => {
  // From here on it is the person's own Mac, where macOS asks. A server asks for the password.
  const { refresh } = await import("../shell/state.js" as string);
  Object.assign(session, { server: null });
  await refresh(true);
  await go("settings/workspace");
  asks = ["w/studio/action/people.role"];
  answers.confirm = false;
  await manage("Ana Lima", "Make admin");
  await shows("will be an admin");
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(q("#dialog")).toHaveTextContent("Nothing was changed"));
  expect(posted("w/studio/action/people.role")).toHaveLength(1);
  expect(called("confirm")).toEqual([{ reason: "change a role" }]);
  answers.confirm = true;
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(modal().open).toBe(false));
  expect(posted("w/studio/action/people.role")).toHaveLength(2);
});

it("names who is in a team, and saves a change at once with Undo", async () => {
  await change(() => {
    entries.push(
      { kind: "group", id: "g1", version: 2, name: "Editors", people: ["ana@example.com", "cy@example.com"] },
      { kind: "group", id: "g2", version: 1, name: "Nobody", people: [] },
    );
  });
  await go("settings/workspace");
  expect(row("Editors")).toHaveTextContent("Ana, Cy");
  expect(row("Nobody")).toHaveTextContent("No one is in this team");
  press("Manage", row("Editors"));
  await shows("saves at once");
  fireEvent.click(inDialog().getByRole("checkbox", { name: /Cy Berg/ }));
  await waitFor(() =>
    expect(posted("w/studio/action/group.save")).toEqual([
      { name: "Editors", people: ["ana@example.com"], id: "g1", version: 2 },
    ]),
  );
  // Inside the dialog: everything outside an open dialog cannot be clicked.
  await waitFor(() => expect(modal()).toHaveTextContent("Editors saved"));
  expect(q("#alerts")).not.toHaveTextContent("Editors saved");
  press("Undo");
  await waitFor(() =>
    expect(posted("w/studio/action/group.save").at(-1)).toEqual({
      name: "Editors", people: ["ana@example.com", "cy@example.com"], id: "g1", version: 3,
    }),
  );
  await waitFor(() => expect(inDialog().getByRole("checkbox", { name: /Cy Berg/ })).toBeChecked());
});

it("offers to switch the proof off, and says so when this copy cannot ask", async () => {
  await go("settings/privacy");
  const label = "Ask for Touch ID or your Mac’s password";
  await waitFor(() => row(label));
  fireEvent.click(within(row(label)).getByRole("switch"));
  await waitFor(() => expect(posted("identity")).toEqual([{ on: false }]));
  await waitFor(() => expect(within(row(label)).getByRole("switch")).toHaveAttribute("aria-checked", "false"));
  identity = { available: false, on: true, mayChange: true };
  await go("settings/profile");
  await go("settings/privacy");
  await waitFor(() => expect(row(label)).toHaveTextContent("usual confirmation cards"));
  expect(within(row(label)).queryByRole("switch")).toBeNull();
});

it("says how many files the export left out, and proves identity before the download", async () => {
  await go("settings/privacy");
  exported = { state: "ready", id: "x1", records: 4, files: 2, leftOut: 1, size: 100, expires: Date.now() + day };
  await change(() => {});
  await waitFor(() => expect(q(".settings-page")).toHaveTextContent("Your private ZIP is ready"));
  press("Download", q(".settings-page"));
  await shows("1 file left out");
  const clicked = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) {
    sent.push(["download", this.getAttribute("href")]);
  });
  press("Download ZIP");
  await waitFor(() => expect(posted("download")).toEqual(["/api/exports/x1"]));
  expect(sent.map(([to]) => to).indexOf("identity/check")).toBeLessThan(sent.map(([to]) => to).indexOf("download"));
  clicked.mockRestore();
  exported = { state: "none" };
});

it("saves a problem report with the chosen details and pictures, and sends nothing", async () => {
  await change(() => {
    entries.push({
      kind: "job", id: "f".repeat(32), thread: "main", agent: "mercury", agentName: "Mercury", model: "small-model",
      owner: ws.actor, version: 1, created: Date.now(), updated: Date.now(), prompt: "SECRET-PROMPT", status: "failed",
      result: "SECRET-RESULT", steps: [], attachments: [], citations: [],
    });
  });
  const saved: Blob[] = [];
  vi.stubGlobal("URL", Object.assign(URL, { createObjectURL: (blob: Blob) => (saved.push(blob), "blob:x"), revokeObjectURL() {} }));
  const clicked = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
  fireEvent.click(screen.getByRole("button", { name: "Report a problem" }));
  await shows("Mercury sends nothing");
  expect(inDialog().getAllByRole("option").map((el) => el.textContent)).toEqual(["Something is broken", "An idea", "A question"]);
  expect(inDialog().getByRole("checkbox", { name: /version/ })).toBeChecked();
  expect(inDialog().getByRole("checkbox", { name: /last errors/ })).toBeChecked();
  fireEvent.click(inDialog().getByRole("checkbox", { name: /last errors/ }));
  const picture = new File([new Uint8Array([137, 80, 78, 71])], "screen.png", { type: "image/png" });
  fireEvent.paste(inDialog().getByLabelText(/Tell what happened/), { clipboardData: { files: [picture] } });
  await shows("screen.png");
  const note = new File(["x"], "notes.txt", { type: "text/plain" });
  fireEvent.drop(q("#dialog form"), { dataTransfer: { files: [note] } });
  await waitFor(() => expect(q("#alerts")).toHaveTextContent("pictures up to 10 MB"));
  fireEvent.input(inDialog().getByLabelText(/Tell what happened/), { target: { value: "It <stopped>" } });
  sent.length = 0;
  fireEvent.submit(q("#dialog form"));
  await waitFor(() => expect(saved).toHaveLength(1));
  const report = await new Promise<string>((done) => {
    const reader = new FileReader();
    reader.onload = () => done(String(reader.result));
    reader.readAsText(saved[0]);
  });
  for (const words of ["Something is broken", "It &lt;stopped&gt;", "data:image/png;base64,", "Mercury 9.9.9", "macos 15.5", "Mercury · small-model"])
    expect(report).toContain(words);
  for (const left of ["ERROR mercury", "SECRET-PROMPT", "SECRET-RESULT", "notes.txt"]) expect(report).not.toContain(left);
  expect(sent).toEqual([]);
  clicked.mockRestore();
});
