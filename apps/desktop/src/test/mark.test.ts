import { describe, expect, it } from "vitest";
import { locate, markNext, takeMark } from "../mark";

const marked = (text: string, passage: string) => {
  const at = locate(text, passage);
  return at && text.slice(at[0], at[1]);
};

describe("the passage of a citation", () => {
  it("is found where it stands after an edit", () => {
    const passage = "The mooring fee is paid in April.";
    const edited = `Été.\n\nA new paragraph.\n\n${passage}`;
    expect(marked(edited, passage)).toBe(passage);
    expect(locate(edited, passage)![0]).toBe(edited.indexOf("The mooring"));
  });

  it("keeps its first line when the rest has changed, and marks nothing when that is gone", () => {
    expect(marked("Fees\nNew figures.", "Fees\nOld figures.")).toBe("Fees");
    expect(locate("Nothing of it is left.", "Fees are due.")).toBeNull();
  });

  it("is handed to the source it belongs to, once", () => {
    markNext("a", "words");
    expect(takeMark("b")).toBe("");
    expect(takeMark("a")).toBe("words");
    expect(takeMark("a")).toBe("");
  });
});
