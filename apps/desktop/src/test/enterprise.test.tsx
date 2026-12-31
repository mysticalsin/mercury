import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { beforeEach, expect, it, vi } from "vitest";
import type { EnterpriseStatus, VaultOverview } from "../mercury/api/client";
import { EnterpriseGatewayView } from "../mercury/views/EnterpriseGatewayView";
import { MeetingsView } from "../mercury/views/MeetingsView";

let asked: string[];

beforeEach(() => {
  asked = [];
  vi.restoreAllMocks();
  vi.spyOn(globalThis, "fetch").mockImplementation(async (input) => {
    asked.push(String(input));
    return new Response("{}", { status: 200 });
  });
});

it("shows no department server screen until an address is set, and leads to a company connection", async () => {
  render(
    <EnterpriseGatewayView
      overview={{ notes: [], folders: [], smart_folders: [], skills: [] } as unknown as VaultOverview}
      enterprise={{ connected: false, targets: [], recentPushes: [] }}
      onEnterpriseChange={vi.fn()}
      onRefresh={vi.fn()}
      say={vi.fn()}
    />,
  );
  expect(await screen.findByRole("heading", { name: "Connect to a company" })).toBeInTheDocument();
  expect(screen.queryByRole("textbox", { name: "Enterprise Brain address" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Sign in with browser" })).toBeNull();
  expect(screen.getByText("Done in Mercury on a Mac, in the list of workspaces")).toBeInTheDocument();
});

it("offers no sending to a department where no address is set", () => {
  const meeting = { id: "m1", title: "Sync", date: "2026-12-22", attendees: [], summary: "", decisions: [], actionItems: [],
    risks: [], questions: [], ontologyCandidates: [], transcript: "", created: "", updated: "", version: "v1" };
  const show = (serverUrl?: string) =>
    render(
      <MeetingsView overview={{ meetings: [meeting] } as never} enterprise={{ connected: false, serverUrl, targets: [], recentPushes: [] }}
        onSetupSpeech={vi.fn()} onRefresh={vi.fn()} say={vi.fn()} />,
    );
  const without = show();
  expect(screen.getByRole("button", { name: "Edit" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Send to department" })).toBeNull();
  without.unmount();
  show("https://old.example/bridge");
  expect(screen.getByRole("button", { name: "Send to department" })).toBeInTheDocument();
});

it("says that the address is missing before it opens the sign-in page", async () => {
  const say = vi.fn();
  render(
    <EnterpriseGatewayView
      overview={{ notes: [], folders: [], smart_folders: [], skills: [] } as unknown as VaultOverview}
      enterprise={{ connected: false, serverUrl: "https://old.example/bridge", targets: [], recentPushes: [] }}
      onEnterpriseChange={vi.fn()}
      onRefresh={vi.fn()}
      say={say}
    />,
  );
  // The screen is there because an address is set; the person empties the field.
  fireEvent.change(await screen.findByRole("textbox", { name: "Enterprise Brain address" }), { target: { value: "" } });
  asked.length = 0;
  fireEvent.click(screen.getByRole("button", { name: "Sign in with browser" }));
  expect(say).toHaveBeenCalledWith("Enter the Enterprise Brain address first.");
  expect(screen.getByRole("textbox", { name: "Enterprise Brain address" })).toHaveFocus();
  expect(asked.filter((path) => path.includes("browser"))).toEqual([]);
});

it("keeps the sign-in card after Sign out, so that the person can sign in again", async () => {
  function Page() {
    const [enterprise, setEnterprise] = useState<EnterpriseStatus | null>({
      connected: true, serverUrl: "https://old.example/bridge", email: "kim@example.org", targets: [], recentPushes: [] });
    return (
      <EnterpriseGatewayView
        overview={{ notes: [], folders: [], smart_folders: [], skills: [] } as unknown as VaultOverview}
        enterprise={enterprise} onEnterpriseChange={setEnterprise} onRefresh={vi.fn()} say={vi.fn()} />
    );
  }
  vi.spyOn(globalThis, "fetch").mockImplementation(async (input) => {
    const at = String(input);
    const answer = at.includes("enterprise/status")
      ? { connected: true, serverUrl: "https://old.example/bridge", email: "kim@example.org", targets: [], recentPushes: [] }
      : at.includes("suggestions") ? { connected: true, rules: [], suggestions: [] } : {};
    return new Response(JSON.stringify(answer), { status: 200 });
  });
  render(<Page />);
  fireEvent.click(await screen.findByRole("button", { name: "Sign out" }));
  expect(await screen.findByRole("textbox", { name: "Enterprise Brain address" })).toHaveValue("https://old.example/bridge");
  expect(screen.getByRole("button", { name: "Sign in with browser" })).toBeInTheDocument();
});

/** The Enterprise page of a server that says this about itself. */
const gateway = (more: object = {}, config: object = {}) => {
  const posture = {
    ok: true, deploymentMode: "local", isolationModel: "pooled", actor: "you@example.com", role: "owner", tenantsCount: 1,
    activeLegalHoldsCount: 0, uptimeSeconds: 1, auditChain: { valid: true, totalEvents: 0 }, cutOff: false, ...more,
    tenant: { id: "tnt_local", slug: "local", name: "Local", status: "active",
      config: { dataResidency: "local", airGapped: false, retentionDays: 2555, allowedOidcIssuers: [], allowedAudiences: [], ...config } },
  };
  vi.spyOn(globalThis, "fetch").mockImplementation(async (input) => {
    const at = String(input);
    const answer = at.includes("enterprise/posture") ? posture
      : at.includes("audit/verify") ? { ok: true, verification: posture.auditChain }
      : at.includes("enterprise/audit") ? { ok: true, events: [], chain: posture.auditChain }
      : at.includes("legal-holds") ? { ok: true, holds: [] } : at.endsWith("enterprise/tenants") ? { ok: true, tenants: [posture.tenant] } : {};
    return new Response(JSON.stringify(answer), { status: 200 });
  });
  render(
    <EnterpriseGatewayView
      overview={{ notes: [], folders: [], smart_folders: [], skills: [] } as unknown as VaultOverview}
      enterprise={{ connected: false, targets: [], recentPushes: [] }}
      onEnterpriseChange={vi.fn()} onRefresh={vi.fn()} say={vi.fn()}
    />,
  );
};
const tab = (name: RegExp) => fireEvent.click(screen.getByRole("tab", { name }));

it("names every field of the governance card for a screen reader", async () => {
  gateway();
  expect(await screen.findByTestId("lb-legal-hold-input")).toHaveAttribute("aria-label", "Hold reason");
  // Words that only stand in an empty field are gone as soon as something is typed.
  const nameless = () =>
    [...document.querySelectorAll<HTMLInputElement>("input,select,textarea")]
      .filter((field) => !field.getAttribute("aria-label") && !field.labels?.length)
      .map((field) => field.placeholder || field.outerHTML.slice(0, 160));
  for (const each of screen.getAllByRole("tab")) {
    fireEvent.click(each);
    await waitFor(() => expect(each).toHaveAttribute("aria-selected", "true"));
    expect(nameless()).toEqual([]);
  }
});

it.each([
  ["everything is held back", { cutOff: true }, { airGapped: true }, "Air-Gapped Egress Lock"],
  ["agents follow the rule of the whole server", { cutOff: false }, { airGapped: true }, "Air-Gapped, except agents’ runs"],
  ["nothing is locked", { cutOff: false }, { airGapped: false }, "SSRF + Review Guarded"],
])("names the lock by what it does: %s", async (_, posture, config, words) => {
  gateway(posture, config);
  expect(await screen.findByText(words)).toBeInTheDocument();
});

it("says beside the switch that agents of a tenant follow the rule of the whole server", async () => {
  gateway({ deploymentMode: "saas" });
  await screen.findByTestId("lb-legal-hold-input");
  tab(/Policy/);
  expect((await screen.findByTestId("lb-tenant-airgap-toggle")).closest("label")).toHaveTextContent(
    "Agents’ runs follow the rule of the whole server",
  );
  cleanup();
  gateway();
  await screen.findByTestId("lb-legal-hold-input");
  tab(/Policy/);
  expect((await screen.findByTestId("lb-tenant-airgap-toggle")).closest("label")).not.toHaveTextContent("Agents’ runs");
});

it("tells the status bar what a check of the audit chain found", async () => {
  const changed = vi.fn();
  window.addEventListener("mercury-posture-changed", changed);
  gateway();
  fireEvent.click(await screen.findByRole("button", { name: /Verify/ }));
  await waitFor(() => expect(changed).toHaveBeenCalledTimes(1));
  window.removeEventListener("mercury-posture-changed", changed);
});
