// The language shown in the recorder and the language sent for recordings and files stay the same.
import { expect, it } from "vitest";
import { spokenLanguage } from "../mercury/views/SpeechChoice";

const whisper = { id: "tiny", status: "installed" };
const kurdish = { id: "tinyasr-ku", status: "installed" };
const indic = { id: "tinyasr-gu-bn-pa-si-or-as", status: "installed" };

it("keeps a stored pack language while a pack that knows it is installed", () => {
  expect(spokenLanguage("ku", [whisper, kurdish])).toBe("ku");
  expect(spokenLanguage("or", [whisper, indic])).toBe("or");
});

it("goes back to Automatic when the pack that offered the stored language was deleted", () => {
  expect(spokenLanguage("ku", [whisper])).toBe("auto");
  expect(spokenLanguage("ku", [whisper, { ...kurdish, status: "available" }])).toBe("auto");
  expect(spokenLanguage("or", [whisper, kurdish])).toBe("auto");
});

it("leaves the usual languages and Automatic alone", () => {
  for (const code of ["", "auto", "en", "fr", "de"]) {
    expect(spokenLanguage(code, [whisper])).toBe(code || "auto");
  }
  // While the list of models is not known, the stored choice is kept.
  expect(spokenLanguage("ku", undefined)).toBe("ku");
});
