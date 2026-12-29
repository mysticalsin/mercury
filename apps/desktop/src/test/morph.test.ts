import { describe, expect, it, vi } from "vitest";
import { morphChildren } from "../shell/morph.js";
import { fire, lazyOn, on } from "../shell/ui.js";
import { all, applyDelta, get, rebuildIndex, s } from "../shell/state.js";

describe("morphChildren", () => {
  it("preserves unchanged DOM node identity, [data-live] React roots, and focused input value/selection", () => {
    const host = document.createElement("div");
    host.innerHTML = `
      <header id="hdr">Title A</header>
      <div id="live-wrap" data-live="mind"><span class="react-child">Preserved React State</span></div>
      <input id="search-box" type="text" value="hello" />
      <ul id="list"><li data-key="a">One</li><li data-key="b">Two</li></ul>
    `;
    document.body.appendChild(host);

    const hdrBefore = host.querySelector("#hdr")!;
    const liveBefore = host.querySelector("#live-wrap")!;
    const reactChildBefore = host.querySelector(".react-child")!;
    const inputBefore = host.querySelector("#search-box") as HTMLInputElement;
    const itemABefore = host.querySelector('li[data-key="a"]')!;
    const itemBBefore = host.querySelector('li[data-key="b"]')!;

    // Simulate user typing into focused input with active cursor selection.
    inputBefore.focus();
    inputBefore.value = "hello world";
    inputBefore.setSelectionRange(5, 11);

    const next = document.createElement("template");
    next.innerHTML = `
      <header id="hdr">Title B</header>
      <div id="live-wrap" data-live="mind" data-updated="1"></div>
      <input id="search-box" type="text" value="stale-server-val" />
      <ul id="list"><li data-key="b">Two updated</li><li data-key="a">One</li><li data-key="c">Three</li></ul>
    `;

    morphChildren(host, next.content);

    // Same element references preserved.
    expect(host.querySelector("#hdr")).toBe(hdrBefore);
    expect(hdrBefore.textContent).toBe("Title B");
    expect(host.querySelector("#live-wrap")).toBe(liveBefore);
    expect(liveBefore.getAttribute("data-updated")).toBe("1");
    expect(host.querySelector(".react-child")).toBe(reactChildBefore);
    expect(reactChildBefore.textContent).toBe("Preserved React State");

    // Focused input preserved live user text and selection range!
    expect(host.querySelector("#search-box")).toBe(inputBefore);
    expect(document.activeElement).toBe(inputBefore);
    expect(inputBefore.value).toBe("hello world");
    expect(inputBefore.selectionStart).toBe(5);
    expect(inputBefore.selectionEnd).toBe(11);

    // Keyed list items preserved identity across reorder and appended new sibling.
    const items = [...host.querySelectorAll("#list li")];
    expect(items).toHaveLength(3);
    expect(items[0]).toBe(itemBBefore);
    expect(items[0].textContent).toBe("Two updated");
    expect(items[1]).toBe(itemABefore);
    expect(items[2].getAttribute("data-key")).toBe("c");

    // <select> syncs its value AFTER morphing newly added <option> children.
    const selHost = document.createElement("div");
    selHost.innerHTML = `<select id="s"><option value="a" selected>A</option></select>`;
    document.body.appendChild(selHost);
    const selNext = document.createElement("div");
    selNext.innerHTML = `<select id="s"><option value="a">A</option><option value="b" selected>B</option></select>`;
    morphChildren(selHost, selNext);
    expect((selHost.querySelector("#s") as HTMLSelectElement).value).toBe("b");
    selHost.remove();

    host.remove();
  });
});

describe("lazyOn", () => {
  it("loads deferred command modules once on first fire() without duplicate command errors and recovers after transient failure", async () => {
    const called: string[] = [];
    const loader = vi.fn(async () => {
      on("lazy-demo-a", (key: string) => {
        called.push("a:" + key);
        return "ok-a";
      });
      on("lazy-demo-b", (key: string) => {
        called.push("b:" + key);
        return "ok-b";
      });
    });

    lazyOn(["lazy-demo-a", "lazy-demo-b"], loader);
    const r1 = await fire("lazy-demo-a", "1");
    const r2 = await fire("lazy-demo-b", "2");

    expect(loader).toHaveBeenCalledTimes(1);
    expect(r1).toBe("ok-a");
    expect(r2).toBe("ok-b");
    expect(called).toEqual(["a:1", "b:2"]);

    let attempts = 0;
    lazyOn(["lazy-retry-cmd"], async () => {
      attempts++;
      if (attempts === 1) throw new Error("transient offline");
      on("lazy-retry-cmd", () => "recovered");
    });
    await expect(fire("lazy-retry-cmd", "")).rejects.toThrow("transient offline");
    expect(await fire("lazy-retry-cmd", "")).toBe("recovered");
  });
});

describe("applyDelta and O(1) byKind index", () => {
  it("merges upserts, drops missing IDs, updates s.objects/byKind, and tolerates direct entries push", () => {
    const ws: any = {
      id: "w1",
      revision: 10,
      userRevision: 2,
      inbox: { ids: ["j1"] },
      notch: [],
      resting: false,
      entries: [
        { id: "a1", kind: "agent", name: "Mercury", lead: true },
        { id: "t1", kind: "todo", title: "Old title" },
        { id: "t2", kind: "todo", title: "To be deleted" },
      ],
    };
    s.ws = ws;
    rebuildIndex(ws);
    expect(all("todo")).toHaveLength(2);
    expect(get("t1")?.title).toBe("Old title");

    applyDelta(ws, {
      full: false,
      revision: 11,
      userRevision: 2,
      upserted: [
        { id: "t1", kind: "todo", title: "Updated title" },
        { id: "t3", kind: "todo", title: "Brand new" },
      ],
      ids: ["a1", "t1", "t3"],
      inbox: { ids: [] },
      notch: [],
      resting: false,
    });

    expect(ws.revision).toBe(11);
    expect(get("t1")?.title).toBe("Updated title");
    expect(get("t2")).toBeUndefined();
    expect(get("t3")?.title).toBe("Brand new");
    expect(all("todo").map((x: any) => x.id)).toEqual(["t1", "t3"]);
    expect(all("agent").map((x: any) => x.id)).toEqual(["a1"]);

    // Direct mutation guard: pushing onto ws.entries invalidates byKind automatically.
    ws.entries.push({ id: "t4", kind: "todo", title: "Direct push" });
    expect(all("todo").map((x: any) => x.id)).toEqual(["t1", "t3", "t4"]);
  });
});
