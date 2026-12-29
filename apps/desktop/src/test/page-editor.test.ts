/// <reference types="vite/client" />
// The page editor and the table, by what a person sees and what gets stored.
import { fireEvent } from "@testing-library/react";
import { afterEach, beforeAll, expect, it, vi } from "vitest";
import { fromHtml, join, render, split } from "../shell/markdown.js";
import { createEditor } from "../shell/page-editor.js";
import { compute, createSheet, exportRows, fromOutside, parseCsv, reshape, shown, writeCsv } from "../shell/sheet.js";

beforeAll(() => {
  document.body.innerHTML = '<div id="app"></div><dialog id="dialog"></dialog><div id="tip"></div><div id="alerts"></div>';
});
afterEach(() => {
  document.querySelector("#popover")?.remove();
  document.querySelector("#app")!.replaceChildren();
});

const UGLY = "\uFEFF\r\n\r\n#  Title ##  \r\nsame line\r\n\r\n\r\n* one\n  * two\t\n\n\n```js\n\n# not a heading\n\n```\n| a|b |\n|:--|--:|\n| 1 | 2\\|3 |\n\t\n> q\n>\n> r\n***\n<div>raw</div>\n![x](y)\ntrailing space   \r\n\n\n";

it("splits any text into blocks and joins them back byte for byte", () => {
  for (const text of [UGLY, "", "\n", "a", "a\n", "a\r\nb", "```\nnever closed", "   \n  x  \n  ", "- a\n\n  still a\n"])
    expect(join(split(text))).toBe(text);
});

function editor(text: string) {
  const heard: string[] = [];
  const made = createEditor(text, { change: (value: string) => heard.push(value), files: () => [] });
  document.querySelector("#app")!.append(made.element);
  return { made, heard };
}
const views = () => [...document.querySelectorAll<HTMLElement>(".block-view")];
const field = () => document.querySelector<HTMLTextAreaElement>(".block-field")!;
const key = (name: string, more: object = {}) => fireEvent.keyDown(field(), { key: name, ...more });
function type(value: string, caret = value.length) {
  fireEvent(field(), new InputEvent("beforeinput", { bubbles: true }));
  field().value = value;
  field().setSelectionRange(caret, caret);
  fireEvent.input(field());
}

it("shows a page formatted and leaves it unchanged when blocks are only opened and left", () => {
  const { made } = editor(UGLY);
  expect(document.querySelector(".block-view h1")).toHaveTextContent("Title ##");
  expect(document.querySelector(".block-view table th")).toHaveTextContent("a");
  for (let i = 0; i < views().length; i++) {
    fireEvent.click(views()[i]);
    key("Escape");
  }
  expect(made.value()).toBe(UGLY);
});

it("writes only the edited block anew", () => {
  const text = "# Title\r\n\r\n*   spaced   list\r\n\r\nold words\r\n";
  const { made } = editor(text);
  fireEvent.click(views()[2]);
  expect(field().value).toBe("old words");
  type("new words");
  expect(made.value()).toBe("# Title\r\n\r\n*   spaced   list\r\n\r\nnew words\r\n");
});

it("makes the next block on Enter, joins on Backspace and walks with the arrows", () => {
  const { made } = editor("- first\n");
  fireEvent.click(views()[0]);
  field().setSelectionRange(7, 7);
  key("Enter");
  expect(field().value).toBe("- ");
  type("- second");
  expect(made.value()).toBe("- first\n- second\n");
  field().setSelectionRange(0, 0);
  key("ArrowUp");
  expect(field().value).toBe("- first");
  field().setSelectionRange(7, 7);
  key("ArrowDown");
  expect(field().value).toBe("- second");
  field().setSelectionRange(0, 0);
  key("Backspace");
  expect(field().value).toBe("- firstsecond");
  expect(made.value()).toBe("- firstsecond\n");
});

it("splits a paragraph in two and ends a list on an empty item", () => {
  const { made } = editor("onetwo");
  fireEvent.click(views()[0]);
  field().setSelectionRange(3, 3);
  key("Enter");
  expect(made.value()).toBe("one\n\ntwo");
  field().setSelectionRange(3, 3);
  type("- a");
  key("Enter");
  key("Enter");
  type("after");
  key("Escape");
  expect(made.value()).toBe("one\n\n- a\n\nafter");
});

it("marks words with Command B, I and K, and undoes and redoes across blocks", () => {
  const { made } = editor("one\n\ntwo\n");
  fireEvent.click(views()[0]);
  field().setSelectionRange(0, 3);
  key("b", { metaKey: true });
  fireEvent.click(views()[0]);
  field().setSelectionRange(0, 3);
  key("i", { ctrlKey: true });
  expect(made.value()).toBe("**one**\n\n*two*\n");
  field().setSelectionRange(1, 4);
  key("k", { metaKey: true });
  expect(made.value()).toBe("**one**\n\n*[two](https://)*\n");
  key("z", { metaKey: true });
  key("z", { metaKey: true });
  expect(made.value()).toBe("**one**\n\ntwo\n");
  made.redo();
  expect(made.value()).toBe("**one**\n\n*two*\n");
});

it("offers the slash menu and moves blocks by keyboard", () => {
  const { made } = editor("one\n\ntwo\n");
  fireEvent.click(views()[0]);
  type("/");
  expect([...document.querySelectorAll("#popover button")].map((b) => b.textContent)).toEqual([
    "Heading", "Smaller heading", "Small heading", "Bulleted list", "Numbered list", "Task list", "Quote", "Code",
    "Table", "Divider", "Picture from Files", "Link to a page"]);
  made.choose("task");
  type("- [ ] one");
  key("ArrowDown", { altKey: true, shiftKey: true });
  expect(made.value()).toBe("two\n\n- [ ] one\n");
});

it("keeps headings, lists, links and tables from a pasted web or Word page, and drops the rest", () => {
  const html = `<html><head><style>p{}</style></head><body><script>bad()</script><h2 style="color:red">Plan</h2>
    <p>See <a href="https://example.com/a(1)">the <b>site</b></a> <a href="javascript:bad()">here</a></p>
    <ul><li>one<ul><li>two</li></ul></li></ul>
    <p class="MsoListParagraph"><span style="mso-list:Ignore">·&nbsp;</span>Word item</p>
    <table><tr><th>a</th><th>b|c</th></tr><tr><td>1</td><td>2</td></tr></table><img src="https://tracker/x.gif"></body></html>`;
  expect(fromHtml(html)).toBe("## Plan\n\nSee [the **site**](https://example.com/a%281%29) here\n\n- one\n  - two\n\n- Word item\n\n| a | b\\|c |\n| --- | --- |\n| 1 | 2 |");
});

it("never loads a picture from elsewhere and never runs markup", () => {
  const html = render('<img src=x onerror=bad()> ![t](https://tracker/x.gif) [go](javascript:bad())');
  expect(html).not.toContain("<img");
  expect(html).not.toContain("href");
});

it("keeps a plain text view of the whole page", () => {
  const { made } = editor("one\r\n\r\ntwo\r\n");
  made.plain();
  const source = document.querySelector<HTMLTextAreaElement>(".page-source")!;
  expect(source.value).toBe("one\n\ntwo\n");
  fireEvent.input(source);
  expect(made.value()).toBe("one\r\n\r\ntwo\r\n");
  source.value = "one\n\nthree\n";
  fireEvent.input(source);
  expect(made.value()).toBe("one\r\n\r\nthree\r\n");
});

// Tables

const cells = (text: string) => shown(parseCsv(text));

it("calculates sums, averages, comparisons and conditions", () => {
  const rows = [["2", "4", "=A1+B1*2", "=(A1+B1)/3", "=SUM(A1:B1,1)", "=AVERAGE(A1:B1)"],
    ["=MIN(A1:B1)", "=MAX(A1:B1)", "=COUNT(A1:F1)", "=ROUND(B1/3,2)", '=IF(A1>B1,"yes","no")', "=-A1>=-2"]];
  expect(shown(rows)).toEqual([["2", "4", "10", "2", "7", "3"], ["2", "4", "6", "1.33", "no", "TRUE"]]);
});

it("says what is wrong with a formula in plain words", () => {
  expect(shown([["=1/0", "=A0", "=NOPE(1)", "=1+", "=B2+1", "word", "=F1+1"]])[0]).toEqual(
    ["Division by zero", "Wrong reference", "Unknown name NOPE", "Check the formula", "1", "word", "Not a number"]);
  expect(shown([["=B1", "=C1", "=A1", "=SUM(D1:D1)"]])[0]).toEqual(Array(4).fill("Circle: this formula depends on itself"));
  expect(shown([["=constructor(1)", "=alert(1)"]])[0][1]).toBe("Unknown name ALERT");
});

it("works a long chain out without overflowing", () => {
  const rows = Array.from({ length: 20000 }, (_, i) => [i < 19999 ? `=A${i + 2}+1` : "1"]);
  expect(shown(rows)[0][0]).toBe("20000");
  expect(compute(rows).size).toBe(19999);
});

it("lets formulas follow rows and columns that are added, removed and moved", () => {
  const rows = [["1", "=A1*2"], ["2", "=SUM(A1:A2)"]];
  expect(reshape(rows, { type: "add", axis: "row", at: 0 })[1][1]).toBe("=A2*2");
  expect(reshape(rows, { type: "remove", axis: "row", at: 0 })[0][1]).toBe("=SUM(A1:A1)");
  expect(reshape(rows, { type: "remove", axis: "col", at: 0 })[0][0]).toBe("=#REF!*2");
  expect(shown(reshape(rows, { type: "remove", axis: "col", at: 0 }))[0][0]).toBe("Wrong reference");
  expect(reshape(rows, { type: "swap", axis: "col", at: 0 })[0]).toEqual(["=B1*2", "1"]);
  expect(reshape(rows, { type: "add", axis: "row", at: 1 })[2][1]).toBe("=SUM(A1:A3)");
});

it("exports values, and marks text that a spreadsheet would run", () => {
  expect(exportRows([["=1+1", "'=cmd", "+33", "-5", "@x", "007"]])).toEqual([["2", "'=cmd", "'+33", "-5", "'@x", "007"]]);
  expect(cells('a,"b,c"\n1,"say ""hi"""\n')).toEqual([["a", "b,c"], ["1", 'say "hi"']]);
  // In French or German settings a spreadsheet begins a new cell at each semicolon.
  expect(exportRows([["x;=1+1;-5;+2", "a\t@b", "a\n=c"]])).toEqual([["x;'=1+1;-5;'+2", "a\t'@b", "a\n'=c"]]);
  expect(writeCsv([["a", "b,c", ""], ["", "", ""]])).toBe('a,"b,c"\n');
  expect(fromOutside([["=1+1", "2"]])).toEqual([["'=1+1", "2"]]);
});

function sheet(text: string) {
  const heard: string[] = [];
  const made = createSheet(text, { widths: [], heading: true }, { change: (value: string) => heard.push(value) });
  document.querySelector("#app")!.append(made.element);
  return { made, heard };
}
const grid = () => document.querySelector<HTMLElement>(".sheet-view")!;
const cell = (r: number, c: number) => document.querySelector<HTMLElement>(`td[data-r="${r}"][data-c="${c}"]`)!;
const press = (name: string, more: object = {}) => fireEvent.keyDown(document.activeElement!, { key: name, ...more });

it("is filled by keyboard and recalculates", () => {
  const { made, heard } = sheet("2,=A1*10\n");
  expect(cell(0, 1)).toHaveTextContent("20");
  expect(heard).toEqual([]);
  grid().focus();
  press("5");
  press("Enter");
  expect(cell(0, 1)).toHaveTextContent("50");
  press("Tab");
  press("Enter");
  (document.activeElement as HTMLInputElement).value = "=SUM(A1:B1)";
  press("Enter");
  expect(cell(1, 1)).toHaveTextContent("55");
  expect(made.value()).toBe("5,=A1*10\n,=SUM(A1:B1)\n");
  grid().focus();
  press("z", { metaKey: true });
  expect(made.value()).toBe("5,=A1*10\n");
});

it("takes cells pasted from a spreadsheet and copies values back", () => {
  const { made } = sheet("");
  grid().focus();
  fireEvent.paste(grid(), { clipboardData: { getData: () => 'a\tb\n=1+1\t"two\nlines"\n' } });
  expect(made.value()).toBe("a,b\n'=1+1,\"two\nlines\"\n");
  const setData = vi.fn();
  fireEvent.copy(grid(), { clipboardData: { setData } });
  expect(setData).toHaveBeenCalledWith("text/plain", "a\tb\n'=1+1\t\"two\nlines\"");
});

it("adds, moves and removes rows and columns, and widens one", () => {
  const { made } = sheet("a,b\nc,d\n");
  made.op("after", "row");
  made.op("forward", "col");
  expect(made.value()).toBe("b,a\n,\nd,c\n");
  made.op("remove", "row");
  expect(made.value()).toBe("b,a\nd,c\n");
  made.op("wider", "col");
  expect(made.look().widths[1]).toBe(160);
});

it("stays within 20,000 cells", () => {
  const row = Array(100).fill("1").join(",");
  const { made } = sheet(Array(200).fill(row).join("\n"));
  made.op("add", "row");
  expect(made.value().split("\n").length).toBe(201);
});

it("keeps a large table within its limit, and still takes a paste inside it", () => {
  const text = "1,2,3,4\n".repeat(5000);
  const made = createSheet(text, { widths: [], heading: false });
  document.querySelector("#app")!.append(made.element);
  expect(made.element.querySelectorAll("td")).toHaveLength(20000);
  fireEvent.paste(made.element.querySelector(".sheet-view")!, { clipboardData: { getData: () => "9" } });
  expect(made.value().startsWith("9,2,3,4\n")).toBe(true);
  // 20,000 cells take the page of a test long on a busy computer.
}, 90_000);

it("works out a long running total quickly and right", () => {
  const rows = Array.from({ length: 10000 }, (_, i) => ["1", `=SUM($A$1:A${i + 1})`]);
  const started = performance.now();
  const done = compute(rows);
  expect(done.get("9999:1")).toBe(10000);
  expect(performance.now() - started).toBeLessThan(1500);
  // The same total asked in another order, over formulas, and with a problem half way.
  expect(shown([["1", "=SUM(A1:A3)"], ["=A1+1", "=SUM(A1:A2)"], ["=1/0", "=SUM(A1:A3)"]]).map((r: string[]) => r[1]))
    .toEqual(["Division by zero", "3", "Division by zero"]);
});

it("keeps the cursor in plain text through a redraw and its own undo", () => {
  const { made } = editor("abc\n");
  made.plain();
  const source = () => document.querySelector<HTMLTextAreaElement>(".page-source")!;
  source().focus();
  fireEvent(source(), new InputEvent("beforeinput", { bubbles: true }));
  source().value = "abcd\n";
  source().setSelectionRange(4, 4);
  fireEvent.input(source());
  made.element.remove();
  document.querySelector("#app")!.append(made.element);
  made.restore();
  expect(document.activeElement).toBe(source());
  expect(source().selectionStart).toBe(4);
  fireEvent.keyDown(source(), { key: "z", metaKey: true });
  expect(made.value()).toBe("abc\n");
  expect(document.activeElement).toBe(source());
  expect(source().selectionStart).toBe(3);
});

it("counts numbers written with commas, a currency sign or a percent", () => {
  const rows = [["1,200.00"], ["$2,500"], ["€45"], ["10%"], ["-£1,000.50"]];
  const worked = (formula: string) => shown([...rows, [formula]])[5][0];
  expect(worked("=SUM(A1:A3)")).toBe("3745");
  expect(worked("=COUNT(A1:A5)")).toBe("5");
  expect(worked("=A4*200")).toBe("20");
  expect(worked("=A5+0")).toBe("-1000.5");
  expect(shown(rows)[3][0]).toBe("10%");
  expect(exportRows([["-1,200.00", "-$5", "-10%", "-1200,50"]])).toEqual([["-1,200.00", "-$5", "-10%", "'-1200,50"]]);
});

it("says which cells with digits a total left out", () => {
  const { made } = sheet('5,Rent\n"1200,50",\n"1,20",\n=SUM(A1:A3),=SUM(B1:B1)\n');
  const line = () => made.element.querySelector(".sheet-left")!.textContent;
  expect(cell(3, 0)).toHaveTextContent("5");
  expect(line()).toBe("2 cells were left out: A2, A3");
  made.element.querySelector<HTMLElement>(".sheet-view")!.focus();
  fireEvent.click(cell(1, 0));
  press("Delete");
  expect(line()).toBe("1 cell was left out: A3");
});
