// Speakers in the editor (add-speakers-and-caption-tools 1.6): the project's speaker list and where each speaker
// talks in each media file, loaded per project revision, and the waveform tint switch (remembered on this computer).

import { useEffect, useState } from "react";
import { commands, events } from "./bridge";

export interface Speaker {
  id: string;
  name: string;
  color: string;
}

/** `[start, end, speaker id]` in source seconds. */
export type SpeakerRange = [number, number, string];

export interface SpeakersView {
  rev: number;
  speakers: Speaker[];
  media: Record<string, { identified: boolean; ranges: SpeakerRange[] }>;
  model: { id: string; installed: boolean; runtimeInstalled: boolean; downloadBytes: number; host: string; licence: string };
}

const views = new Map<number, Promise<SpeakersView | null>>();
let latest: SpeakersView | null = null;

/** The speakers of the open project at revision `rev` (one request per revision). */
export function loadSpeakers(rev: number): Promise<SpeakersView | null> {
  let p = views.get(rev);
  if (!p) {
    p = commands.speakersView().then(
      (r) => {
        if (r.status !== "ok") return null;
        const v = JSON.parse(r.data) as SpeakersView;
        latest = v;
        for (const l of listeners) l();
        return v;
      },
      () => null,
    );
    if (views.size > 20) views.clear();
    views.set(rev, p);
  }
  return p;
}

/** Forgets loaded views (after a model install, which changes no revision). */
export function refreshSpeakers(): void {
  views.clear();
  for (const l of listeners) l();
}

const listeners = new Set<() => void>();
const TINT_KEY = "ove.speakerTint";
let tint = (() => {
  try {
    return localStorage.getItem(TINT_KEY) !== "off";
  } catch {
    return true;
  }
})();

/** Whether waveforms are tinted by speaker (on by default). */
export function speakerTint(): boolean {
  return tint;
}

export function setSpeakerTint(on: boolean): void {
  tint = on;
  try {
    localStorage.setItem(TINT_KEY, on ? "on" : "off");
  } catch {
    // Not remembered: private window or blocked storage.
  }
  for (const l of listeners) l();
}

/** Re-renders on tint changes and newly loaded views; returns the speakers at `rev`. */
export function useSpeakers(rev: number | undefined): SpeakersView | null {
  const [tick, bump] = useState(0);
  const [view, setView] = useState<SpeakersView | null>(latest);
  useEffect(() => {
    const on = () => bump((n) => n + 1);
    listeners.add(on);
    return () => {
      listeners.delete(on);
    };
  }, []);
  useEffect(() => {
    if (rev === undefined) return;
    let live = true;
    loadSpeakers(rev)
      .then((v) => {
        if (live) setView(v);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [rev, tick]);
  return view;
}

let following = false;

/** Keeps `latest` current without a revision at hand (the timeline's clips): loads the open project's speakers once,
 * then again after every project change. */
function follow(): void {
  if (following) return;
  following = true;
  commands
    .projectView()
    .then((r) => {
      if (r.status === "ok" && r.data) loadSpeakers(r.data.rev ?? 0).catch(() => undefined);
    })
    .catch(() => undefined);
  events.projectChanged
    .listen((e) => {
      if (e.payload) loadSpeakers(e.payload.rev ?? 0).catch(() => undefined);
    })
    .catch(() => {
      following = false;
    });
}

/** The most recently loaded speakers of the open project; re-renders when they or the tint change. */
export function useLatestSpeakers(): SpeakersView | null {
  const [, bump] = useState(0);
  useEffect(() => {
    follow();
    const on = () => bump((n) => n + 1);
    listeners.add(on);
    return () => {
      listeners.delete(on);
    };
  }, []);
  return latest;
}

/** The colour of the speaker talking at source time `t` of `media`, when tint is on and it is known. */
export function speakerColorAt(view: SpeakersView | null, media: string | null | undefined, t: number): string | null {
  if (!view || !media || !tint) return null;
  const ranges = view.media[media]?.ranges;
  if (!ranges?.length) return null;
  let lo = 0;
  let hi = ranges.length - 1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    const [a, b, s] = ranges[mid];
    if (t < a) hi = mid - 1;
    else if (t >= b) lo = mid + 1;
    else return view.speakers.find((x) => x.id === s)?.color ?? null;
  }
  return null;
}
