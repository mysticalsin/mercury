// hand.mjs <folder> <step>...: uses Mercury in a browser window that stays open between calls, with a mouse and a keyboard.
// The folder holds chrome.port and address: `try.py` makes it. Pictures go to <folder>/shots, downloads to <folder>/downloads.
//   open:<#route or address>   click:<name or css selector>[#2]   double:<…>   right:<…>   hover:<…>
//   type:<words>   clear   key:<Enter|Escape|Tab|Backspace|ArrowDown|Meta+k|Shift+Tab|…>   drag:<from>=><to>
//   pick:<select field>=><choice>
//   file:<name or css selector of a file field>=><path>[,<path>]   scroll:<px>[@<selector>]
//   see[:<selector>]   (address, headings, words, every control with its state)   read:<selector>   until:<words>[@seconds]   gone:<words>[@seconds]
//   wait:<ms>   size:<W>x<H>   shot:<name>   js:<expression>
// A name is what a person reads on the control, or its label for screen readers. Each step prints one line or more; errors of the page are printed too.
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
const [folder, ...steps] = process.argv.slice(2);
const port = readFileSync(folder + "/chrome.port", "utf8").trim(), address = readFileSync(folder + "/address", "utf8").trim();
const at = `http://127.0.0.1:${port}`;
let tab = (await (await fetch(at + "/json/list")).json()).find(t => t.type === "page");
if (!tab) tab = await (await fetch(at + "/json/new?" + encodeURIComponent("about:blank"), { method: "PUT" })).json();
const socket = new WebSocket(tab.webSocketDebuggerUrl); await new Promise((ok, no) => { socket.onopen = ok; socket.onerror = no; });
let id = 0; const waits = new Map();
const send = (method, params = {}) => new Promise(ok => { waits.set(++id, ok); socket.send(JSON.stringify({ id, method, params })); });
socket.onmessage = e => {
  const m = JSON.parse(e.data), p = m.params;
  if (m.id) return waits.get(m.id)?.(m);
  if (m.method === "Runtime.exceptionThrown") console.log("  PAGE ERROR", (p.exceptionDetails.exception?.description ?? p.exceptionDetails.text).slice(0, 400));
  else if (m.method === "Runtime.consoleAPICalled" && p.type === "error") console.log("  CONSOLE", p.args.map(a => a.value ?? a.description).join(" ").slice(0, 300));
  else if (m.method === "Network.responseReceived" && p.response.status >= 400) console.log("  ANSWER", p.response.status, p.response.url.replace(/\?.*/, ""));
  else if (m.method === "Page.javascriptDialogOpening") { console.log("  SYSTEM QUESTION", p.type, p.message, "(answered yes)"); send("Page.handleJavaScriptDialog", { accept: true }); }
  else if (m.method === "Page.downloadWillBegin") console.log("  DOWNLOAD", p.suggestedFilename);
};
const sleep = ms => new Promise(ok => setTimeout(ok, ms));
for (const domain of ["Page", "Runtime", "Network", "DOM"]) await send(domain + ".enable");
mkdirSync(folder + "/shots", { recursive: true }); mkdirSync(folder + "/downloads", { recursive: true });
await send("Page.setDownloadBehavior", { behavior: "allow", downloadPath: folder + "/downloads" });
await send("Browser.grantPermissions", { origin: new URL(address).origin, permissions: ["clipboardReadWrite", "clipboardSanitizedWrite", "notifications", "audioCapture"] });
const run = async js => {
  const r = (await send("Runtime.evaluate", { expression: js, awaitPromise: true, returnByValue: true, userGesture: true })).result;
  return r?.exceptionDetails ? "ERROR " + (r.exceptionDetails.exception?.description ?? r.exceptionDetails.text).slice(0, 300) : r?.result?.value;
};
// Finds what a person means by a name, among what is on the screen now.
const tools = `(() => {
  const shown = e => { if (e.checkVisibility && !e.checkVisibility({ contentVisibilityAuto: true })) return false; const r = e.getBoundingClientRect(), s = getComputedStyle(e); return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && s.display !== "none" && +s.opacity > 0.01; };
  const name = e => (e.getAttribute("aria-label") || (e.labels && [...e.labels].map(l => l.innerText).join(" ")) || (e.getAttribute("aria-labelledby") || "").split(" ").map(i => document.getElementById(i)?.innerText || "").join(" ").trim() || e.innerText || e.placeholder || e.title || e.value || "").replace(/\\s+/g, " ").trim();
  const all = "button,a,input,textarea,select,summary,label,[role],[contenteditable=true],[data-cmd],[tabindex]";
  const find = wanted => {
    const [, what, nth] = wanted.match(/^([\\s\\S]*?)(?:#(\\d+))?$/); let hits = [];
    if (/^[#.\\[]|^[a-z]+[.#\\[]/.test(wanted)) { try { hits = [...document.querySelectorAll(wanted)].filter(shown); if (hits.length) return { hits, one: hits[0] }; } catch {} }
    const low = what.trim().toLowerCase(), each = [...document.querySelectorAll(all)].filter(shown);
    const top = [...document.querySelectorAll("dialog[open],[role=dialog],[role=menu],[role=listbox]")].filter(shown).pop();
    for (const test of [n => n === low, n => n.startsWith(low), n => n.includes(low)]) {
      hits = each.filter(e => test(name(e).toLowerCase())); hits = hits.filter(e => !hits.some(o => o !== e && e.contains(o) && !["BUTTON","A","SUMMARY"].includes(e.tagName)));
      if (top && hits.some(e => top.contains(e))) hits = hits.filter(e => top.contains(e));
      if (hits.length) break;
    }
    if (!hits.length) { const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT); while (walk.nextNode()) { const e = walk.currentNode.parentElement; if (walk.currentNode.data.toLowerCase().includes(low) && shown(e)) hits.push(e); } }
    return { hits, one: hits[(nth || 1) - 1] };
  };
  return { shown, name, find, all };
})()`;
const where = async (wanted, quiet) => {
  const r = await run(`(async () => { const T = ${tools}; const { hits, one } = T.find(${JSON.stringify(wanted)}); if (!one) return null;
    one.scrollIntoView({ block: "center", inline: "center" }); await new Promise(ok => setTimeout(ok, 120));
    const r = one.getBoundingClientRect(), x = r.x + r.width / 2, y = r.y + r.height / 2, hit = document.elementFromPoint(x, y);
    const covered = hit && !one.contains(hit) && !hit.contains(one) && !(hit.closest("label") && hit.closest("label").contains(one));
    return { x, y, many: hits.length, name: T.name(one).slice(0, 80), off: one.disabled || one.getAttribute("aria-disabled") === "true", covered: covered ? hit.outerHTML.slice(0, 140) : "" }; })()`);
  if (!r || typeof r === "string") { console.log(`  NOT FOUND "${wanted}"`, r || ""); return null; }
  if (!quiet) console.log(`  "${r.name}"${r.many > 1 ? ` (one of ${r.many}, pick another with #2)` : ""}${r.off ? " IS DISABLED" : ""}${r.covered ? " COVERED by " + r.covered : ""}`);
  return r;
};
const mouse = (type, x, y, more = {}) => send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1, ...more });
const KEYS = { Enter: 13, Escape: 27, Tab: 9, Backspace: 8, Delete: 46, ArrowDown: 40, ArrowUp: 38, ArrowLeft: 37, ArrowRight: 39, Home: 36, End: 35, PageDown: 34, PageUp: 33, Space: 32 };
const press = async combo => {
  const parts = combo === "+" ? ["+"] : combo.split("+"), key = parts.pop() || "+", bits = { Alt: 1, Control: 2, Meta: 4, Shift: 8 };
  const modifiers = parts.reduce((n, p) => n | (bits[p] || 0), 0), code = KEYS[key] || key.toUpperCase().charCodeAt(0);
  const text = key === "Enter" ? "\r" : key === "Space" ? " " : key.length === 1 && !(modifiers & 7) ? key : undefined;
  const commands = modifiers === 4 ? { a: ["selectAll"], c: ["copy"], v: ["paste"], x: ["cut"], z: ["undo"] }[key] : undefined;
  const event = { key: key === "Space" ? " " : key, code: key.length === 1 ? (/[a-z]/i.test(key) ? "Key" + key.toUpperCase() : "Digit" + key) : key, windowsVirtualKeyCode: code, modifiers };
  await send("Input.dispatchKeyEvent", { type: text ? "keyDown" : "rawKeyDown", ...event, text, commands }); await send("Input.dispatchKeyEvent", { type: "keyUp", ...event });
};
const settle = async () => { let last = ""; for (let i = 0; i < 12; i++) { await sleep(120); const now = await run("document.body.innerHTML.length + location.href"); if (now === last) break; last = now; } };
for (const step of steps) {
  const cut = step.indexOf(":"), verb = cut < 0 ? step : step.slice(0, cut), rest = cut < 0 ? "" : step.slice(cut + 1);
  console.log("> " + step.replace(/([?&]k=)[^&#\s]+/, "$1…").replace(/^(cookie:[^=]+=).*/, "$1…").slice(0, 160));
  if (verb === "open") {
    const here = await run("location.origin");
    if (rest.startsWith("#") && here === new URL(address).origin) await run(`location.hash = ${JSON.stringify(rest)}`);
    else { await send("Page.navigate", { url: rest.startsWith("#") ? address.split("#")[0] + rest : rest || address }); await sleep(900); }
    await settle();
  } else if (["click", "double", "right", "hover"].includes(verb)) {
    const p = await where(rest); if (!p) continue;
    await mouse("mouseMoved", p.x, p.y, { button: "none", clickCount: 0 });
    if (verb !== "hover") for (let n = 1; n <= (verb === "double" ? 2 : 1); n++) { const b = { button: verb === "right" ? "right" : "left", clickCount: n }; await mouse("mousePressed", p.x, p.y, b); await mouse("mouseReleased", p.x, p.y, b); }
    await settle();
  } else if (verb === "drag") {
    const [from, to] = rest.split("=>"), a = await where(from), b = a && await where(to); if (!b) continue;
    const c = await where(from, true); await mouse("mouseMoved", c.x, c.y, { button: "none" }); await mouse("mousePressed", c.x, c.y);
    for (let i = 1; i <= 12; i++) { await mouse("mouseMoved", c.x + (b.x - c.x) * i / 12, c.y + (b.y - c.y) * i / 12, { buttons: 1 }); await sleep(25); }
    await mouse("mouseReleased", b.x, b.y); await settle();
  } else if (verb === "pick") {
    const [field, wanted] = rest.split("=>");
    console.log("  ", await run(`(() => { const T = ${tools}; const s = ${JSON.stringify(field)}; const { hits } = T.find(s); let e = hits.find(x => x.tagName === "SELECT") || hits.map(x => x.querySelector?.("select") || x.closest?.("label")?.querySelector("select")).find(Boolean) || [...document.querySelectorAll("select")].filter(T.shown).find(x => T.name(x).toLowerCase().includes(s.toLowerCase())); if (!e) return "NO SELECT FIELD";
      const o = [...e.options].find(o => o.text.trim().toLowerCase() === ${JSON.stringify((wanted ?? "").toLowerCase())}) || [...e.options].find(o => o.text.toLowerCase().includes(${JSON.stringify((wanted ?? "").toLowerCase())})); if (!o) return "NO SUCH CHOICE, there are: " + [...e.options].map(o => o.text).join(", ");
      Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value").set.call(e, o.value); e.dispatchEvent(new Event("input", { bubbles: true })); e.dispatchEvent(new Event("change", { bubbles: true })); return "chose " + o.text; })()`)); await settle();
  } else if (verb === "type") { await send("Input.insertText", { text: rest.replace(/\\n/g, "\n") }); await sleep(150); }
  else if (verb === "clear") { await press("Meta+a"); await press("Backspace"); }
  else if (verb === "key") { await press(rest); await settle(); }
  else if (verb === "file") {
    const [field, paths] = rest.split("=>");
    const found = (await send("Runtime.evaluate", { expression: `(() => { const T = ${tools}; const s = ${JSON.stringify(field)}; let e; try { e = document.querySelector(s); } catch {} e = e || T.find(s).one; if (e && e.type !== "file") e = e.querySelector?.("input[type=file]") || e.closest("label,form,section,main,dialog")?.querySelector("input[type=file]"); return e && e.type === "file" ? e : null; })()` })).result.result;
    if (!found.objectId) { console.log("  NO FILE FIELD", field); continue; }
    await send("DOM.setFileInputFiles", { files: paths.split(","), objectId: found.objectId }); await settle();
  } else if (verb === "scroll") {
    const [px, on] = rest.split("@");
    console.log("  ", await run(`(() => { const e = ${on ? `document.querySelector(${JSON.stringify(on)})` : `[...document.querySelectorAll("main,section,div")].filter(e => e.scrollHeight > e.clientHeight + 4 && /auto|scroll/.test(getComputedStyle(e).overflowY)).sort((a, b) => b.clientHeight * b.clientWidth - a.clientHeight * a.clientWidth)[0] || document.scrollingElement`}; e.scrollBy(0, ${+px}); return "at " + Math.round(e.scrollTop) + " of " + (e.scrollHeight - e.clientHeight); })()`)); await sleep(200);
  } else if (verb === "see") console.log(await run(`(() => { const T = ${tools}; const root = ${rest ? `document.querySelector(${JSON.stringify(rest)})` : "document.body"} || document.body; const out = [location.hash || location.pathname, document.title];
      const dialogs = [...document.querySelectorAll("dialog[open],[role=dialog]")].filter(T.shown); if (dialogs.length) out.push("OPEN WINDOW: " + T.name(dialogs.at(-1)).slice(0, 80));
      out.push("WORDS: " + root.innerText.replace(/\\n\\s*\\n+/g, "\\n").slice(0, 3500)); const seen = new Set();
      const controls = [...root.querySelectorAll(T.all)].filter(e => T.shown(e) && (["BUTTON","A","INPUT","TEXTAREA","SELECT","SUMMARY"].includes(e.tagName) || e.isContentEditable || /button|tab|switch|menuitem|option|checkbox|link|textbox|combobox/.test(e.getAttribute("role") || "")));
      out.push("CONTROLS: " + controls.map(e => { const kind = (e.getAttribute("role") || (e.tagName === "INPUT" ? e.type : e.tagName.toLowerCase())); const state = [e.disabled ? "off" : "", e.checked || e.getAttribute("aria-checked") === "true" || e.getAttribute("aria-pressed") === "true" ? "on" : "", e.getAttribute("aria-selected") === "true" || e.getAttribute("aria-current") ? "current" : "", ["INPUT","TEXTAREA","SELECT"].includes(e.tagName) && !["checkbox","radio","password","file"].includes(e.type) && e.value ? "=" + e.value.slice(0, 40) : "", e.getAttribute("aria-expanded") ? "expanded=" + e.getAttribute("aria-expanded") : ""].filter(Boolean).join(" "); return "[" + kind + "] " + (T.name(e).slice(0, 60) || "(NO NAME)") + (state ? " {" + state + "}" : ""); }).filter(l => !seen.has(l) && seen.add(l)).slice(0, 140).join(" · ")); return out.join("\\n"); })()`));
  else if (verb === "read") console.log(await run(`[...document.querySelectorAll(${JSON.stringify(rest)})].map(e => e.innerText || e.value).join("\\n---\\n").slice(0, 6000)`));
  else if (verb === "until" || verb === "gone") {
    const [what, seconds = 20] = rest.split("@"), end = Date.now() + seconds * 1000; let there;
    do { there = (await run(`document.body.innerText.toLowerCase().includes(${JSON.stringify(what.toLowerCase())})`)) === (verb === "until"); if (!there) await sleep(250); } while (!there && Date.now() < end);
    console.log(there ? "  yes" : `  NOT after ${seconds} s`);
  } else if (verb === "cookie") { const [name, ...value] = rest.split("="); await send("Network.setCookie", { name, value: value.join("="), url: address.split("#")[0], httpOnly: true }); }
  else if (verb === "wait") await sleep(+rest);
  else if (verb === "size") {
    const [width, height] = rest.split("x").map(Number), w = (await send("Browser.getWindowForTarget")).result;
    await send("Browser.setWindowBounds", { windowId: w.windowId, bounds: { width, height } }); await sleep(300); console.log("  inside", await run("innerWidth + 'x' + innerHeight"));
  } else if (verb === "shot") {
    const r = await send("Page.captureScreenshot", { format: "png" }), path = `${folder}/shots/${rest}.png`; writeFileSync(path, Buffer.from(r.result.data, "base64")); console.log("  " + path);
  } else if (verb === "js") console.log("  ", JSON.stringify(await run(rest))?.slice(0, 3000));
  else console.log("  UNKNOWN STEP");
}
await sleep(150); socket.close();
