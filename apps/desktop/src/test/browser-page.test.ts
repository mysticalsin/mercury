// The script that runs inside a page of an agent's own browser.
import { beforeEach, expect, it, vi } from "vitest";

// A file of the repository outside this app, which the bundler does not serve.
const { readFileSync } = await vi.importActual<{ readFileSync(path: string, encoding: "utf8"): string }>("node:fs");
const file = "../../../../crates/crew-core/src/browser_page.js";
const source = readFileSync(decodeURIComponent(new URL(file, import.meta.url).pathname), "utf8");

const run = new Function("return (" + source + "\n)")() as (request: object) => any;
const look = () => run({ op: "look" });
const named = (name: string) => {
  const items = look().items as any[];
  const n = items.findIndex((item) => item.name === name) + 1;
  return { n, sig: items[n - 1]?.sig as string, item: items[n - 1] };
};

beforeEach(() => {
  document.body.innerHTML = `<h1>Shop</h1><p style="display:none">Hidden words</p><div aria-hidden="true"><a href="/x">Unseen</a></div>
    <a href="/prices">Prices</a>
    <form><input type="hidden" name="token" value="t-1">
      <label>Email <input name="email" type="email" value="a@b.example"></label>
      <label>Password <input name="pw" type="password" value="s3cret"></label>
      <label>Country <select name="country"><option value="fr">France</option><option value="es">Spain</option></select></label>
      <label><input type="checkbox" name="news"> News</label>
      <label>Day <input type="date" name="day"></label>
      <input name="card" autocomplete="cc-number">
      <button name="go" value="1">Place order</button></form>
    <button type="button" aria-label="Close banner">x</button><button disabled>Later</button>`;
});

it("lists what a person sees, by the page's own names, and never reads secrets", () => {
  const page = look();
  expect(page.text).toContain("Shop");
  expect(page.text).not.toContain("Hidden words");
  expect(page.items.map((item: any) => item.name)).toEqual(
    ["Prices", "Email", "Password", "Country", "News", "Day", "card", "Place order", "Close banner", "Later"]);
  expect(page.signIn).toBe(true);
  expect(named("Password").item).toMatchObject({ secret: true, value: "" });
  expect(named("card").item.secret).toBe(true);
  expect(named("Country").item).toMatchObject({ kind: "choice", options: ["France", "Spain"] });
  expect(named("News").item).toMatchObject({ kind: "checkbox", checked: false });
  expect(JSON.stringify(page)).not.toContain("s3cret");
});

it("gives every value a form would send with the button that sends it", () => {
  const { item } = named("Place order");
  expect(item.sends).toBe(true);
  // Where it goes belongs to the card, and to what a yes is for.
  document.querySelector("form")!.setAttribute("action", "https://pay.example.com/order");
  expect(named("Place order").item.href).toBe("https://pay.example.com/order");
  expect(named("Place order").sig).not.toBe(named("Email").sig);
  expect(item.form).toEqual([
    { name: "token", value: "t-1", hidden: true },
    { name: "Email", value: "a@b.example", hidden: false },
    { name: "Password", value: "(filled in, not read)", hidden: false },
    { name: "Country", value: "France (sends fr)", hidden: false },
    { name: "Day", value: "", hidden: false },
    { name: "card", value: "", hidden: false },
    { name: "Place order", value: "1", hidden: false },
  ]);
});

it("types, chooses and presses, and says when it did not get there", () => {
  let changes = 0;
  document.addEventListener("change", () => changes++);
  const email = named("Email");
  expect(run({ op: "type", n: email.n, sig: email.sig, text: "me@example.org" })).toEqual({ ok: true });
  const country = named("Country");
  expect(run({ op: "choose", n: country.n, sig: country.sig, option: "spain" })).toEqual({ ok: true });
  expect(document.querySelector("select")!.value).toBe("es");
  expect(changes).toBe(2);
  const day = named("Day");
  expect(run({ op: "type", n: day.n, sig: day.sig, text: "tomorrow" }).ok).toBe(false);
  expect(run({ op: "type", n: day.n, sig: day.sig, text: "2027-03-01" }).ok).toBe(true);
  const news = named("News");
  expect(run({ op: "press", n: news.n, sig: news.sig })).toEqual({ ok: true });
  expect(document.querySelector<HTMLInputElement>("[name=news]")!.checked).toBe(true);
  const later = named("Later");
  expect(run({ op: "press", n: later.n, sig: later.sig }).ok).toBe(false);
  const password = named("Password");
  expect(run({ op: "type", n: password.n, sig: password.sig, text: "x" }).why).toMatch("never types");
});

it("does nothing when what was approved is no longer what is there", () => {
  let pressed = 0;
  document.querySelector("form")!.addEventListener("submit", (event) => (event.preventDefault(), pressed++));
  const order = named("Place order");
  document.querySelector<HTMLInputElement>("[name=token]")!.value = "t-2";
  expect(run({ op: "press", n: order.n, sig: order.sig }).ok).toBe(false);
  document.querySelector("form")!.remove();
  expect(run({ op: "press", n: order.n, sig: order.sig }).why).toBe("The page changed. Look at it again.");
  expect(pressed).toBe(0);
});

it("marks the old document and refuses to sum up a form too large to show", () => {
  expect(look().old).toBe(false);
  run({ op: "mark" });
  expect(look().old).toBe(true);
  delete (window as any).__mercuryOld;
  document.querySelector<HTMLInputElement>("[name=email]")!.type = "text";
  document.querySelector<HTMLInputElement>("[name=email]")!.value = "a".repeat(2001);
  expect(named("Place order").item).toMatchObject({ tooMuch: true, form: [] });
});

it("reads a form whose controls are named like the form's own properties", () => {
  document.body.innerHTML = `<form><input type="hidden" name="action" value="x"><input type="hidden" name="elements" value="y">
    <input type="hidden" name="hidden" value="z"><button>Go</button></form>`;
  const form = document.querySelector("form")!;
  // A browser lets a control's name stand in front of the form's property. jsdom does not by itself.
  for (const name of ["action", "elements", "hidden"])
    Object.defineProperty(form, name, { value: form.querySelector(`[name=${name}]`) });
  const { item } = named("Go");
  expect(item.href).toBe(document.baseURI);
  expect(item.form.map((field: any) => field.name)).toEqual(["action", "elements", "hidden"]);
  Element.prototype.setAttribute.call(form, "action", "/send");
  expect(named("Go").item.href).toBe(new URL("/send", document.baseURI).href);
});

it("gives the words a button shows next to its accessible name, and says when it is in a dialog", () => {
  document.body.innerHTML = `<button aria-label="Continue">Pay <b>$500</b> now</button>
    <div role="alertdialog"><button>Fine</button></div>`;
  expect(named("Continue").item).toMatchObject({ shown: "Pay $500 now", dialog: false });
  expect(named("Fine").item.dialog).toBe(true);
});

it("stops a choice or a tick from sending a form on its own", () => {
  document.body.innerHTML = `<form><select aria-label="Plan"><option>Free</option><option>Paid</option></select>
    <label><input type="checkbox"> Renew</label></form>`;
  const form = document.querySelector("form")!;
  let sent = 0;
  const native = HTMLFormElement.prototype.submit;
  HTMLFormElement.prototype.submit = () => void sent++;
  form.addEventListener("submit", () => sent++);
  document.querySelector("select")!.addEventListener("change", () => form.submit());
  document.querySelector("input")!.addEventListener("click", () => form.requestSubmit());
  const plan = named("Plan");
  expect(run({ op: "choose", n: plan.n, sig: plan.sig, option: "Paid" }).why).toMatch("would have sent the form");
  const renew = named("Renew");
  expect(run({ op: "press", n: renew.n, sig: renew.sig }).why).toMatch("would have sent the form");
  expect(sent).toBe(0);
  // Afterwards the page's own way of sending works again.
  form.submit();
  expect(sent).toBe(1);
  HTMLFormElement.prototype.submit = native;
});

it("never types a one-time code, however the field is labelled", () => {
  document.body.innerHTML = `<input aria-label="Enter the 6-digit code" name="c"><input aria-label="Code" name="code">
    <input aria-label="Number from your phone" inputmode="numeric" maxlength="6">
    <input aria-label="ZIP code" inputmode="numeric" maxlength="5"><input aria-label="Country code">`;
  expect(look().items.map((item: any) => item.secret)).toEqual([true, true, true, false, false]);
});

it("says which links have a script or another role, and holds back a form that pressing a link would send", () => {
  document.body.innerHTML = `<form></form><a href="/prices">Prices</a><a href="/f" onclick="return false">Follow</a>
    <a href="/g" role="button">Go</a><div role="link">Elsewhere</div><a href="/next">Continue</a>`;
  expect(look().items.map((item: any) => item.scripted)).toEqual([false, true, true, true, false]);
  const form = document.querySelector("form")!;
  let sent = 0;
  form.addEventListener("submit", () => sent++);
  // A script can hang itself on a link without the page saying so.
  document.querySelector('a[href="/next"]')!.addEventListener("click", (event) => (event.preventDefault(), form.requestSubmit()));
  const next = named("Continue");
  expect(run({ op: "press", n: next.n, sig: next.sig }).why).toMatch("would have sent the form");
  expect(sent).toBe(0);
});
