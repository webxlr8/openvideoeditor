// The light theme and "Same as system" (add-workspace-modes-and-background-access task 7.1). The real-app axe
// contrast check of both themes runs in the app end-to-end suite (e2e-app/flows.mjs, "appearance: … both themes").

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { initPreferences } from "../prefs/store";
import { AppearanceSettings } from "./AppearanceSettings";
import { CLIP_KINDS, clipColors, contrast, labelColor } from "./clipColors";
import { MOCK_DEFAULT_PREFERENCES } from "../prefs/mockPrefs";
import { applyTheme, resolveTheme } from "./theme";

const CSS = readFileSync(join(__dirname, "tokens.css"), "utf8");

/** The tokens of a block (`:root {` or `:root[data-theme="light"] {`), over the dark ones for the light theme. */
function tokens(theme: "dark" | "light"): Record<string, string> {
  const block = (head: string) => {
    const at = CSS.indexOf(head);
    const body = CSS.slice(at + head.length, CSS.indexOf("\n}", at));
    return Object.fromEntries([...body.matchAll(/(--[\w-]+):\s*(#[0-9a-fA-F]{6})/g)].map((m) => [m[1], m[2]]));
  };
  const dark = block(":root {");
  return theme === "dark" ? dark : { ...dark, ...block(':root[data-theme="light"] {') };
}

afterEach(() => applyTheme("dark"));

describe("light theme (7.1)", () => {
  it("redefines every surface, line and text token", () => {
    const dark = tokens("dark");
    const light = CSS.slice(CSS.indexOf(':root[data-theme="light"]'));
    for (const name of Object.keys(dark)) {
      if (/^--(clip|decor-(1[7-9]|2\d|30))/.test(name)) continue; // Clip colours and vivid decor stay.
      expect(light.includes(`${name}:`), name).toBe(true);
    }
  });

  it("keeps text readable on its surfaces in both themes (WCAG AA 4.5:1)", () => {
    for (const theme of ["dark", "light"] as const) {
      const t = tokens(theme);
      for (const bg of ["--bg-0", "--bg-1", "--bg-2", "--bg-3"]) {
        expect(contrast(t["--text"], t[bg]), `${theme} text on ${bg}`).toBeGreaterThanOrEqual(4.5);
        expect(contrast(t["--muted"], t[bg]), `${theme} muted on ${bg}`).toBeGreaterThanOrEqual(4.5);
      }
      for (const n of [1, 2, 3, 4, 5, 6]) {
        expect(contrast(t[`--text-${n}`], t["--bg-1"]), `${theme} text-${n}`).toBeGreaterThanOrEqual(4.5);
      }
      expect(contrast(t["--danger"], t["--bg-1"]), `${theme} danger`).toBeGreaterThanOrEqual(4.5);
      // Clip labels follow the clip colour, which is the same in both themes.
      for (const kind of CLIP_KINDS) {
        const bg = clipColors(MOCK_DEFAULT_PREFERENCES)[kind];
        expect(contrast(labelColor(bg), bg), `${theme} ${kind} label`).toBeGreaterThanOrEqual(4.5);
      }
    }
  });

  it("applies the choice at once, and Same as system follows an OS change without a restart", async () => {
    let light = false;
    const listeners = new Set<() => void>();
    // eslint-disable-next-line @typescript-eslint/unbound-method -- put back as it was
    const real = window.matchMedia;
    window.matchMedia = ((q: string) =>
      ({
        get matches() {
          return q.includes("light") && light;
        },
        media: q,
        addEventListener: (_: string, cb: () => void) => listeners.add(cb),
        removeEventListener: (_: string, cb: () => void) => listeners.delete(cb),
      }) as unknown as MediaQueryList);
    try {
      await act(() => initPreferences());
      render(<AppearanceSettings />);
      expect(document.documentElement.dataset.theme).toBe("dark");
      fireEvent.change(screen.getByTestId("theme-select"), { target: { value: "light" } });
      expect(document.documentElement.dataset.theme).toBe("light");
      expect(window.__oveMock!.preferences.theme).toBe("light");
      fireEvent.change(screen.getByTestId("theme-select"), { target: { value: "system" } });
      expect(document.documentElement.dataset.theme).toBe("dark");
      // The OS switches to light mode.
      light = true;
      act(() => listeners.forEach((l) => l()));
      expect(document.documentElement.dataset.theme).toBe("light");
      light = false;
      act(() => listeners.forEach((l) => l()));
      expect(document.documentElement.dataset.theme).toBe("dark");
      expect(resolveTheme("nonsense")).toBe("dark");
    } finally {
      window.matchMedia = real;
    }
  });
});
