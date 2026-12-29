/// <reference types="vite/client" />
// The pages before sign-in, against made-up answers that follow the door's contract.
import { fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import joinPage from "../../join.html?raw";
import signInPage from "../../sign-in.html?raw";

const sent: [string, any][] = [];
let answers: Record<string, () => Response>;
let place: { hash: string; pathname: string; search: string; replace: ReturnType<typeof vi.fn> };
const replaceState = vi.fn();

const ok = (body: object) => () => Response.json(body);
const no = (status: number, detail: string) => () => Response.json({ detail }, { status });

async function open(page: string, script: "join" | "sign-in", hash = "") {
  document.body.innerHTML = page.split("<body>")[1].split("<script")[0];
  place = { hash, pathname: "/" + script, search: "", replace: vi.fn() };
  replaceState.mockImplementation(() => (place.hash = ""));
  vi.stubGlobal("location", place);
  vi.stubGlobal("history", { replaceState });
  vi.resetModules();
  await (script === "join" ? import("../shell/join.js" as string) : import("../shell/sign-in.js" as string));
}
const input = (label: string) => screen.getByLabelText<HTMLInputElement>(label, { selector: "input" });
const fill = (label: string, value: string) => fireEvent.input(input(label), { target: { value } });
const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
const posted = (path: string) => sent.filter(([to]) => to === path).map(([, body]) => body);

beforeEach(() => {
  sent.length = 0;
  sessionStorage.clear();
  localStorage.clear();
  answers = { server: ok({ name: "Acme", owned: true }) };
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    const path = url.replace("/api/", "");
    if (init?.method === "POST") {
      expect(new Headers(init.headers).get("X-Mercury")).toBe("local");
      sent.push([path, typeof init.body === "string" ? JSON.parse(init.body) : { file: init.body, headers: new Headers(init.headers) }]);
    }
    return (answers[path] ?? no(404, "Not here."))();
  });
});
afterEach(() => vi.unstubAllGlobals());

it("takes the secret out of the address bar at once, keeps it in memory only and uses it with the button", async () => {
  answers["door/link"] = ok({ for: "person", address: "cy@example.com", name: "Cy", workspaces: ["Studio"] });
  answers["door/join"] = ok({ person: { address: "cy@example.com" } });
  await open(joinPage, "join", "#s3cret");
  expect(replaceState).toHaveBeenCalledWith(null, "", "/join");
  await screen.findByRole("heading", { name: "Join Studio" });
  expect(posted("door/link")).toEqual([{ code: "s3cret" }]);
  expect(posted("door/join")).toEqual([]);

  // A password manager sees whose new password this is.
  expect(input("Email address")).toHaveAttribute("autocomplete", "username");
  expect(input("Email address")).toHaveAttribute("readonly");
  expect(input("Email address").value).toBe("cy@example.com");
  expect(input("New password")).toHaveAttribute("autocomplete", "new-password");
  expect(input("New password")).toHaveAttribute("minlength", "12");

  fill("New password", "correct horse battery");
  press("Join");
  await waitFor(() => expect(place.replace).toHaveBeenCalledWith("/"));
  expect(posted("door/join")).toEqual([
    { code: "s3cret", name: "Cy", password: "correct horse battery", device: expect.any(String) },
  ]);
  expect(JSON.stringify([{ ...sessionStorage }, { ...localStorage }])).not.toContain("s3cret");
});

it("asks the first owner for an address, and shows why a join was refused", async () => {
  answers["door/link"] = ok({ for: "owner" });
  answers["door/join"] = no(422, "That password is too common.");
  await open(joinPage, "join", "#first");
  await screen.findByRole("heading", { name: "Set up this server" });
  expect(input("Email address")).not.toHaveAttribute("readonly");
  fill("Email address", "o@example.com");
  fill("Your name", "Olu");
  fill("New password", "password1234");
  press("Join");
  await screen.findByText("That password is too common.");
  expect(posted("door/join")[0]).toMatchObject({ code: "first", address: "o@example.com", name: "Olu" });
  expect(screen.getByRole("button", { name: "Join" })).toBeEnabled();
  expect(place.replace).not.toHaveBeenCalled();
});

it("says when a link is used up or was cut off", async () => {
  answers["door/link"] = no(410, "This link was used already.");
  await open(joinPage, "join", "#old");
  await screen.findByText("This link was used already.");
  await open(joinPage, "join");
  await screen.findByRole("heading", { name: "This link is not complete" });
});

it("signs in with a password a manager can fill, and returns to where the person was", async () => {
  sessionStorage.setItem("mercury.back", "#mind/notes");
  answers["door/sign-in"] = no(401, "That address and password do not match.");
  await open(signInPage, "sign-in");
  await screen.findByRole("heading", { name: "Sign in to Acme" });
  expect(input("Email address")).toHaveAttribute("autocomplete", "username");
  expect(input("Password")).toHaveAttribute("autocomplete", "current-password");
  fill("Email address", "cy@example.com");
  fill("Password", "wrong");
  press("Sign in");
  await screen.findByText("That address and password do not match.");

  answers["door/sign-in"] = ok({});
  fill("Password", "right one, long");
  press("Sign in");
  await waitFor(() => expect(place.replace).toHaveBeenCalledWith("/#mind/notes"));
  expect(posted("door/sign-in")[1]).toEqual({
    address: "cy@example.com", password: "right one, long", device: expect.any(String),
  });
  expect(sessionStorage.getItem("mercury.back")).toBeNull();
});

it("signs in with a code from another device, and says when nobody has joined yet", async () => {
  answers.server = ok({ name: "Acme", owned: false });
  answers["door/device"] = ok({});
  await open(signInPage, "sign-in");
  await screen.findByText(/Nobody has joined this server yet/);
  press("Use a code from another device");
  fill("Code", " 4F7K-99 ");
  press("Sign in");
  await waitFor(() => expect(place.replace).toHaveBeenCalledWith("/"));
  expect(posted("door/device")).toEqual([{ code: "4F7K-99", device: expect.any(String) }]);
});

it("never follows a way back that leads elsewhere", async () => {
  sessionStorage.setItem("mercury.back", "//elsewhere.example");
  answers["door/sign-in"] = ok({});
  await open(signInPage, "sign-in");
  await screen.findByRole("heading", { name: "Sign in to Acme" });
  fill("Email address", "cy@example.com");
  fill("Password", "right one, long");
  press("Sign in");
  await waitFor(() => expect(place.replace).toHaveBeenCalledWith("/"));
});

it("follows the system between light and dark", async () => {
  const listeners: (() => void)[] = [];
  const scheme = { matches: true, addEventListener: (_: string, run: () => void) => listeners.push(run) };
  vi.stubGlobal("matchMedia", () => scheme);
  await open(signInPage, "sign-in");
  expect(document.documentElement.dataset.look).toBe("Light");
  scheme.matches = false;
  listeners.forEach((run) => run());
  expect(document.documentElement.dataset.look).toBe("Graphite");
});

it("offers a restore from a backup to the first owner of a new server, and says what came back", async () => {
  answers["door/link"] = ok({ for: "owner" });
  answers["door/restore"] = ok({ counts: { people: 3, notes: 12, chats: 1, files: 0 }, deleted: 1 });
  await open(joinPage, "join", "#owner-code");
  await screen.findByRole("heading", { name: "Set up this server" });
  press("Restore from a backup");
  const file = new File(["sealed"], "mercury-a.mercurybackup");
  fireEvent.change(input("Backup file"), { target: { files: [file] } });
  fill("Backup key", " ABCD-EFGH ");
  // A file set by a test does not count as filled in, so the form is submitted as it is.
  fireEvent.submit(document.querySelector("form")!);
  await screen.findByRole("heading", { name: "Your backup is back" });
  expect(document.body).toHaveTextContent("3 people");
  expect(document.body).toHaveTextContent("12 notes");
  expect(document.body).toHaveTextContent("stays deleted");
  expect(document.body).toHaveTextContent("Public pages and web addresses for schedules do not come back.");
  const [upload] = posted("door/restore");
  expect(upload.file).toBe(file);
  expect(upload.headers.get("X-Owner-Code")).toBe("owner-code");
  expect(upload.headers.get("X-Backup-Key")).toBe("ABCD-EFGH");
});

it("says after a restore which passwords work and what was not brought back", async () => {
  answers["door/link"] = ok({ for: "owner" });
  const left = "Something in the notes of cy@example.com: A path in it is too long to be kept.";
  const counts = { people: 2, notes: 1, chats: 0, files: 0 };
  answers["door/restore"] = ok({ counts, deleted: 0, missing: [left], olderPasswords: true });
  await open(joinPage, "join", "#owner-code");
  await screen.findByRole("heading", { name: "Set up this server" });
  press("Restore from a backup");
  fireEvent.change(input("Backup file"), { target: { files: [new File(["sealed"], "mercury-a.mercurybackup")] } });
  fill("Backup key", "ABCD-EFGH");
  fireEvent.submit(document.querySelector("form")!);
  await screen.findByRole("heading", { name: "Your backup is back" });
  expect(document.body).toHaveTextContent("Not brought back:");
  expect(document.body).toHaveTextContent(left);
  expect(document.body).toHaveTextContent("as it was on the day of the backup");
  expect(document.body).not.toHaveTextContent("Sign in with your own password");
});

it("offers no restore with a link for somebody else", async () => {
  answers["door/link"] = ok({ for: "person", address: "cy@example.com", name: "Cy", workspaces: [] });
  await open(joinPage, "join", "#s3cret");
  await screen.findByRole("heading", { name: "Choose your password" });
  expect(screen.queryByRole("button", { name: "Restore from a backup" })).toBeNull();
  // It joins nothing, and does not say that it does, and does not ask for a name.
  expect(screen.queryByRole("button", { name: "Join" })).toBeNull();
  expect(screen.queryByLabelText("Your name")).toBeNull();
  expect(screen.getByRole("button", { name: "Set password" })).toBeEnabled();
});
