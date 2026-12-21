// Workspace layout presets (add-workspace-modes-and-background-access D1): Edit, Assistant, Review and Vertical.
// Each preset says which panels show and how large they are. Sizes are fractions of the editor, stored in thousandths
// per preset in the preferences (`layout.sizes`), so each preset remembers the sizes the person dragged it to.
// Maximise (backtick) shows one region alone and a second press restores the layout as it was.

import type { PanelSizes_Serialize as PanelSizes } from "../bindings";
import type { MessageKey } from "../i18n";

export type PresetId = "edit" | "assistant" | "review" | "vertical";
/** The regions a splitter resizes or maximise shows alone. */
export type Region = "panel" | "viewer" | "timeline" | "chat";

export interface LayoutPreset {
  id: PresetId;
  label: MessageKey;
  /** Keymap action that switches to it. */
  action: string;
  /** Default sizes in thousandths: side panel and chat of the editor's width, timeline of its height. */
  sizes: { panel: number; chat: number; timeline: number };
  /** Panels the preset shows when chosen. */
  open: { panelOpen: boolean; chatOpen: boolean; timelineOpen: boolean; viewerOpen: boolean };
}

export const PRESETS: LayoutPreset[] = [
  {
    id: "edit",
    label: "layout.edit",
    action: "layoutEdit",
    sizes: { panel: 167, chat: 200, timeline: 218 },
    open: { panelOpen: true, chatOpen: true, timelineOpen: true, viewerOpen: true },
  },
  {
    id: "assistant",
    label: "layout.assistant",
    action: "layoutAssistant",
    sizes: { panel: 150, chat: 320, timeline: 218 },
    open: { panelOpen: true, chatOpen: true, timelineOpen: true, viewerOpen: true },
  },
  {
    id: "review",
    label: "layout.review",
    action: "layoutReview",
    sizes: { panel: 150, chat: 200, timeline: 150 },
    open: { panelOpen: false, chatOpen: false, timelineOpen: true, viewerOpen: true },
  },
  {
    id: "vertical",
    label: "layout.vertical",
    action: "layoutVertical",
    sizes: { panel: 150, chat: 200, timeline: 180 },
    open: { panelOpen: true, chatOpen: true, timelineOpen: true, viewerOpen: true },
  },
];

/** Limits in thousandths, so no splitter can hide a region or push another off screen. */
export const LIMITS: Record<keyof PanelSizes, [number, number]> = {
  panel: [100, 450],
  chat: [120, 550],
  timeline: [80, 650],
};

/** Smallest region sizes in CSS pixels on a window of 1280 or more: the side panel and the chat never get narrower than
 * their old fixed widths, which their contents are laid out for (the 1280×800 layout check). */
export const MIN_PX: Record<keyof PanelSizes, number> = { panel: 320, chat: 384, timeline: 120 };
/** On a narrower window (the app opens down to 1024 px) those minimums shrink with it, in proportion to 1280 px, so
 * the viewer and timeline keep room (the 1024×640 layout check). */
const MIN_AT_1280_VW: Record<keyof PanelSizes, number | null> = { panel: 25, chat: 30, timeline: null };

export function presetOf(id: string | undefined): LayoutPreset {
  return PRESETS.find((p) => p.id === id) ?? PRESETS[0];
}

/** The sizes in force for a preset: what the person set there, else the preset's defaults. */
export function sizesFor(preset: string, stored: Partial<Record<string, PanelSizes>>): PanelSizes {
  const p = presetOf(preset);
  const s = stored[p.id];
  return {
    panel: s?.panel || p.sizes.panel,
    chat: s?.chat || p.sizes.chat,
    timeline: s?.timeline || p.sizes.timeline,
  };
}

export function clampSize(key: keyof PanelSizes, v: number): number {
  const [lo, hi] = LIMITS[key];
  return Math.round(Math.min(hi, Math.max(lo, v)));
}

/** The stored sizes with one preset's size changed. */
export function withSize(
  stored: Partial<Record<string, PanelSizes>>,
  preset: string,
  key: keyof PanelSizes,
  value: number,
): Record<string, PanelSizes> {
  const now = sizesFor(preset, stored);
  const out: Record<string, PanelSizes> = {};
  for (const [k, v] of Object.entries(stored)) if (v) out[k] = v;
  out[presetOf(preset).id] = { ...now, [key]: clampSize(key, value) };
  return out;
}

/**
 * A splitter drag: the new size in thousandths from the size when the drag began, the pointer travel in pixels and the
 * editor's extent along the drag. `sign` is +1 when moving the pointer right or down grows the region.
 */
export function dragSize(
  key: keyof PanelSizes,
  startThousandths: number,
  deltaPx: number,
  extentPx: number,
  sign: 1 | -1,
): number {
  if (extentPx <= 0) return startThousandths;
  return clampSize(key, startThousandths + (sign * deltaPx * 1000) / extentPx);
}

/** The CSS sizes of the regions: thousandths of the editor, but never under the region's minimum in pixels. */
export function cssSizes(s: PanelSizes): Record<string, string> {
  const px = (key: keyof PanelSizes, axis: "vw" | "vh") => {
    const vw = MIN_AT_1280_VW[key];
    const least = vw === null ? `${MIN_PX[key]}px` : `min(${MIN_PX[key]}px, ${vw}vw)`;
    return `max(${least}, ${s[key] / 10}${axis})`;
  };
  return {
    "--panel-w": px("panel", "vw"),
    "--chat-w": px("chat", "vw"),
    "--timeline-h": px("timeline", "vh"),
  };
}

/**
 * Maximise: the region alone, or back to the layout as it was on the second press. A press on another region while
 * one is maximised maximises that region instead.
 */
export function toggleMaximise(current: Region | null, focused: Region): Region | null {
  return current === focused ? null : focused;
}

/** The region an element belongs to: the side panel (or inspector), the viewer, the timeline (and its transport bar)
 * or the chat. */
export function regionOf(el: Element | null): Region | null {
  const found = el?.closest?.(".side-panel, .viewer-area, .timeline, .transport, .scrub-row, .chat");
  if (!found) return null;
  if (found.classList.contains("side-panel")) return "panel";
  if (found.classList.contains("viewer-area")) return "viewer";
  if (found.classList.contains("chat")) return "chat";
  return "timeline";
}

/** The panels shown while a region is maximised (the stored layout is not changed). */
export function maximisedLayout<L extends { panelOpen: boolean; chatOpen: boolean; timelineOpen: boolean; viewerOpen: boolean }>(
  layout: L,
  max: Region | null,
): L {
  if (!max) return layout;
  return {
    ...layout,
    panelOpen: max === "panel",
    viewerOpen: max === "viewer",
    timelineOpen: max === "timeline",
    chatOpen: max === "chat",
  };
}

/** A 9:16 (or other portrait) project the Vertical preset was not yet suggested for. */
export function shouldSuggestVertical(
  aspect: string | undefined,
  projectId: string | null | undefined,
  preset: string,
  suggested: string[],
): boolean {
  if (!aspect || !projectId || preset === "vertical") return false;
  const [w, h] = aspect.split(":").map(Number);
  if (!(w > 0 && h > 0) || w >= h) return false;
  return !suggested.includes(projectId);
}
