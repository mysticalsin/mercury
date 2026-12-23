import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ConstellationCanvas } from "../mercury/components/ConstellationCanvas";

describe("the mind graph map with reduced motion", () => {
  it("is drawn again when it is dragged or reset, without an animation loop", () => {
    const fillRect = vi.fn();
    const context = new Proxy({ fillRect } as Record<string, unknown>, {
      get: (target, key) => target[key as string] ?? (() => ({ width: 0 })),
      set: () => true,
    });
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(context as never);
    const frames = vi.spyOn(window, "requestAnimationFrame");
    const { container } = render(<ConstellationCanvas nodes={[]} edges={[]} colorMode="fact_type" motionMode="reduced" />);
    const map = container.querySelector("canvas")!;
    fillRect.mockClear();
    fireEvent.pointerDown(map, { clientX: 10, clientY: 10 });
    fireEvent.pointerMove(map, { clientX: 60, clientY: 40 });
    expect(fillRect).toHaveBeenCalled();
    fillRect.mockClear();
    fireEvent.pointerUp(map, { clientX: 60, clientY: 40 });
    fireEvent.click(screen.getByRole("button", { name: "Reset" }));
    expect(fillRect).toHaveBeenCalled();
    expect(frames).not.toHaveBeenCalled();
  });
});
