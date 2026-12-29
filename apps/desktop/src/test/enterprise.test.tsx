import { fireEvent, render, screen } from "@testing-library/react";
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
