import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import { called, calls, open, signal, workspace } from "./mac.ts";

const face = () => screen.getByRole("button", { name: "Chat with Mercury" });

beforeAll(async () => {
  // jsdom has no layout. One size per part is enough to see what is reported.
  HTMLElement.prototype.getBoundingClientRect = function () {
    const width = this.matches(".agent-dock") ? 56 : this.matches(".float-chat") ? 380 : 0;
    return { x: 540 - width, y: 10, width, height: width, left: 0, top: 0, right: 0, bottom: 0, toJSON() {} };
  };
  document.elementFromPoint = () => face();
  Object.assign(workspace.personal, { hideDock: true });
  await open("dock");
  await screen.findByRole("navigation", { name: "Agent dock" });
});
beforeEach(() => {
  calls.length = 0;
});

it("draws the dock and nothing else, with no chat until an agent is chosen", async () => {
  expect(document.querySelector(".top, .nav-rail, .notch, .float-chat")).toBeNull();
  expect(document.documentElement).toHaveClass("native", "dock-window");
  fireEvent.click(face());
  await waitFor(() => expect(document.querySelector(".float-chat")).not.toBeNull());
  await waitFor(() =>
    expect(called("surface").at(-1)).toEqual({
      parts: [
        { x: 484, y: 10, width: 56, height: 56 },
        { x: 160, y: 10, width: 380, height: 380 },
      ],
    }),
  );
});

it("closes the chat when the person goes to another app", async () => {
  fireEvent.blur(window);
  await waitFor(() => expect(document.querySelector(".float-chat")).toBeNull());
  await waitFor(() => expect(called("surface").at(-1)?.parts).toHaveLength(1));
});

it("follows the pointer that the app reports", async () => {
  const over = vi.fn();
  document.addEventListener("pointerover", over);
  signal({ type: "pointer", inside: true, x: 520, y: 30 });
  await waitFor(() => expect(document.documentElement).toHaveClass("pointed"));
  expect(face()).toHaveAttribute("data-pointed");
  expect(over).toHaveBeenCalledOnce();
  signal({ type: "pointer", inside: false, x: 0, y: 0 });
  await waitFor(() => expect(document.documentElement).not.toHaveClass("pointed"));
  expect(face()).not.toHaveAttribute("data-pointed");
});

it("sends navigation to the workspace window", async () => {
  fireEvent.contextMenu(face());
  fireEvent.click(await screen.findByRole("menuitem", { name: /Open in Mercury/ }).catch(() => screen.getByText("Open in Mercury")));
  await waitFor(() => expect(called("show_main")).toEqual([{ route: "agents/mercury" }]));
  expect(location.hash).toBe("");
});
