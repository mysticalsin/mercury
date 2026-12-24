/// <reference types="vite/client" />
import { expect, it, vi } from "vitest";

vi.mock("../shell/state.js", () => ({
  s: { filters: {} }, all: () => [], agents: () => [], get: () => undefined,
  lead: () => undefined, runs: () => [], draw: () => {},
}));

it("leaves no hour under the label of the present time", async () => {
  document.body.innerHTML = '<div id="tip"></div>';
  const { useZone } = await import("../shell/time.js" as string);
  const { todayTimeline } = await import("../shell/timeline.js" as string);
  useZone("UTC");
  vi.useFakeTimers({ now: Date.UTC(2026, 11, 24, 9, 36) });
  const box = document.createElement("div");
  box.innerHTML = todayTimeline(() => "", () => "");
  const shown = [...box.querySelectorAll<HTMLElement>(".times span")]
    .filter((hour) => hour.style.visibility !== "hidden")
    .map((hour) => hour.textContent);
  vi.useRealTimers();
  expect(shown).not.toContain("10 am");
  expect(shown).toContain("8 am");
  expect(shown).toContain("11 am");
});
