import { act } from "@testing-library/react";
import { createRoot } from "react-dom/client";
import { expect, it } from "vitest";
import { keep, useKept } from "../mercury/kept";

function Probe() {
  const [text, setText] = useKept("probe");
  return (
    <button type="button" onClick={() => setText("typed")}>
      {text || "empty"}
    </button>
  );
}

it("shows text at once that is typed the moment the page is drawn", async () => {
  const world = globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean };
  const before = world.IS_REACT_ACT_ENVIRONMENT;
  // Real timing: act() would finish React's later work before the click.
  world.IS_REACT_ACT_ENVIRONMENT = false;
  const place = document.body.appendChild(document.createElement("div"));
  const root = createRoot(place);
  try {
    const drawn = new Promise<void>((resolve) => {
      new MutationObserver((_, watcher) => {
        watcher.disconnect();
        resolve();
      }).observe(place, { childList: true });
    });
    root.render(<Probe />);
    await drawn;
    const button = place.querySelector("button")!;
    button.click();
    await Promise.resolve();
    await Promise.resolve();
    expect(button.textContent).toBe("typed");
  } finally {
    world.IS_REACT_ACT_ENVIRONMENT = before;
    act(() => root.unmount());
    place.remove();
    keep("probe", "");
  }
});
