// Clip colours per kind (add-preferences-i18n-and-keymaps D10, 7.2): one colour per kind of clip, a colour-blind-safe
// palette (Okabe–Ito), the person's own colours (Settings → Appearance, kept in preferences.json), and a label colour
// chosen from WCAG contrast so clip names stay readable on any colour.
//
// The timeline reads `--clip-<kind>`, `--clip-<kind>-label` and `--clip-<kind>-shadow` (tokens.css has the defaults
// for the first paint); `applyClipColors` sets them on <html> from the preferences.

import type { ProjectView_Serialize } from "../bindings";

export const CLIP_KINDS = ["video", "audio", "image", "text", "caption", "motion", "generated"] as const;
export type ClipKind = (typeof CLIP_KINDS)[number];

/** Palettes: the app's default, and Okabe–Ito (distinguishable with the common forms of colour blindness). */
export const PALETTES: Record<string, Record<ClipKind, string>> = {
  default: {
    video: "#4a3fa8",
    audio: "#2f6e5a",
    image: "#2f5f8a",
    text: "#5b4bb8",
    caption: "#7d4a8c",
    motion: "#8a5a24",
    generated: "#9c3f62",
  },
  colorblind: {
    // Okabe–Ito blue (#0072b2), a little darker so its light label reaches WCAG AA.
    video: "#006aa6",
    audio: "#009e73",
    image: "#56b4e9",
    text: "#e69f00",
    caption: "#f0e442",
    motion: "#cc79a7",
    generated: "#d55e00",
  },
};

/** The two label colours: the theme's text (light) and its darkest surface (dark). */
export const LABEL_LIGHT = "#ececef";
export const LABEL_DARK = "#111113";
/** WCAG 2 AA for normal text. */
export const AA = 4.5;

function channel(c: number): number {
  const s = c / 255;
  return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
}

/** WCAG 2 relative luminance of `#rrggbb`. */
export function luminance(hex: string): number {
  const n = parseInt(hex.slice(1, 7), 16);
  return 0.2126 * channel((n >> 16) & 255) + 0.7152 * channel((n >> 8) & 255) + 0.0722 * channel(n & 255);
}

/** WCAG 2 contrast ratio of two `#rrggbb` colours (1 to 21). */
export function contrast(a: string, b: string): number {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
}

/** The label colour with the higher contrast on `bg`. */
export function labelColor(bg: string): string {
  return contrast(LABEL_LIGHT, bg) >= contrast(LABEL_DARK, bg) ? LABEL_LIGHT : LABEL_DARK;
}

const HEX = /^#[0-9a-fA-F]{6}$/;

/** Each kind's colour now: the person's colour, else the palette's. */
export function clipColors(prefs: { clipPalette: string; clipColors: Partial<Record<string, string>> }): Record<ClipKind, string> {
  const palette = PALETTES[prefs.clipPalette] ?? PALETTES.default;
  const out = { ...palette };
  for (const k of CLIP_KINDS) {
    const own = prefs.clipColors[k];
    if (own && HEX.test(own)) out[k] = own.toLowerCase();
  }
  return out;
}

/** Sets the timeline's clip colour variables on <html>. */
export function applyClipColors(prefs: { clipPalette: string; clipColors: Partial<Record<string, string>> }): void {
  if (typeof document === "undefined") return;
  const style = document.documentElement.style;
  for (const [kind, bg] of Object.entries(clipColors(prefs))) {
    const label = labelColor(bg);
    style.setProperty(`--clip-${kind}`, bg);
    style.setProperty(`--clip-${kind}-label`, label);
    // A dark label needs no dark shadow behind it.
    style.setProperty(`--clip-${kind}-shadow`, label === LABEL_DARK ? "none" : "0 1px 2px rgba(0, 0, 0, 0.8)");
  }
}

/** The colour kind of a timeline item: generated media (in the bundle's `media/generated` folder) first, then the
 * item's type (`code` and `lottie` items are motion). Other items (adjustment layers, nests) have none. */
export function clipKindOf(
  item: { kind: string; mediaId?: string | null },
  media: ProjectView_Serialize["media"] | undefined,
): ClipKind | null {
  if (item.mediaId) {
    const path = media?.find((m) => m.id === item.mediaId)?.path.replace(/\\/g, "/") ?? "";
    if (path.includes("/media/generated/")) return "generated";
  }
  if (item.kind === "code" || item.kind === "lottie") return "motion";
  return (CLIP_KINDS as readonly string[]).includes(item.kind) ? (item.kind as ClipKind) : null;
}
