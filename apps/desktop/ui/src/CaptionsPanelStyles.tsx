// Caption styles in the UI: the style list from the core (the same presets the renderer draws), a preview of each
// drawn by the export renderer, and transcript helpers shared by the Captions panel and the inspector.

import { useEffect, useState } from "react";
import { commands } from "./bridge";
import { fire, reportError } from "./notify";

export interface CaptionMark {
  kind: "none" | "color" | "box" | "ring" | "underline";
  color?: string;
  text?: string;
}

export interface CaptionPreset {
  id: string;
  label: string;
  family: string;
  /** The font library family that draws the style (the caption inspector's Font picker can change it). */
  fontFamily?: string;
  fontSize: number;
  fontWeight: number;
  textColor: string;
  highlightColor: string | null;
  mark: CaptionMark;
  position: "top" | "center" | "bottom";
  align: "left" | "center";
  uppercase: boolean;
  lowercase: boolean;
  letterSpacing: number;
  animation: string;
  stroke: { color: string; width: number } | null;
  shadow: { color: string; x: number; y: number } | null;
  panel: { color: string; perWord: boolean; radius: number } | null;
  composition: string;
}

export const DEFAULT_CAPTION_PRESET = "butter-serif";

let cached: Promise<CaptionPreset[]> | null = null;

/** The caption styles, loaded once from the core. */
export function loadCaptionPresets(): Promise<CaptionPreset[]> {
  cached ??= commands
    .captionPresets()
    .then((json) => JSON.parse(json) as CaptionPreset[])
    .catch((e: unknown) => {
      cached = null;
      reportError(e);
      return [];
    });
  return cached;
}

export function useCaptionPresets(): CaptionPreset[] {
  const [list, setList] = useState<CaptionPreset[]>([]);
  useEffect(() => {
    let live = true;
    fire(
      loadCaptionPresets().then((l) => {
        if (live) setList(l);
      }),
    );
    return () => {
      live = false;
    };
  }, []);
  return list;
}

const ANIMATION_LABEL: Record<string, string> = {
  word: "Word highlight",
  "word-pop": "Word pop",
  pulse: "Pulse",
  reveal: "Reveal",
  stacked: "Stacked",
  spotlight: "Spotlight",
};

export const animationLabel = (id: string) => ANIMATION_LABEL[id] ?? id;

/** Behind-subject styles need subject masks, which the renderer doesn't make yet: they draw in front of everything. */
export const BEHIND_SUBJECT_NOTE = "draws in front until subject masks arrive";

export const behindSubject = (p: CaptionPreset) => p.composition === "behind-subject";

/** A style's name for pickers, with the behind-subject caveat when it applies. */
export const presetLabel = (p: CaptionPreset) => (behindSubject(p) ? `${p.label} (${BEHIND_SUBJECT_NOTE})` : p.label);

/** Loaded preview frames per style and aspect (PNG data URLs). */
const previews = new Map<string, Promise<string[]>>();

function previewFrames(presetId: string, aspect: string): Promise<string[]> {
  const key = `${presetId}@${aspect}`;
  let p = previews.get(key);
  if (!p) {
    p = commands.captionPreview(presetId, aspect).then(
      (r) => (r.status === "ok" ? r.data : []),
      () => [],
    );
    previews.set(key, p);
  }
  return p;
}

/** Milliseconds per preview frame (8 frames: a 2.4 s loop). */
const FRAME_MS = 300;

/**
 * A style's preview (add-speakers-and-caption-tools D6): a short sample caption drawn by the export renderer at the
 * project's aspect, looped frame by frame. Nothing is drawn in CSS, so the preview matches the export.
 */
export function CaptionSample({ preset, aspect = "16:9" }: { preset: CaptionPreset; aspect?: string }) {
  const [frames, setFrames] = useState<string[]>([]);
  const [n, setN] = useState(0);
  useEffect(() => {
    let live = true;
    previewFrames(preset.id, aspect)
      .then((f) => {
        if (live) setFrames(f);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [preset.id, aspect]);
  useEffect(() => {
    if (frames.length < 2) return;
    const t = window.setInterval(() => setN((k) => (k + 1) % frames.length), FRAME_MS);
    return () => window.clearInterval(t);
  }, [frames]);
  if (!frames.length) return <span className="caption-sample-line" data-testid={`caption-sample-${preset.id}`} />;
  return (
    <img
      className="caption-sample-img"
      src={frames[n % frames.length]}
      alt={`${preset.label} caption style`}
      data-testid={`caption-sample-${preset.id}`}
    />
  );
}

export interface WordTiming {
  word: string;
  start: number;
  end: number;
}

export interface CaptionSegment {
  id: string;
  text: string;
  startTime: number;
  endTime: number;
  wordTimings?: WordTiming[];
}

/**
 * A segment with new text. Word timings are kept when the words still line up one to one (a spelling fix); otherwise
 * they are spread over the segment by word length, so the spoken-word highlight follows the edited words.
 */
export function retimeSegment(seg: CaptionSegment, text: string): CaptionSegment {
  const words = text.split(/\s+/).filter(Boolean);
  const old = seg.wordTimings ?? [];
  if (old.length === words.length && old.length > 0) return { ...seg, text, wordTimings: old.map((t, i) => ({ ...t, word: words[i] })) };
  if (old.length === 0) return { ...seg, text };
  const total = words.reduce((n, w) => n + w.length + 1, 0) || 1;
  const span = seg.endTime - seg.startTime;
  let t = seg.startTime;
  const wordTimings = words.map((w) => {
    const start = t;
    t += (span * (w.length + 1)) / total;
    return { word: w, start: Math.round(start * 1000) / 1000, end: Math.round(t * 1000) / 1000 };
  });
  return { ...seg, text, wordTimings };
}

/** Languages offered for transcription (ISO 639-1); "auto" detects. */
export const CAPTION_LANGUAGES: [string, string][] = [
  ["auto", "Detect automatically"],
  ["en", "English"],
  ["es", "Spanish"],
  ["fr", "French"],
  ["de", "German"],
  ["it", "Italian"],
  ["pt", "Portuguese"],
  ["nl", "Dutch"],
  ["pl", "Polish"],
  ["tr", "Turkish"],
  ["ru", "Russian"],
  ["uk", "Ukrainian"],
  ["ar", "Arabic"],
  ["hi", "Hindi"],
  ["ml", "Malayalam"],
  ["ta", "Tamil"],
  ["ja", "Japanese"],
  ["ko", "Korean"],
  ["zh", "Chinese"],
  ["id", "Indonesian"],
  ["vi", "Vietnamese"],
];
