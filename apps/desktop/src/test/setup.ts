import "@testing-library/jest-dom";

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
