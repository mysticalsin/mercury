// The app asks for Touch ID or the Mac's password before sensitive changes. Only the Mac app can
// show that prompt, and it tells the server itself: a page never claims that it succeeded.
// On a server the person types their password, and the server checks it.
import { confirm } from "./native.ts";
import { onServer, signedInAs, toSignIn } from "./place.ts";

export const refused = "Nothing was changed, because it was not confirmed that it is you.";

let asking: Promise<boolean> | null = null;

/** True once the person passed the prompt. */
export async function prove(reason: string): Promise<boolean> {
  if (!onServer()) return (await confirm(reason)) === true;
  asking ??= askPassword(reason).finally(() => (asking = null));
  return asking;
}

function input(name: string, type: string, autocomplete: string): HTMLInputElement {
  const field = document.createElement("input");
  Object.assign(field, { name, type, autocomplete });
  return field;
}

function askPassword(reason: string): Promise<boolean> {
  return new Promise((answered) => {
    const box = document.createElement("dialog");
    box.setAttribute("aria-label", "Confirm with your password");
    box.style.width = "420px";
    const form = document.createElement("form");
    form.className = "dialog-body";
    const title = document.createElement("h2");
    title.textContent = "Confirm it is you";
    const words = document.createElement("p");
    words.className = "dialog-hint";
    words.textContent = `Before this: ${reason}. Type your password to go on.`;
    words.style.overflowWrap = "anywhere";
    const error = document.createElement("p");
    error.className = "form-error";
    error.setAttribute("role", "alert");
    error.hidden = true;
    // A password manager needs to see whose password this is.
    const who = input("username", "text", "username");
    who.value = signedInAs();
    who.readOnly = true;
    who.className = "sr";
    who.tabIndex = -1;
    who.setAttribute("aria-hidden", "true");
    const label = document.createElement("label");
    label.className = "field";
    const password = input("password", "password", "current-password");
    password.required = true;
    label.append("Password", password);
    const end = document.createElement("div");
    end.className = "form-end";
    const cancel = document.createElement("button");
    cancel.type = "button";
    cancel.className = "quiet";
    cancel.textContent = "Cancel";
    const go = document.createElement("button");
    go.type = "submit";
    go.className = "primary";
    go.textContent = "Confirm";
    end.append(cancel, go);
    form.append(title, words, error, who, label, end);
    box.append(form);

    let passed = false;
    cancel.addEventListener("click", () => box.close());
    box.addEventListener("close", () => {
      box.remove();
      answered(passed);
    });
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      // The shell stops every other submit, and this form answers for itself.
      event.stopPropagation();
      if (go.disabled) return;
      go.disabled = true;
      error.hidden = true;
      try {
        const answer = await fetch("/api/door/confirm", {
          method: "POST",
          headers: { "X-Mercury": "local", "Content-Type": "application/json" },
          body: JSON.stringify({ password: password.value }),
        });
        const said = await answer.json().catch(() => ({}));
        if (answer.ok) passed = true;
        else if (answer.status === 401 && said.signIn) toSignIn();
        else throw new Error(said.detail || "That was not accepted.");
        box.close();
      } catch (problem) {
        error.textContent = problem instanceof TypeError ? "Offline. Try again." : (problem as Error).message;
        error.hidden = false;
        password.select();
        password.focus();
      } finally {
        go.disabled = false;
      }
    });
    document.body.append(box);
    box.showModal();
    password.focus();
  });
}
