// Caption styles in the UI: the style list from the core (the same presets the renderer draws), a preview of each
// drawn by the export renderer, and transcript helpers shared by the Captions panel and the inspector.

import { useEffect, useState } from "react";
import { commands } from "./bridge";
import { type MessageKey, t, useT } from "./i18n";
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

const ANIMATION_LABEL: Record<string, MessageKey> = {
  word: "captions.animation.word",
  "word-pop": "captions.animation.wordPop",
  pulse: "captions.animation.pulse",
  reveal: "captions.animation.reveal",
  stacked: "captions.animation.stacked",
  spotlight: "captions.animation.spotlight",
};

/** An animation's name in the interface language (its id when it has none). */
export const animationLabel = (id: string) => {
  const key = ANIMATION_LABEL[id];
  return key ? t(key) : id;
};

/** Behind-subject styles need subject masks, which the renderer doesn't make yet: they draw in front of everything.
 * English; the inspector reads it until its text moves to the locale file (`behindSubjectNote` is the message). */
export const BEHIND_SUBJECT_NOTE = "draws in front until subject masks arrive";

/** `BEHIND_SUBJECT_NOTE` in the interface language. */
export const behindSubjectNote = () => t("captions.behindSubjectNote");

export const behindSubject = (p: CaptionPreset) => p.composition === "behind-subject";

/** A style's name for pickers, with the behind-subject caveat when it applies. */
export const presetLabel = (p: CaptionPreset) =>
  behindSubject(p) ? t("captions.presetBehind", { name: p.label }) : p.label;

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
  const t = useT();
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
    const timer = window.setInterval(() => setN((k) => (k + 1) % frames.length), FRAME_MS);
    return () => window.clearInterval(timer);
  }, [frames]);
  if (!frames.length) return <span className="caption-sample-line" data-testid={`caption-sample-${preset.id}`} />;
  return (
    <img
      className="caption-sample-img"
      src={frames[n % frames.length]}
      alt={t("captions.sampleAlt", { name: preset.label })}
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

/** Languages offered for transcription (ISO 639-1) and their names' message keys; "auto" detects. */
export const CAPTION_LANGUAGES: [string, MessageKey][] = [
  ["auto", "captions.language.auto"],
  ["en", "captions.language.en"],
  ["es", "captions.language.es"],
  ["fr", "captions.language.fr"],
  ["de", "captions.language.de"],
  ["it", "captions.language.it"],
  ["pt", "captions.language.pt"],
  ["nl", "captions.language.nl"],
  ["pl", "captions.language.pl"],
  ["tr", "captions.language.tr"],
  ["ru", "captions.language.ru"],
  ["uk", "captions.language.uk"],
  ["ar", "captions.language.ar"],
  ["hi", "captions.language.hi"],
  ["ml", "captions.language.ml"],
  ["ta", "captions.language.ta"],
  ["ja", "captions.language.ja"],
  ["ko", "captions.language.ko"],
  ["zh", "captions.language.zh"],
  ["id", "captions.language.id"],
  ["vi", "captions.language.vi"],
];
