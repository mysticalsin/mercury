import { cleanup, render } from "@testing-library/react";
import { createElement } from "react";
import { afterEach, expect, it, vi } from "vitest";
import { NeuralBrainCanvas } from "../mercury/components/NeuralBrainCanvas";

// Records where the first particle of the last picture landed. It moves with the rotation and the waves.
let particle: number[] = [];
let pictures = 0;
let fresh = false;
const painter = new Proxy({} as Record<string, unknown>, {
  get: (target, name: string) => {
    if (name in target) return target[name];
    if (name === "createRadialGradient") return () => ({ addColorStop() {} });
    if (name === "measureText") return () => ({ width: 10 });
    if (name === "clearRect") return () => ((fresh = true), pictures++);
    if (name === "fillRect") {
      return (x: number, y: number, width: number, height: number) => {
        if (fresh && width < 10 && height < 10) {
          particle = [x, y];
          fresh = false;
        }
      };
    }
    return () => {};
  },
});

let frames: FrameRequestCallback[] = [];
let resized = () => {};
let now = 0;

function open(reduced = false) {
  frames = [];
  now = 1000;
  pictures = 0;
  vi.stubGlobal("requestAnimationFrame", (run: FrameRequestCallback) => frames.push(run));
  vi.stubGlobal("cancelAnimationFrame", () => (frames = []));
  vi.stubGlobal("matchMedia", () => ({ matches: reduced }));
  vi.stubGlobal("ResizeObserver", class {
    constructor(run: () => void) {
      resized = run;
    }
    observe() {}
    disconnect() {}
  });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(painter as never);
  render(createElement(NeuralBrainCanvas, { variant: "studio" }));
}

/** Run the screen for a while at a refresh rate. */
function watch(hz: number, milliseconds: number) {
  const count = Math.round((milliseconds * hz) / 1000);
  const start = now;
  for (let i = 1; i <= count; i++) {
    now = start + (i * 1000) / hz;
    frames.splice(0).forEach((run) => run(now));
  }
}

function hide(hidden: boolean) {
  vi.spyOn(document, "hidden", "get").mockReturnValue(hidden);
  document.dispatchEvent(new Event("visibilitychange"));
}

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function after(hz: number) {
  open();
  watch(hz, 1000 / hz); // the first frame only sets the clock
  watch(hz, 2000);
  const seen = particle;
  cleanup();
  return seen;
}

it("turns at the same speed on 30, 60, 90 and 120 Hz screens", () => {
  const sixty = after(60);
  for (const hz of [30, 90, 120]) {
    // The first frame is a different length at each rate: at most a frame of motion apart.
    after(hz).forEach((value, axis) => expect(Math.abs(value - sixty[axis])).toBeLessThan(1));
  }
  open();
  watch(60, 100);
  const early = particle;
  watch(60, 1900);
  expect(Math.hypot(particle[0] - early[0], particle[1] - early[1])).toBeGreaterThan(5);
});

it("does not jump after the window was hidden", () => {
  open();
  watch(60, 1000);
  const before = particle;
  hide(true);
  expect(frames).toHaveLength(0);
  now += 600_000;
  hide(false);
  watch(60, 1000 / 60);
  particle.forEach((value, axis) => expect(value).toBeCloseTo(before[axis], 5));
});

it("shows a still picture with reduced motion, also after a resize", () => {
  open(true);
  expect(frames).toHaveLength(0);
  const still = particle;
  resized();
  expect(pictures).toBe(2);
  expect(frames).toHaveLength(0);
  expect(particle).toEqual(still);
});
