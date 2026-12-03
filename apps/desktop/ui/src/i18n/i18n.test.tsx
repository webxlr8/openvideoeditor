import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { HelpMenu } from "../onboarding/HelpMenu";
import { initPreferences, updatePreferences } from "../prefs/store";
import {
  errorText,
  formatIn,
  interfaceLanguage,
  registerLocale,
  resolveLanguage,
  setLanguage,
  t,
} from ".";

// Reviewed locales are not shipped yet (group 5); these fixtures stand in for them.
const PL = {
  "status.items":
    "{count, plural, one {# element} few {# elementy} many {# elementów} other {# elementu}}",
};
const AR = {
  "status.items":
    "{count, plural, zero {لا عناصر} one {عنصر واحد} two {عنصران} few {# عناصر} many {# عنصرًا} other {# عنصر}}",
};
const DE = {
  "menu.help.shortcuts": "Tastenkürzel",
  "help.gettingStarted": "Erste Schritte",
  "error.not_found": "Nicht gefunden.",
};

afterEach(() => setLanguage("en"));

describe("t()", () => {
  it("formats English plurals and placeholders", () => {
    expect(t("status.items", { count: 1 })).toBe("1 item");
    expect(t("status.items", { count: 5 })).toBe("5 items");
    expect(t("keymap.conflict", { chord: "S", action: "Toggle snapping" })).toBe(
      "S is already used by “Toggle snapping”.",
    );
  });

  it("uses the plural forms Polish needs", () => {
    registerLocale("pl", PL);
    expect([1, 2, 5, 22, 25, 1.5].map((n) => formatIn("pl", "status.items", { count: n }))).toEqual([
      "1 element",
      "2 elementy",
      "5 elementów",
      "22 elementy",
      "25 elementów",
      "1,5 elementu",
    ]);
  });

  it("uses the six plural forms Arabic needs", () => {
    registerLocale("ar", AR);
    const forms = [0, 1, 2, 3, 11, 100].map((n) => formatIn("ar", "status.items", { count: n }));
    expect(forms[0]).toBe("لا عناصر");
    expect(forms[1]).toBe("عنصر واحد");
    expect(forms[2]).toBe("عنصران");
    expect(forms[3]).toContain("عناصر");
    expect(forms[4]).toContain("عنصرًا");
    expect(forms[5]).toMatch(/عنصر$/);
  });

  it("falls back to English for a missing string, never to the key", () => {
    registerLocale("de", DE);
    setLanguage("de");
    expect(interfaceLanguage()).toBe("de");
    expect(t("menu.help.shortcuts")).toBe("Tastenkürzel");
    expect(t("help.sample")).toBe("Try the sample project");
    expect(document.documentElement.lang).toBe("de");
  });

  it("rejects unknown keys at compile time", () => {
    // @ts-expect-error: not a key of locales/en.json; `tsc` fails if this ever type-checks.
    const text = t("no.such.key");
    expect(text).toBe("");
  });

  it("resolves Same as system to an available system language, else English", () => {
    registerLocale("de", DE);
    expect(resolveLanguage("system", ["de-AT", "en-US"])).toBe("de");
    expect(resolveLanguage("system", ["ja-JP"])).toBe("en");
    expect(resolveLanguage("de", ["ja-JP"])).toBe("de");
    expect(resolveLanguage("xx", ["en-GB"])).toBe("en");
  });
});

describe("errors by code", () => {
  it("translates a code the language has, with the English message as fallback", () => {
    registerLocale("de", DE);
    const notFound = { code: "not_found", message: "The project “Demo” was not found." };
    const io = { code: "io", message: "Could not write /tmp/x." };
    expect(errorText(notFound, "de")).toBe("Nicht gefunden.");
    // No German text for `io`: the English message with its code.
    expect(errorText(io, "de")).toBe("Could not write /tmp/x. (io)");
    // In English the native message is shown as it is.
    expect(errorText(notFound, "en")).toBe("The project “Demo” was not found.");
  });
});

describe("live language change", () => {
  it("relabels the in-window Help menu without a restart", async () => {
    registerLocale("de", DE);
    await act(async () => initPreferences());
    render(<HelpMenu variant="icon" onShortcuts={() => {}} />);
    fireEvent.click(screen.getByTestId("help"));
    expect(screen.getByTestId("help-shortcuts").textContent).toContain("Keyboard shortcuts");
    await act(async () => updatePreferences({ language: "de" }));
    expect(screen.getByTestId("help-shortcuts").textContent).toContain("Tastenkürzel");
    expect(screen.getByTestId("help-getting-started").textContent).toBe("Erste Schritte");
    // Untranslated entries stay in English.
    expect(screen.getByTestId("help-sample").textContent).toBe("Try the sample project");
    // The native menu (macOS) heard about it through the same preference.
    expect(window.__oveMock!.preferences.language).toBe("de");
  });
});
