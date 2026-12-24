// The server names an address it will contact only after a yes from the person, for one request.

/** Shows the server's own question, which names the address. Closing the box is a no. */
export function askOnce(question: string): Promise<boolean> {
  return new Promise((answered) => {
    const box = document.createElement("dialog");
    box.setAttribute("aria-label", "Allow this once");
    box.style.width = "460px";
    const part = (tag: string, name: string, text = "") => {
      const made = document.createElement(tag);
      made.className = name;
      made.textContent = text;
      return made;
    };
    const title = part("div", "dialog-title");
    title.append(part("h2", "", "Allow this once"));
    const words = part("p", "dialog-hint", question);
    words.style.overflowWrap = "anywhere";
    // No form: the shell cancels every form, and the box would stay open.
    const row = part("footer", "form-end");
    for (const [value, label, look] of [["no", "Cancel", "btn"], ["yes", "Allow once", "primary"]]) {
      const button = document.createElement("button");
      button.type = "button";
      button.className = look;
      button.textContent = label;
      button.addEventListener("click", () => box.close(value));
      row.append(button);
    }
    const body = part("div", "dialog-body");
    body.append(title, words, row);
    box.append(body);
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
