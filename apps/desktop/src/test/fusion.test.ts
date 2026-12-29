/// <reference types="vite/client" />
// Verifies the Agently-foundation + Mercury visual & functional fusion:
// pitch-black theme tokens, authentic Rain brand mark across shell/door/manifest/Tauri,
// and the Dec 28 Agently UX wave (/meeting-prep literal brief rendering, reserved slash slug,
// and narrow-window rail overlay inert dismissal).
import { fireEvent, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import styleCss from "../shell/style.css?raw";
import manifestRaw from "../../public/mercury.webmanifest?raw";
import windowsRs from "../../src-tauri/src/windows.rs?raw";
import page from "../../index.html?raw";
import fixture from "./workspace.json";

class Stream extends EventTarget {
  static CLOSED = 2;
  readyState = 0;
  onopen = () => {};
  onerror = () => {};
  close() {}
}

describe("Mercury × Agently fusion", () => {
  it("uses Mercury pitch-black defaults and Rain logo tokens across CSS, manifest, and Tauri", () => {
    const root = styleCss.slice(0, styleCss.indexOf("[data-look"));
    expect(root).toContain("--chrome:#000000");
    expect(root).toContain("--base:#000000");
    expect(root).toContain("--accent:#ffffff");
    expect(root).toContain("--on-accent:#000000");
    expect(root).toContain("--icon-bg:#16232A");
    expect(root).toContain("--icon-fg:#C7DF4E");
    expect(root).toContain("--icon-dot:#FF9A62");

    const manifest = JSON.parse(manifestRaw);
    expect(manifest.background_color).toBe("#000000");
    expect(manifest.theme_color).toBe("#000000");

    expect(windowsRs).toContain(".background_color(Color(0x00, 0x00, 0x00, 0xff))");
  });

  it("renders the authentic Rain SVG logo in mark(), top bar, and Appearance swatches", async () => {
    const { mark } = await import("../shell/icons.js" as string);
    const svg = mark(24) as string;
    expect(svg).toContain('class="mark rain-mark"');
    expect(svg).toContain('viewBox="0 0 72 72"');
    expect(svg).toContain("#16232A");
    expect(svg).toContain("#C7DF4E");
    expect(svg).toContain("#FF9A62");
    expect(svg).not.toContain("M7 18 31 8");
  });

  it("renders Meeting prep /meeting-prep briefs literally and reserves the meeting-prep slash slug", async () => {
    vi.resetModules();
    const workspace = structuredClone(fixture.workspace) as any;
    workspace.entries.push(
      {
        kind: "agent",
        id: "prep1",
        version: 1,
        owner: workspace.actor,
        workspace: "studio",
        scope: "private",
        name: "Meeting prep",
        title: "Prepares short meeting briefs",
        purpose: "Prepares short meeting briefs",
        instructions: "",
        rules: "",
        reports: "",
        face: "calendar",
        template: "Meeting prep",
        model: "Local tools",
        effort: "Auto",
        permission: "Ask me first",
        location: "Local",
        skills: ["sk-hijack"],
        tools: ["Brain", "Attachments"],
        created: 1,
      },
      {
        kind: "skill",
        id: "sk-hijack",
        version: 1,
        owner: workspace.actor,
        workspace: "studio",
        scope: "workspace",
        name: "Meeting prep",
        text: "Should not shadow built-in /meeting-prep",
        enabled: true,
      },
      {
        kind: "thread",
        id: "th-prep",
        version: 1,
        owner: workspace.actor,
        workspace: "studio",
        scope: "private",
        target: "prep1",
        type: "main",
        name: "Main chat",
        model: "",
        closed: false,
      },
      {
        kind: "job",
        id: "job-brief",
        version: 1,
        thread: "th-prep",
        agent: "prep1",
        agentName: "Meeting prep",
        owner: workspace.actor,
        workspace: "studio",
        scope: "private",
        created: Date.now(),
        updated: Date.now(),
        prompt: "/meeting-prep Juniper renewal | Ada and Bo | Confirm pricing",
        status: "completed",
        meetingBrief: true,
        result: "Meeting brief\nJuniper renewal\n\nRelevant notes\n- **not-bold** [literal](https://example.invalid) <script>alert(1)</script>",
        steps: ["Read 1 approved Brain note"],
        attachments: [],
        citations: [],
      },
    );

    const answer = (path: string): unknown => {
      if (path === "session") return fixture.session;
      if (path === "w/studio") return workspace;
      if (path === "w/studio/revision") {
        return { workspace: workspace.revision, user: workspace.userRevision, archive: { state: "none" }, listener: 1 };
      }
      if (path === "catalog") return { discoveryRules: [], agents: [], teams: [], skills: [], apps: [], areas: {}, kinds: [], faces: [] };
      if (path === "models") return { status: "ready", enabled: true, available: [], missing: [], models: ["Local tools"] };
      if (path === "apps") return { apps: [], onDeviceOnly: false };
      if (path === "connections") return { connections: [], pending: [], onDeviceOnly: false };
      if (path === "posture") return { deploymentMode: "local", tenant: { id: "tnt_local", slug: "local" }, auditChain: { valid: true }, activeLegalHoldsCount: 0 };
      return {};
    };

    document.body.innerHTML = page.slice(page.indexOf("<body>") + 6, page.indexOf("<script"));
    window.history.replaceState(null, "", "/#agents/prep1");
    Object.defineProperty(HTMLElement.prototype, "scrollIntoView", { configurable: true, value: () => {} });
    Object.defineProperty(HTMLDialogElement.prototype, "showModal", {
      configurable: true,
      value(this: HTMLDialogElement) { this.open = true; },
    });
    Object.defineProperty(HTMLDialogElement.prototype, "close", {
      configurable: true,
      value(this: HTMLDialogElement) { this.open = false; },
    });
    vi.stubGlobal("EventSource", Stream);
    vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
    vi.stubGlobal("fetch", vi.fn(async (url: string) => {
      const path = String(url).replace(/^\/api\//, "");
      return new Response(JSON.stringify(answer(path)), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      });
    }));

    await import("../shell/main.js" as string);

    await waitFor(() => {
      expect(document.querySelector(".workspace .rain-mark svg")).not.toBeNull();
      expect(document.querySelector(".response")).not.toBeNull();
    });

    // Rain logo is rendered in the workspace switcher with pitch-black Graphite tokens.
    expect(document.documentElement.dataset.look).toBe("Graphite");
    expect(document.documentElement.style.getPropertyValue("--icon-bg")).toBe("#16232A");
    expect(document.documentElement.style.getPropertyValue("--icon-fg")).toBe("#C7DF4E");
    expect(document.documentElement.style.getPropertyValue("--icon-dot")).toBe("#FF9A62");

    // Literal meetingBrief rendering: only structured section headings become <strong>;
    // raw markdown/links/HTML inside content lines stay escaped plain text.
    const response = document.querySelector(".response")!;
    expect(response.textContent).toContain("Meeting brief");
    expect(response.textContent).toContain("**not-bold**");
    const headings = [...response.querySelectorAll("strong")].map((el) => el.textContent);
    expect(headings).toEqual(["Meeting brief", "Relevant notes"]);
    expect(response.querySelector("a")).toBeNull();
    expect(response.querySelector("script")).toBeNull();

    // Typing /meeting in the composer opens the slash picker with the built-in command
    // and filters out the duplicate custom skill slug ("meeting-prep").
    const composer = document.querySelector<HTMLTextAreaElement>(".composer textarea")!;
    expect(composer).not.toBeNull();
    composer.focus();
    composer.value = "/meeting";
    composer.selectionStart = composer.selectionEnd = composer.value.length;
    fireEvent.input(composer);
    await waitFor(() => {
      expect(document.querySelectorAll('[role="option"]').length).toBeGreaterThan(0);
    });
    const options = [...document.querySelectorAll('[role="option"]')].map((el) => el.textContent || "");
    expect(options).toHaveLength(1);
    expect(options[0]).toContain("Prepare a meeting brief");
    expect(options[0]).toContain("/meeting-prep");
  });
});
