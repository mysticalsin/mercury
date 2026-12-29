/// <reference types="vite/client" />
// Orca + T3 Parallel Coding Workspace (#code):
// approved local git repos, parallel worktree creation with optional Hindsight context pack,
// unified & side-by-side diff viewer, per-file revert confirmation, live terminal toggle with
// BYOS CLI detection + Stop button, explicit Review & Commit gate, and honest empty/unavailable states.
import { fireEvent, waitFor } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

class Stream extends EventTarget {
  static CLOSED = 2;
  readyState = 0;
  onopen = () => {};
  onerror = () => {};
  close() {}
}

const workspace = structuredClone(fixture.workspace) as any;
const requests: [string, string, any][] = [];

let mode: "normal" | "empty" | "unavailable" = "normal";
let worktreesState = [
  {
    id: "wt-main",
    repoName: "mercury",
    repoLabel: "mercury",
    repoRoot: "/tmp/mercury",
    path: "/tmp/mercury",
    branch: "main",
    headSha: "a8b77b6",
    isMain: true,
    isManaged: false,
    dirtyCount: 0,
    hasContextFile: false,
    running: false,
    lastExitCode: null,
  },
  {
    id: "wt-auth",
    repoName: "mercury",
    repoLabel: "mercury",
    repoRoot: "/tmp/mercury",
    path: "/tmp/mercury/.mercury-worktrees/feat-auth",
    branch: "feat/auth",
    headSha: "c0ffee1",
    isMain: false,
    isManaged: true,
    dirtyCount: 2,
    hasContextFile: true,
    running: false,
    lastExitCode: 0,
  },
];

let diffState = {
  worktreePath: "/tmp/mercury/.mercury-worktrees/feat-auth",
  branch: "feat/auth",
  totalFiles: 2,
  totalAdditions: 2,
  totalDeletions: 1,
  files: [
    {
      path: "src/auth.rs",
      status: "modified",
      additions: 1,
      deletions: 1,
      binary: false,
      hunks: [
        {
          header: "@@ -10,3 +10,3 @@",
          oldStart: 10,
          oldCount: 3,
          newStart: 10,
          newCount: 3,
          lines: [
            { kind: "context", oldLine: 10, newLine: 10, text: "pub fn verify() {" },
            { kind: "del", oldLine: 11, newLine: null, text: "    legacy_cookie();" },
            { kind: "add", oldLine: null, newLine: 11, text: "    scoped_session();" },
          ],
        },
      ],
    },
    {
      path: "src/notes.rs",
      status: "added",
      additions: 1,
      deletions: 0,
      binary: false,
      hunks: [
        {
          header: "@@ -0,0 +1,1 @@",
          oldStart: 0,
          oldCount: 0,
          newStart: 1,
          newCount: 1,
          lines: [{ kind: "add", oldLine: null, newLine: 1, text: "// Hindsight recall hook" }],
        },
      ],
    },
  ],
};

let terminalState = {
  worktreeId: "wt-auth",
  running: false,
  program: "git",
  args: ["status", "--short"],
  exitCode: 0,
  startedAt: 1766793600000,
  endedAt: 1766793600200,
  lines: [
    { seq: 1, stream: "stdout", text: " M src/auth.rs", at: 1766793600100 },
    { seq: 2, stream: "stdout", text: "?? src/notes.rs", at: 1766793600150 },
  ],
};

function answer(path: string, method: string, body: any): { status?: number; json: unknown } {
  if (path === "session") return { json: fixture.session };
  if (path === "w/studio") return { json: workspace };
  if (path === "w/studio/revision") {
    return { json: { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 } };
  }
  if (path === "w/studio/worktrees" && method === "GET") {
    if (mode === "unavailable") {
      return { status: 403, json: { detail: "Parallel git worktrees are only available on this Mac in local desk mode." } };
    }
    if (mode === "empty") {
      return {
        json: {
          available: true,
          repos: [],
          worktrees: [],
          clis: [{ id: "claude", command: "claude", available: false, path: null }],
        },
      };
    }
    return {
      json: {
        available: true,
        repos: [{ name: "mercury", path: "/tmp/mercury", branch: "main", headSha: "a8b77b6", dirtyCount: 0 }],
        worktrees: worktreesState,
        clis: [
          { id: "claude", command: "claude", available: true, path: "/usr/local/bin/claude" },
          { id: "codex", command: "codex", available: false, path: null },
        ],
      },
    };
  }
  if (path === "w/studio/worktrees" && method === "POST") {
    const created = {
      id: "wt-new",
      repoName: "mercury",
      repoLabel: body.repo || "mercury",
      repoRoot: "/tmp/mercury",
      path: `/tmp/mercury/.mercury-worktrees/${body.branch}`,
      branch: body.branch,
      headSha: "a8b77b6",
      isMain: false,
      isManaged: true,
      dirtyCount: 0,
      hasContextFile: Boolean(body.contextQuery),
      running: false,
      lastExitCode: null,
    };
    worktreesState = [...worktreesState, created];
    return { json: { ok: true, worktree: created } };
  }
  if (path.endsWith("/diff") && method === "GET") {
    return { json: diffState };
  }
  if (path.endsWith("/terminal") && method === "GET") {
    return { json: terminalState };
  }
  if (path.endsWith("/run") && method === "POST") {
    terminalState = {
      worktreeId: "wt-auth",
      running: false,
      program: body.program,
      args: body.args || [],
      exitCode: 0,
      startedAt: 1766793601000,
      endedAt: 1766793601100,
      lines: [...terminalState.lines, { seq: 3, stream: "stdout", text: `ran ${body.program} ${(body.args || []).join(" ")}`, at: 1766793601050 }],
    };
    return { json: { ok: true, terminal: terminalState } };
  }
  if (path.endsWith("/stop") && method === "POST") {
    terminalState = { ...terminalState, running: false };
    return { json: { ok: true, stopped: true, terminal: terminalState } };
  }
  if (path.endsWith("/revert") && method === "POST") {
    diffState = {
      ...diffState,
      files: diffState.files.filter((f) => f.path !== body.path),
      totalFiles: diffState.files.filter((f) => f.path !== body.path).length,
    };
    return { json: { ok: true, reverted: body.path } };
  }
  if (path.endsWith("/commit") && method === "POST") {
    return { json: { ok: true, receipt: { sha: "deadbeef1234", branch: "feat/auth", message: body.message, filesCommitted: (body.files || []).length || 1 } } };
  }
  if (path.startsWith("w/studio/worktrees/") && method === "DELETE") {
    const id = path.split("/").at(-1);
    worktreesState = worktreesState.filter((w) => w.id !== id);
    return { json: { ok: true, deleted: id } };
  }
  return { json: {} };
}

const q = (selector: string) => document.querySelector<HTMLElement>(selector)!;
const qa = (selector: string) => [...document.querySelectorAll<HTMLElement>(selector)];

beforeAll(async () => {
  document.body.innerHTML = new DOMParser().parseFromString(page, "text/html").body.innerHTML;
  vi.stubGlobal("EventSource", Stream);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.stubGlobal("fetch", vi.fn(async (input: string, init?: RequestInit) => {
    const path = input.replace("/api/", "");
    const method = (init?.method || "GET").toUpperCase();
    const body = typeof init?.body === "string" ? JSON.parse(init.body) : init?.body;
    requests.push([method, path, body]);
    const res = answer(path, method, body);
    return new Response(JSON.stringify(res.json), {
      status: res.status || 200,
      headers: { "Content-Type": "application/json" },
    });
  }));
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {} }));
  location.hash = "#code";
  await import("../shell/main.js" as string);
  await waitFor(() => expect(document.querySelector(".code-shell")).not.toBeNull());
});

it("lists repos and parallel worktrees, creates a worktree with Hindsight context, inspects unified and side-by-side diffs, toggles live terminal, and commits reviewed changes", async () => {
  await waitFor(() => expect(q(".code-wt-list").textContent).toContain("feat/auth"));
  expect(q('.nav-rail [aria-label="Code"]')).toHaveAttribute("aria-current", "page");

  // Select managed worktree & inspect unified diff
  fireEvent.click(q('[data-cmd="code-select"][data-key="wt-auth"]'));
  await waitFor(() => expect(q(".code-diff-view").textContent).toContain("scoped_session();"));
  expect(q(".code-diff-view").textContent).toContain("legacy_cookie();");

  // Toggle side-by-side diff mode
  fireEvent.click(q('[data-cmd="code-diff-mode"][data-key="split"]'));
  await waitFor(() => expect(qa(".code-split-row").length).toBeGreaterThan(0));
  fireEvent.click(q('[data-cmd="code-diff-mode"][data-key="unified"]'));

  // Revert second file after confirmation (and verify Cancel button says "Cancel", not "danger")
  fireEvent.click(q('[data-cmd="code-revert"][data-key="src/notes.rs"]'));
  await waitFor(() => expect(q("dialog").textContent).toContain("src/notes.rs"));
  expect(q('dialog footer [data-cmd="dismiss"]').textContent).toBe("Cancel");
  fireEvent.submit(q("dialog form"));
  await waitFor(() => expect(requests.some(([m, p, b]) => m === "POST" && p === "w/studio/worktrees/wt-auth/revert" && b.path === "src/notes.rs")).toBe(true));

  // Toggle live terminal, inspect output, verify honest BYOS CLI detection, and run an explicit command
  fireEvent.click(q('[data-cmd="code-tab"][data-key="terminal"]'));
  await waitFor(() => expect(q(".code-term-log").textContent).toContain("M src/auth.rs"));
  expect(q(".code-cli-bar").textContent).toContain("claude");
  expect(q(".code-cli-bar").textContent).toContain("Not installed");

  const cmdInput = q("[data-code-cmd-input]") as HTMLInputElement;
  fireEvent.input(cmdInput, { target: { value: "git diff --stat" } });
  fireEvent.click(q('[data-cmd="code-run-cmd"]'));
  await waitFor(() => expect(requests.some(([m, p, b]) => m === "POST" && p === "w/studio/worktrees/wt-auth/run" && b.program === "git" && b.args?.[0] === "diff")).toBe(true));
  await waitFor(() => expect(q(".code-term-log").textContent).toContain("ran git diff --stat"));

  // Review & Commit: verify XSS filename is escaped, unchecking all files is refused, then commit cleanly
  diffState = {
    ...diffState,
    files: [
      ...diffState.files,
      { path: 'evil/<img src=x onerror=alert(1)>.rs', status: "added", additions: 1, deletions: 0, binary: false, hunks: [] },
    ],
  };
  fireEvent.click(q('[data-cmd="code-tab"][data-key="diff"]'));
  const commitBtn = await waitFor(() => {
    const el = document.querySelector<HTMLElement>('[data-cmd="code-commit"]');
    expect(el).not.toBeNull();
    return el!;
  });
  fireEvent.click(commitBtn);
  const msgInput = await waitFor(() => {
    const el = q("dialog").querySelector<HTMLInputElement>('input[name="message"]');
    expect(el).not.toBeNull();
    return el!;
  });
  expect(q("dialog").querySelector("img")).toBeNull();
  // Unchecking all checkboxes MUST refuse committing (never silently git add -A)
  for (const cb of qa('dialog input[type="checkbox"]') as HTMLInputElement[]) {
    if (cb.checked) fireEvent.click(cb);
  }
  const commitsBefore = requests.filter(([m, p]) => m === "POST" && p.endsWith("/commit")).length;
  fireEvent.input(msgInput, { target: { value: "should not commit empty selection" } });
  fireEvent.submit(q("dialog form"));
  expect(requests.filter(([m, p]) => m === "POST" && p.endsWith("/commit")).length).toBe(commitsBefore);

  // Re-check first file and commit cleanly
  fireEvent.click(qa('dialog input[type="checkbox"]')[0]);
  fireEvent.input(msgInput, { target: { value: "feat(auth): replace legacy cookie with scoped session" } });
  fireEvent.submit(q("dialog form"));
  await waitFor(() => expect(requests.some(([m, p, b]) => m === "POST" && p === "w/studio/worktrees/wt-auth/commit" && b.message.includes("scoped session"))).toBe(true));

  // Create a new parallel worktree with Hindsight Context Pack auto-injection
  fireEvent.click(q('[data-cmd="code-new"]'));
  const branchInput = await waitFor(() => {
    const el = q("dialog").querySelector<HTMLInputElement>('input[name="branch"]');
    expect(el).not.toBeNull();
    return el!;
  });
  const ctxInput = q("dialog").querySelector<HTMLInputElement>('input[name="contextQuery"]')!;
  fireEvent.input(branchInput, { target: { value: "feat/hindsight-cache" } });
  fireEvent.input(ctxInput, { target: { value: "vault cache invalidation" } });
  fireEvent.submit(q("dialog form"));
  await waitFor(() => expect(requests.some(([m, p, b]) => m === "POST" && p === "w/studio/worktrees" && b.branch === "feat/hindsight-cache" && b.contextQuery === "vault cache invalidation")).toBe(true));
  await waitFor(() => expect(q(".code-wt-list").textContent).toContain("feat/hindsight-cache"));
});

it("shows honest empty and unavailable states when no local git repos are connected or when worktrees are disabled on server", async () => {
  mode = "empty";
  fireEvent.click(q('[data-cmd="code-refresh"]'));
  await waitFor(() => expect(q(".code-empty").textContent).toContain("No connected git repositories"));

  mode = "unavailable";
  fireEvent.click(q('[data-cmd="code-refresh"]'));
  await waitFor(() => expect(q(".code-empty").textContent).toContain("local desk mode"));
});
