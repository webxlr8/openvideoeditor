import { readFileSync } from "node:fs";
import { join } from "node:path";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../App";
import { GeneralSettings } from "../prefs/GeneralSettings";
import { initPreferences, resetPreferencesForTests } from "../prefs/store";
import { AppearanceSettings } from "./AppearanceSettings";
import {
  AA,
  CLIP_KINDS,
  LABEL_DARK,
  LABEL_LIGHT,
  PALETTES,
  clipKindOf,
  contrast,
  labelColor,
  luminance,
} from "./clipColors";

const cssVar = (name: string) => document.documentElement.style.getPropertyValue(name);

describe("clip colours (7.2)", () => {
  it("computes WCAG contrast like the reference values", () => {
    expect(luminance("#ffffff")).toBeCloseTo(1, 5);
    expect(luminance("#000000")).toBe(0);
    expect(contrast("#ffffff", "#000000")).toBeCloseTo(21, 5);
    expect(contrast("#777777", "#ffffff")).toBeCloseTo(4.48, 2);
  });

  it("keeps every clip label at WCAG AA or better in every palette", () => {
    for (const [name, palette] of Object.entries(PALETTES)) {
      expect(Object.keys(palette).sort(), name).toEqual([...CLIP_KINDS].sort());
      for (const kind of CLIP_KINDS) {
        const bg = palette[kind];
        expect(contrast(labelColor(bg), bg), `${name} ${kind} ${bg}`).toBeGreaterThanOrEqual(AA);
      }
      // One colour per kind.
      expect(new Set(Object.values(palette)).size, name).toBe(CLIP_KINDS.length);
    }
  });

  it("switches to dark label text on a very light colour", () => {
    expect(labelColor("#f5f0c0")).toBe(LABEL_DARK);
    expect(contrast(LABEL_DARK, "#f5f0c0")).toBeGreaterThanOrEqual(AA);
    expect(labelColor("#202060")).toBe(LABEL_LIGHT);
    // Okabe–Ito yellow (captions) gets dark text.
    expect(labelColor(PALETTES.colorblind.caption)).toBe(LABEL_DARK);
  });

  it("has the default palette in tokens.css for the first paint", () => {
    const tokens = readFileSync(join(__dirname, "tokens.css"), "utf8");
    for (const kind of CLIP_KINDS) {
      expect(tokens, kind).toContain(`--clip-${kind}: ${PALETTES.default[kind]};`);
      expect(tokens, kind).toContain(`--clip-${kind}-label: ${labelColor(PALETTES.default[kind])};`);
    }
  });

  it("knows each clip's kind, generated media first", () => {
    const media = [
      { id: "m1", path: "C:\\Lib\\P.ove\\media\\generated\\job1.png" },
      { id: "m2", path: "/lib/P.ove/media/clip.mp4" },
    ] as Parameters<typeof clipKindOf>[1];
    expect(clipKindOf({ kind: "image", mediaId: "m1" }, media)).toBe("generated");
    expect(clipKindOf({ kind: "video", mediaId: "m2" }, media)).toBe("video");
    expect(clipKindOf({ kind: "code" }, media)).toBe("motion");
    expect(clipKindOf({ kind: "lottie" }, media)).toBe("motion");
    expect(clipKindOf({ kind: "caption" }, media)).toBe("caption");
    expect(clipKindOf({ kind: "adjustment" }, media)).toBeNull();
  });

  it("colours every audio clip at once and keeps the colour after a restart", async () => {
    render(<App />);
    fireEvent.click(screen.getByTestId("home-open"));
    await screen.findByTestId("editor");
    await waitFor(() => expect(screen.getAllByTestId("clip").length).toBeGreaterThan(0));
    expect(screen.getAllByTestId("clip")[0].dataset.clipKind).toBe("video");
    render(<AppearanceSettings />);
    fireEvent.change(screen.getByTestId("clip-color-input-audio"), { target: { value: "#00aa00" } });
    expect(cssVar("--clip-audio")).toBe("#00aa00");
    expect(window.__oveMock!.preferences.clipColors.audio).toBe("#00aa00");
    // A restart: the window starts again and reads the file.
    document.documentElement.style.removeProperty("--clip-audio");
    resetPreferencesForTests();
    await act(async () => initPreferences());
    expect(cssVar("--clip-audio")).toBe("#00aa00");
    expect(cssVar("--clip-audio-label")).toBe(labelColor("#00aa00"));
  });
});

describe("Settings → General and Appearance (7.3)", () => {
  it("offers Same as system and the reviewed languages only", () => {
    render(<GeneralSettings />);
    const options = [...screen.getByTestId<HTMLSelectElement>("language-select").options].map((o) => o.value);
    expect(options).toEqual(["system", "en"]);
    fireEvent.change(screen.getByTestId("language-select"), { target: { value: "en" } });
    expect(window.__oveMock!.preferences.language).toBe("en");
    // Finish notifications are on by default and can be switched off (add-workspace-modes-and-background-access 3.4).
    const notify = screen.getByTestId<HTMLInputElement>("notifications-toggle");
    expect(notify.checked).toBe(true);
    fireEvent.click(notify);
    expect(window.__oveMock!.preferences.notifications).toBe(false);
    // Background mode is off until the person turns it on.
    expect(screen.getByTestId<HTMLInputElement>("background-toggle").checked).toBe(false);
  });

  it("chooses the colour-blind palette, previews readable labels, and resets", async () => {
    render(<AppearanceSettings />);
    fireEvent.change(screen.getByTestId("clip-palette"), { target: { value: "colorblind" } });
    await waitFor(() => expect(window.__oveMock!.preferences.clipPalette).toBe("colorblind"));
    expect(cssVar("--clip-caption")).toBe(PALETTES.colorblind.caption);
    expect(screen.getByTestId("clip-swatch-caption").dataset.label).toBe(LABEL_DARK);
    fireEvent.change(screen.getByTestId("clip-color-input-video"), { target: { value: "#fafafa" } });
    expect(screen.getByTestId("clip-swatch-video").dataset.label).toBe(LABEL_DARK);
    fireEvent.click(screen.getByTestId("clip-colors-reset"));
    await waitFor(() => expect(window.__oveMock!.preferences.clipPalette).toBe("default"));
    expect(window.__oveMock!.preferences.clipColors).toEqual({});
    expect(cssVar("--clip-video")).toBe(PALETTES.default.video);
  });
});
