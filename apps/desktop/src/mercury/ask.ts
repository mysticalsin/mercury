// The server names an address it will contact only after a yes from the person, for one request.

/** Shows the server's own question, which names the address. Closing the box is a no. */
export function askOnce(question: string): Promise<boolean> {
  return new Promise((answered) => {
    const box = document.createElement("dialog");
    box.setAttribute("aria-label", "Allow this once");
    box.style.maxWidth = "460px";
    const words = document.createElement("p");
    words.textContent = question;
    words.style.overflowWrap = "anywhere";
    // No form: the shell cancels every form, and the box would stay open.
    const row = document.createElement("div");
    row.style.cssText = "display:flex;gap:8px;justify-content:flex-end";
    for (const [value, label] of [["no", "Cancel"], ["yes", "Allow once"]]) {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "btn";
      button.textContent = label;
      button.addEventListener("click", () => box.close(value));
      row.append(button);
    }
    box.append(words, row);
    box.addEventListener("close", () => {
      box.remove();
      answered(box.returnValue === "yes");
    });
    document.body.append(box);
    box.showModal();
  });
}

/** The header that carries the yes. */
export const allowing = (address: string) => ({ "X-Mercury-Allow": encodeURIComponent(address) });
