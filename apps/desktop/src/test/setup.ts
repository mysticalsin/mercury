import "@testing-library/jest-dom";
import { afterAll } from "vitest";

// jsdom has no modal dialogs. Tests that run without a page have no dialogs at all.
if (typeof HTMLDialogElement !== "undefined") {
  HTMLDialogElement.prototype.showModal ??= function showModal() {
    this.open = true;
  };
  HTMLDialogElement.prototype.close ??= function close() {
    this.open = false;
    this.dispatchEvent(new Event("close"));
  };
}

// jsdom has no layout, so it has nothing to scroll.
if (typeof Element !== "undefined") Element.prototype.scrollIntoView ??= () => {};

// The shell looks for changes on a timer for as long as its page is open. The page of a test file closes after the
// last test, so the timers end there too; on a slow computer one would fire on a page that is gone.
const repeating: ReturnType<typeof setInterval>[] = [];
const repeat = globalThis.setInterval;
globalThis.setInterval = ((...given: Parameters<typeof setInterval>) => {
  const timer = repeat(...given);
  repeating.push(timer);
  return timer;
}) as typeof setInterval;
afterAll(() => repeating.forEach(timer => clearInterval(timer)));
