// Timelines in the editor (add-timelines-nesting-and-multicam): which tracks and items a timeline tab shows, and the
// multicam program item under the playhead. Open tabs and each tab's zoom are view state, never document edits.

import type { ItemView_Serialize, ProjectView_Serialize, TrackView_Serialize } from "./bindings";

export const MAIN_TIMELINE = "tl_main";

/** The timeline a track belongs to. */
export function timelineOf(t: TrackView_Serialize): string {
  return t.timelineId ?? MAIN_TIMELINE;
}

/** The project as one timeline tab shows it: that timeline's tracks and items, and its length. */
export function scopeProject(p: ProjectView_Serialize | null, timeline: string): ProjectView_Serialize | null {
  if (!p) return p;
  if (!p.timelines?.length && timeline === MAIN_TIMELINE) return p;
  const tracks = p.tracks.filter((t) => timelineOf(t) === timeline);
  const ids = new Set(tracks.map((t) => t.id));
  const items = p.items.filter((i) => ids.has(i.trackId));
  const tl = p.timelines?.find((t) => t.id === timeline);
  return {
    ...p,
    tracks,
    items,
    durationSeconds: tl?.durationSeconds ?? p.durationSeconds,
    aspectRatio: tl?.aspectRatio ?? p.aspectRatio,
    fps: tl?.fps ?? p.fps,
    markers: timeline === MAIN_TIMELINE ? p.markers : undefined,
  };
}

/** The multicam program item of the main timeline under the playhead, if any. */
export function programAt(p: ProjectView_Serialize | null, t: number): ItemView_Serialize | null {
  if (!p) return null;
  const main = new Set(p.tracks.filter((x) => timelineOf(x) === MAIN_TIMELINE).map((x) => x.id));
  return p.items.find((i) => i.kind === "multicam" && main.has(i.trackId) && (i.start ?? 0) <= t && t < (i.end ?? 0)) ?? null;
}

/** The angle members of a multicam group, in angle-number order. */
export function anglesOf(p: ProjectView_Serialize | null, group: string): TrackView_Serialize[] {
  return (p?.tracks ?? [])
    .filter((t) => timelineOf(t) === group && t.member?.angleNumber)
    .sort((a, b) => (a.member?.angleNumber ?? 0) - (b.member?.angleNumber ?? 0));
}

/** Per-tab view state: open tabs, the active one, and each tab's zoom (pixels per second; null fits). */
export interface TabState {
  open: string[];
  active: string;
  zoom: Record<string, number | null>;
}

export const INITIAL_TABS: TabState = { open: [MAIN_TIMELINE], active: MAIN_TIMELINE, zoom: {} };

/** Opens (or switches to) a timeline tab. */
export function openTab(s: TabState, id: string): TabState {
  return { ...s, open: s.open.includes(id) ? s.open : [...s.open, id], active: id };
}

/** Closes a tab (the main timeline's tab stays). */
export function closeTab(s: TabState, id: string): TabState {
  if (id === MAIN_TIMELINE) return s;
  const open = s.open.filter((t) => t !== id);
  return { ...s, open, active: s.active === id ? (open[open.length - 1] ?? MAIN_TIMELINE) : s.active };
}

/** The name the tab bar's "+" gives a new timeline: "Timeline 2", "Timeline 3", … (the first number not in use). */
export function newTimelineName(p: ProjectView_Serialize | null): string {
  const names = new Set((p?.timelines ?? []).map((t) => t.name));
  let n = Math.max(2, (p?.timelines?.length ?? 1) + 1);
  while (names.has(`Timeline ${n}`)) n++;
  return `Timeline ${n}`;
}

/** The timeline in `after` that `before` did not have (the one just made). */
export function addedTimeline(before: ProjectView_Serialize | null, after: ProjectView_Serialize): string | undefined {
  const had = new Set([MAIN_TIMELINE, ...(before?.timelines ?? []).map((t) => t.id)]);
  return (after.timelines ?? []).find((t) => !had.has(t.id))?.id;
}

/** Drops tabs of timelines that no longer exist. */
export function pruneTabs(s: TabState, p: ProjectView_Serialize | null): TabState {
  const ids = new Set([MAIN_TIMELINE, ...(p?.timelines ?? []).map((t) => t.id)]);
  const open = s.open.filter((t) => ids.has(t));
  if (open.length === s.open.length && ids.has(s.active)) return s;
  return { ...s, open, active: ids.has(s.active) ? s.active : MAIN_TIMELINE };
}
