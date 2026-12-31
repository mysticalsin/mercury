import { describe, expect, it } from "vitest";
import { LANGUAGES, applyLanguage, languageLabel, t } from "../shell/i18n.js";
import { mark } from "../shell/icons.js";

describe("20-language RTL localization and Rain logo", () => {
  it("provides all 20 Agently interface languages with RTL on Arabic and Hebrew", () => {
    expect(LANGUAGES).toHaveLength(20);
    const names = new Set(LANGUAGES.map((l) => l.name));
    expect(names.size).toBe(20);

    const ar = applyLanguage("Arabic");
    expect(ar?.code).toBe("ar");
    expect(document.documentElement.dir).toBe("rtl");
    expect(document.documentElement.lang).toBe("ar");
    expect(t("Brain", "Arabic")).toBe("العقل");

    const he = applyLanguage("Hebrew");
    expect(he?.code).toBe("he");
    expect(document.documentElement.dir).toBe("rtl");
    expect(t("Settings", "Hebrew")).toBe("הגדרות");

    const fr = applyLanguage("French");
    expect(fr?.code).toBe("fr");
    expect(document.documentElement.dir).toBe("ltr");
    expect(t("Settings", "French")).toBe("Réglages");
    expect(languageLabel("French")).toContain("Français");

    expect(t("Agents", "Japanese")).toBe("エージェント");
    // Restore default English LTR for subsequent tests.
    applyLanguage("English");
    expect(document.documentElement.dir).toBe("ltr");
    expect(t("Settings", "English")).toBe("Settings");
  });

  it("keeps English until someone picks a language, and knows the newer names", () => {
    expect(applyLanguage()?.code).toBe("en");
    expect(t("Report a problem", "French")).toBe("Signaler un bug");
    expect(t("Report a problem", "English")).toBe("Report a problem");
  });

  it("renders the Rain logo SVG mark", () => {
    const html = mark(24);
    expect(html).toContain("rain-mark");
    expect(html).toContain("#16232A");
    expect(html).toContain("#C7DF4E");
  });
});
