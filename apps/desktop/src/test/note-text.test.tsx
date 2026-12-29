import { fireEvent, render, screen, within } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { NoteText } from "../mercury/components/NoteText";

const go = vi.fn();
const tick = vi.fn();
function show(body: string) {
  const { container } = render(
    <NoteText
      body={body}
      open={(name) => (name.startsWith("Ana") ? { title: "Ana Lima", go } : undefined)}
      picture={(name) => (name === "gone.png" ? undefined : `/pictures/${name}`)}
      tick={tick}
    />,
  );
  return container.firstElementChild as HTMLElement;
}

it("shows a callout with its words as a box, and one that folds closed", () => {
  const page = show("> [!warning] Power\n> The kiln needs **32 A**.\n> - ask [[Ana Lima|Ana]]\n\n> [!tip]- Later\n> hidden\n\n> just a quote");
  const [box, fold, quote] = [...page.children] as HTMLElement[];
  expect(box).toHaveClass("callout", "warn");
  expect(box).toHaveTextContent("PowerThe kiln needs 32 A.ask Ana");
  fireEvent.click(within(box).getByRole("button", { name: "Ana" }));
  expect(go).toHaveBeenCalledOnce();
  expect(fold.tagName).toBe("DETAILS");
  expect(fold).not.toHaveAttribute("open");
  expect(quote.tagName).toBe("BLOCKQUOTE");
  expect(page).not.toHaveTextContent("[!");
  expect(page).not.toHaveTextContent(">");
});

it("shows pictures of the folder, says which one is missing and loads none from the web", () => {
  const page = show("![[kiln.png|200]] ![Glaze](Pictures/my%20glaze.jpg) ![[gone.png]] ![Tracker](https://example.com/t.png)");
  const shown = within(page).getAllByRole("img");
  expect(shown.map((img) => img.getAttribute("src"))).toEqual(["/pictures/kiln.png", "/pictures/Pictures/my glaze.jpg"]);
  expect(shown[0]).toHaveAttribute("width", "200");
  expect(page).toHaveTextContent("Picture not found: gone.png");
  expect(within(page).getByRole("link", { name: "Tracker" })).toHaveAttribute("href", "https://example.com/t.png");
  fireEvent.error(shown[0]);
  expect(page).toHaveTextContent("Picture not found: kiln.png");
});

it("keeps lists in each other, counts numbers on and ticks the box the vault means", () => {
  const page = show("```\n- [ ] in code\n```\n1. one\n   - below\n2. two\n\n- [x] done\n  - [ ] smaller\n* [ ] a star\n> - [ ] quoted");
  const numbers = page.querySelector("ol")!;
  expect(numbers.children).toHaveLength(2);
  expect(numbers.children[0].querySelector("ul")).toHaveTextContent("below");
  const boxes = within(page).getAllByRole("checkbox");
  expect(boxes.map((box) => (box as HTMLInputElement).disabled)).toEqual([false, false, true, true]);
  fireEvent.click(boxes[1]);
  expect(tick).toHaveBeenLastCalledWith(2);
});

it("reads the small signs and leaves prices alone", () => {
  const page = show("Decision: *front* ~~top~~ ==loader== #glaze %%note to self%%, from $5 to $10. ^decision-1\n\n$$E = P \\cdot t$$\n\n[site](https://example.com) and [note](Ana%20Lima.md), <b>not bold</b>");
  expect(page.querySelector("em")).toHaveTextContent("front");
  expect(page.querySelector("s")).toHaveTextContent("top");
  expect(page.querySelector("mark")).toHaveTextContent("loader");
  expect(page.querySelector(".note-tag")).toHaveTextContent("#glaze");
  expect(page.children[0].textContent).toBe("Decision: front top loader #glaze , from $5 to $10.");
  expect(page.querySelector(".formula")).toHaveTextContent("E = P \\cdot t");
  expect(within(page).getByRole("link", { name: "site" })).toHaveAttribute("href", "https://example.com");
  expect(within(page).getByRole("button", { name: "note" })).toBeInTheDocument();
  expect(page).toHaveTextContent("<b>not bold</b>");
  expect(screen.queryByText("decision-1")).toBeNull();
});

it("shows a text of signs that nests without end, as a broken file may hold it", () => {
  const steps = Array.from({ length: 1500 }, (_, n) => " ".repeat(2 * n) + "- step").join("\n");
  for (const text of [">".repeat(20000) + " deep", "> ".repeat(20000) + "deep", steps]) {
    const page = show(text);
    expect(page).toHaveTextContent(text === steps ? "step" : "deep");
    expect(page.querySelectorAll("li")).toHaveLength(text === steps ? 1500 : 0);
  }
});
