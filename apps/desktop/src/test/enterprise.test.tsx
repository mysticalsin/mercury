import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import type { VaultOverview } from "../mercury/api/client";
import { EnterpriseGatewayView } from "../mercury/views/EnterpriseGatewayView";

let asked: string[];

beforeEach(() => {
  asked = [];
  vi.restoreAllMocks();
  vi.spyOn(globalThis, "fetch").mockImplementation(async (input) => {
    asked.push(String(input));
    return new Response("{}", { status: 200 });
  });
});

it("says that the address is missing before it opens the sign-in page", async () => {
  const say = vi.fn();
  render(
    <EnterpriseGatewayView
      overview={{ notes: [], folders: [], smart_folders: [], skills: [] } as unknown as VaultOverview}
      enterprise={null}
      onEnterpriseChange={vi.fn()}
      onRefresh={vi.fn()}
      say={say}
    />,
  );
  asked.length = 0;
  fireEvent.click(await screen.findByRole("button", { name: "Sign in with browser" }));
  expect(say).toHaveBeenCalledWith("Enter the Enterprise Brain address first.");
  expect(screen.getByRole("textbox", { name: "Enterprise Brain address" })).toHaveFocus();
  expect(asked.filter((path) => path.includes("browser"))).toEqual([]);
});
