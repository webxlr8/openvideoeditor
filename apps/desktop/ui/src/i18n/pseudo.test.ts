// Pseudo-locales (add-preferences-i18n-and-keymaps D6, task 3.2): they keep every message's syntax, and only a
// development build offers them.
import { IntlMessageFormat } from "intl-messageformat";
import { afterEach, describe, expect, it } from "vitest";
import enJson from "../../../locales/en.json";
import {
  PSEUDO_LANGUAGES,
  formatIn,
  isRightToLeft,
  mapMessageText,
  offeredLanguages,
  pseudoAccented,
  pseudoMirrored,
  setLanguage,
} from ".";

afterEach(() => setLanguage("en"));

describe("pseudo-locales", () => {
  it("change only message text: arguments, plural syntax, # and quoted literals stay", () => {
    const up = (s: string) => s.toUpperCase();
    expect(mapMessageText("Hide {app} now", up)).toBe("HIDE {app} NOW");
    expect(mapMessageText("{count, plural, one {# item} other {# items}} left", up)).toBe(
      "{count, plural, one {# ITEM} other {# ITEMS}} LEFT",
    );
    expect(mapMessageText("Use '{braces}' here", up)).toBe("USE '{braces}' HERE");
    expect(mapMessageText("it''s {n}", up)).toBe("IT''S {n}");
  });

  it("en-XA is accented, longer and in brackets; every message still formats with the same arguments", () => {
    expect(pseudoAccented("Hide {app}")).toMatch(/^\[Ĥîđé \{app\} ·+\]$/);
    const en = enJson as Record<string, string>;
    for (const [key, message] of Object.entries(en)) {
      const pseudo = pseudoAccented(message);
      expect(pseudo.length, key).toBeGreaterThan(message.length);
      // Argument names: the word after a brace that opens an argument (odd depth), not branch text.
      const names = (m: string) => {
        const found: string[] = [];
        let depth = 0;
        for (let i = 0; i < m.length; i++) {
          if (m[i] === "{") {
            depth++;
            if (depth % 2 === 1) found.push(/^\s*(\w+)/.exec(m.slice(i + 1))?.[1] ?? "");
          } else if (m[i] === "}") depth--;
        }
        return found.sort();
      };
      expect(names(pseudo), key).toEqual(names(message));
      const args = Object.fromEntries(names(message).map((n) => [n, 2]));
      expect(() => new IntlMessageFormat(pseudo, "en").format(args), key).not.toThrow();
      expect(() => new IntlMessageFormat(pseudoMirrored(message), "ar").format(args), key).not.toThrow();
    }
  });

  it("ar-XB wraps text runs in a right-to-left override and is written right to left", () => {
    expect(pseudoMirrored("Hide {app}")).toBe("‮Hide ‬{app}");
    expect(isRightToLeft("ar-XB")).toBe(true);
    expect(isRightToLeft("en-XA")).toBe(false);
    setLanguage("ar-XB");
    expect(document.documentElement.dir).toBe("rtl");
    setLanguage("en");
    expect(document.documentElement.dir).toBe("ltr");
  });

  it("are offered in development builds only", () => {
    expect(offeredLanguages(false)).toEqual(["en"]);
    expect(offeredLanguages(false).some((l) => PSEUDO_LANGUAGES.includes(l))).toBe(false);
    expect(offeredLanguages(true)).toEqual(["en", "en-XA", "ar-XB"]);
    // Tests run as a development build: the catalogs are loaded.
    expect(formatIn("en-XA", "menu.app.hide", { app: "OVE" })).toMatch(/^\[Ĥîđé ötĥéŕš|^\[/);
  });
});
