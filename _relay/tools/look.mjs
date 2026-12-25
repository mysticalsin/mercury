// Opens every page of the interface in a real browser and lists what no test can see: squeezed, cut-off, overlapping or faint
// text, controls without a name, console errors and failed requests. Keeps one picture per page and report.json.
//   node look.mjs <chrome port> <address with ?k=…> <out folder> [WxH] [file with one route per line]
// COOKIE=name=value signs somebody in on a company server. NOT='this Mac|Keychain' lists words that are wrong there.
// Start Chrome with --headless=new --remote-debugging-port=<port> and an empty --user-data-dir, and the server with a made-up vault.
import { writeFileSync, readFileSync, mkdirSync, existsSync } from "node:fs";
const [port, address, out, size = "1280x860", routesFile] = process.argv.slice(2);
const [W, H] = size.split("x").map(Number);
mkdirSync(out, { recursive: true });
// A browser profile of its own per walk, so that two people can be looked at side by side.
const browser = new WebSocket((await (await fetch(`http://127.0.0.1:${port}/json/version`)).json()).webSocketDebuggerUrl);
await new Promise(ok => (browser.onopen = ok));
let asked = 0; const heard = new Map(); browser.onmessage = e => { const m = JSON.parse(e.data); heard.get(m.id)?.(m.result); };
const tell = (method, params = {}) => new Promise(ok => { heard.set(++asked, ok); browser.send(JSON.stringify({ id: asked, method, params })); });
const { browserContextId } = await tell("Target.createBrowserContext");
const { targetId } = await tell("Target.createTarget", { url: "about:blank", browserContextId });
const tab = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find(t => t.id === targetId);
const socket = new WebSocket(tab.webSocketDebuggerUrl);
await new Promise((ok, no) => { socket.onopen = ok; socket.onerror = no; });
let id = 0, trouble = []; const waits = new Map();
socket.onmessage = e => {
  const m = JSON.parse(e.data);
  if (m.id) return waits.get(m.id)?.(m);
  if (m.method === "Runtime.exceptionThrown") trouble.push("error: " + (m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text).slice(0, 220));
  if (m.method === "Log.entryAdded" && m.params.entry.level === "error") trouble.push("log: " + m.params.entry.text.slice(0, 160) + " " + (m.params.entry.url ?? "").replace(/^.*\/api/, "/api").slice(0, 90));
  if (m.method === "Runtime.consoleAPICalled" && ["error", "warning"].includes(m.params.type)) trouble.push(m.params.type + ": " + m.params.args.map(a => a.value ?? a.description ?? "").join(" ").slice(0, 200));
};
const send = (method, params = {}) => new Promise(ok => { waits.set(++id, ok); socket.send(JSON.stringify({ id, method, params })); });
const sleep = ms => new Promise(ok => setTimeout(ok, ms));
const run = async js => { const r = await send("Runtime.evaluate", { expression: js, awaitPromise: true, returnByValue: true }); return r.result?.exceptionDetails ? "ERROR " + r.result.exceptionDetails.exception?.description : r.result?.result?.value; };
const check = never => {
  const bad = [], leaves = [];
  const name = el => el.tagName.toLowerCase() + (typeof el.className === "string" && el.className.trim() ? "." + el.className.trim().split(/\s+/).slice(0, 2).join(".") : "");
  const colour = text => { const n = (text.match(/[\d.]+(?:e-?\d+)?/g) ?? []).map(Number); return /^color\(/.test(text) ? [n[0] * 255, n[1] * 255, n[2] * 255, n[3] ?? 1] : [n[0], n[1], n[2], n[3] ?? 1]; };
  const light = ([r, g, b]) => { const f = v => (v /= 255) <= .03928 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4; return .2126 * f(r) + .7152 * f(g) + .0722 * f(b); };
  const ground = el => { for (let a = el; a; a = a.parentElement) { const c = getComputedStyle(a); if (c.backgroundImage !== "none") return null; const b = colour(c.backgroundColor); if (b[3] > .95) return b; if (b[3] > .02) return null; } return [0, 0, 0, 1]; };
  const shown = el => { if (!el.checkVisibility({ contentVisibilityAuto: true })) return false; for (let a = el; a; a = a.parentElement) { const c = getComputedStyle(a); if (c.visibility === "hidden" || c.display === "none" || +c.opacity < .1) return false; } return true; };
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) {
    const node = walk.currentNode, words = node.textContent.trim(), el = node.parentElement;
    if (!words || !el || el.closest("script,style,noscript,option,.sr-only,.sr,[hidden]")) continue;
    const range = document.createRange(); range.selectNodeContents(node);
    const lines = [...range.getClientRects()].filter(r => r.width > 1 && r.height > 1), box = range.getBoundingClientRect();
    if (!lines.length || !shown(el)) continue;
    const say = kind => bad.push([kind, words.replace(/\s+/g, " ").slice(0, 70), name(el), Math.round(box.x) + "," + Math.round(box.y) + " " + Math.round(box.width) + "x" + Math.round(box.height)].join(" | "));
    if (/\bundefined\b|\bNaN\b|\[object |\bnull\b|Agently|Linus|Jarvis|superwhisper/i.test(words) && !el.closest("pre,code,textarea")) say("odd word");
    if (never && new RegExp(never, "i").test(words)) bad.push("not here | " + words.replace(/\s+/g, " ").slice(0, 260));
    const rows = new Set(lines.map(l => Math.round(l.top))).size;
    if (words.length >= 14 && words.length / rows < 6) say("squeezed");
    let cut = false;
    for (let a = el; a && a !== document.body; a = a.parentElement) {
      const c = getComputedStyle(a), r = a.getBoundingClientRect(), dots = c.textOverflow === "ellipsis" || c.webkitLineClamp !== "none";
      if (/hidden|clip/.test(c.overflowX) && !dots && box.right > r.right + 2 && box.left < r.right - 2) { say("cut off right by " + name(a)); cut = true; break; }
      if (/hidden|clip/.test(c.overflowY) && !dots && box.bottom > r.bottom + 4 && box.top < r.bottom - 3) { say("cut off below by " + name(a)); cut = true; break; }
      if (dots || /auto|scroll/.test(c.overflowX + c.overflowY)) { cut = true; break; }
    }
    if (!cut && box.right > innerWidth + 2 && box.left < innerWidth) say("outside the window");
    const back = ground(el), front = colour(getComputedStyle(el).color);
    if (back && front[3] > .95 && !el.closest("[disabled],[aria-disabled=true]")) { const [a, b] = [light(back), light(front)].sort((x, y) => y - x); const ratio = (a + .05) / (b + .05); if (ratio < 3) say("faint " + ratio.toFixed(1)); }
    // Only the part that shows: text can be shortened by any box around it.
    let part = lines.map(l => ({ left: l.left, right: l.right, top: l.top, bottom: l.bottom }));
    for (let a = el; a && a !== document.body; a = a.parentElement) {
      const c = getComputedStyle(a); if (!/hidden|clip|auto|scroll/.test(c.overflowX + c.overflowY)) continue;
      const r = a.getBoundingClientRect();
      part = part.map(l => ({ left: Math.max(l.left, r.left), right: Math.min(l.right, r.right), top: Math.max(l.top, r.top), bottom: Math.min(l.bottom, r.bottom) })).filter(l => l.right - l.left > 1 && l.bottom - l.top > 3);
    }
    if (part.length) leaves.push({ el, words, lines: part });
  }
  for (let i = 0; i < leaves.length; i++) for (let j = i + 1; j < leaves.length && j < i + 60; j++) {
    const [p, q] = [leaves[i], leaves[j]];
    if (p.el.contains(q.el) && p.el !== q.el && getComputedStyle(q.el).position === "static" || p.el === q.el) continue;
    for (const a of p.lines) for (const b of q.lines) {
      const w = Math.min(a.right, b.right) - Math.max(a.left, b.left), h = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
      if (w < 5 || h < 7) continue;
      const hit = document.elementFromPoint(Math.max(a.left, b.left) + w / 2, Math.max(a.top, b.top) + h / 2);
      const [top, under] = hit && q.el.contains(hit) ? [q, p] : [p, q];
      let covered = false;
      for (let e = hit; e && !e.contains(under.el); e = e.parentElement) if (colour(getComputedStyle(e).backgroundColor)[3] > .9) covered = true;
      if (!covered && hit) { bad.push(["overlap", top.words.slice(0, 40) + "  <>  " + under.words.slice(0, 40), name(top.el), name(under.el), Math.round(Math.max(a.left, b.left)) + "," + Math.round(Math.max(a.top, b.top))].join(" | ")); break; }
    }
  }
  // A part that is higher than its own box and so lies over the part below it.
  for (const el of document.querySelectorAll("body *")) {
    const next = el.nextElementSibling, style = getComputedStyle(el);
    if (!next || !el.children.length || style.overflowY !== "visible" || !/static|relative/.test(style.position) || !/static|relative/.test(getComputedStyle(next).position)) continue;
    const own = el.getBoundingClientRect(), below = next.getBoundingClientRect();
    if (!own.height || !below.height || below.top < own.bottom - 1 || !shown(el) || !shown(next)) continue;
    for (const child of el.children) {
      const r = child.getBoundingClientRect();
      if (/absolute|fixed|sticky/.test(getComputedStyle(child).position) || !r.height || r.bottom < below.top + 6 || r.right < below.left + 4 || r.left > below.right - 4 || !shown(child)) continue;
      bad.push(["lies over the next part", child.textContent.trim().replace(/\s+/g, " ").slice(0, 50), name(child), name(next), Math.round(r.left) + "," + Math.round(r.top) + " by " + Math.round(r.bottom - below.top)].join(" | ")); break;
    }
  }
  for (const el of document.querySelectorAll("button,a[href],[role=button],input:not([type=hidden]),select,textarea")) {
    if (!shown(el) || !el.getClientRects().length) continue;
    const label = el.getAttribute("aria-label") || el.textContent.trim() || el.title || el.labels?.[0]?.textContent.trim() || (el.getAttribute("aria-labelledby") && document.getElementById(el.getAttribute("aria-labelledby").split(" ")[0])?.textContent) || el.querySelector("img[alt]")?.alt || el.value && el.type === "submit";
    if (!label) bad.push("no name | " + name(el) + " | " + (el.placeholder ?? "") + " | " + el.outerHTML.slice(0, 90));
  }
  if (document.documentElement.scrollWidth > innerWidth + 2) bad.push("the page scrolls sideways: " + document.documentElement.scrollWidth);
  const links = [...document.querySelectorAll('[data-cmd="go"]')].map(e => e.dataset.key);
  return JSON.stringify({ bad: [...new Set(bad)], links, where: location.hash, title: document.title, text: document.body.innerText.length });
};
await send("Page.enable"); await send("Runtime.enable"); await send("Log.enable");
await send("Emulation.setDeviceMetricsOverride", { width: W, height: H, deviceScaleFactor: 1, mobile: W < 600 });
if (process.env.COOKIE) { const [name, ...value] = process.env.COOKIE.split("="); await send("Network.setCookie", { name, value: value.join("="), url: new URL(address).origin, httpOnly: true }); }
await send("Page.navigate", { url: address }); await sleep(4000);
const shape = route => route.split("/").map((p, i) => i && /[0-9a-f]{6,}|:|%|^\d+$/i.test(p) ? "*" : p).join("/");
const given = routesFile && existsSync(routesFile) ? readFileSync(routesFile, "utf8").split("\n").filter(Boolean) : [];
const queue = [...given], done = new Set(), shapes = new Map(), report = [];
while (queue.length && done.size < 170) {
  const route = queue.shift().replace(/^#/, "");
  if (done.has(route) || !given.includes(route) && (shapes.get(shape(route)) ?? 0) >= 2) continue;
  done.add(route); shapes.set(shape(route), (shapes.get(shape(route)) ?? 0) + 1); trouble = [];
  await run(`location.hash=${JSON.stringify("#" + route)};1`); await sleep(1300);
  let seen = await run(`(${check})(${JSON.stringify(process.env.NOT ?? "")})`);
  try { seen = JSON.parse(seen); } catch { report.push({ route, bad: ["the check failed: " + seen] }); continue; }
  const file = String(done.size).padStart(3, "0") + "-" + route.replace(/[^a-z0-9-]+/gi, "_").slice(0, 50) + ".jpg";
  const shot = await send("Page.captureScreenshot", { format: "jpeg", quality: 70 });
  if (shot.result) writeFileSync(`${out}/${file}`, Buffer.from(shot.result.data, "base64"));
  report.push({ route, where: seen.where, file, bad: [...seen.bad, ...new Set(trouble)] });
  for (const link of seen.links) if (link && !done.has(link)) queue.push(link);
}
writeFileSync(`${out}/report.json`, JSON.stringify(report, null, 1));
console.log(done.size + " pages");
for (const page of report) if (page.bad.length) console.log("\n#" + page.route + (page.where !== "#" + page.route ? " -> " + page.where : "") + "\n  " + page.bad.slice(0, 14).join("\n  ") + (page.bad.length > 14 ? "\n  … " + (page.bad.length - 14) + " more" : ""));
socket.close(); await tell("Target.disposeBrowserContext", { browserContextId }); browser.close();
