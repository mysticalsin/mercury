import "@testing-library/jest-dom";
import { configure } from "@testing-library/react";
import { afterAll, vi } from "vitest";

// How long a test waits for something to appear. One second is too short on a computer that is busy.
configure({ asyncUtilTimeout: 5000 });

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

// The shell looks for changes on a timer for as long as its page is open, and shows some things a moment later. The page
// of a test file closes after the last test, so its timers end there too; on a slow computer one would fire on a page
// that is gone. What is already on its way gets a moment to arrive first.
const timers: ReturnType<typeof setTimeout>[] = [];
const [later, repeat] = [globalThis.setTimeout, globalThis.setInterval];
const kept =
  (start: typeof setTimeout | typeof setInterval) =>
  (...given: Parameters<typeof setTimeout>) => {
    const timer = start(...given);
    timers.push(timer);
    return timer;
  };
globalThis.setTimeout = kept(later) as typeof setTimeout;
globalThis.setInterval = kept(repeat) as typeof setInterval;
afterAll(async () => {
  timers.forEach(timer => clearTimeout(timer));
  await new Promise(done => later(done, 50));
  timers.forEach(timer => clearTimeout(timer));
});

// A part of the page that is still being loaded must not go on after the window of its file is gone.
afterAll(() => vi.dynamicImportSettled());
