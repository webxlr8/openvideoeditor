// What's new after an update (add-workspace-modes-and-background-access D9, task 6.3): the release's slides come
// with the app (`slides/<version>.json`, text by message key), are shown once when the app version is newer than
// `lastSeenVersion` in the preferences, and never on a fresh install. No network fetch. A slide's "Try it" runs a
// keymap action (an editor action waits until a project is open).

import { useEffect, useState } from "react";
import { commands } from "../bridge";
import { type MessageKey, useT } from "../i18n";
import { requestAction } from "../keymap/actions";
import { logError } from "../notify";
import { getPreferences, initPreferences, updatePreferences } from "../prefs/store";
import { Modal } from "../Support";

export interface Slide {
  title: MessageKey;
  text: MessageKey;
  /** A keymap action id that opens the feature. */
  tryIt?: string;
}

interface SlideFile {
  version: string;
  slides: Slide[];
}

const FILES = import.meta.glob<SlideFile>("./slides/*.json", { eager: true, import: "default" });

/** The bundled slides of a version (exact, else its release without a pre-release tag), or none. */
export function slidesFor(version: string): Slide[] {
  const files = Object.values(FILES);
  const exact = files.find((f) => f.version === version);
  const base = files.find((f) => f.version === version.split("-")[0]);
  return (exact ?? base)?.slides ?? [];
}

function parse(v: string): number[] | null {
  const m = /^(\d+)\.(\d+)\.(\d+)(?:-(.*))?$/.exec(v.trim());
  if (!m) return null;
  // A pre-release sorts before its release: 0.1.0-alpha.2 < 0.1.0.
  const pre = m[4] ? (m[4].match(/\d+/g) ?? []).map(Number) : [];
  return [Number(m[1]), Number(m[2]), Number(m[3]), m[4] ? 0 : 1, ...pre];
}

/** -1, 0 or 1; null when either is not a version. */
export function compareVersions(a: string, b: string): number | null {
  const x = parse(a);
  const y = parse(b);
  if (!x || !y) return null;
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    const d = (x[i] ?? 0) - (y[i] ?? 0);
    if (d !== 0) return Math.sign(d);
  }
  return 0;
}

/**
 * What to show at start: the slides of `current` when the app was updated since `lastSeen`. A fresh install (the
 * welcome is still due and nothing was seen) shows none.
 */
export function slidesDue(current: string, lastSeen: string | null, freshInstall: boolean): Slide[] {
  if (lastSeen === null) return freshInstall ? [] : slidesFor(current);
  const c = compareVersions(current, lastSeen);
  return c !== null && c > 0 ? slidesFor(current) : [];
}

/** Decides once per start, after the preferences and the onboarding state are read. */
export function useWhatsNew(freshInstall: boolean | null): [Slide[], () => void] {
  const [slides, setSlides] = useState<Slide[]>([]);
  useEffect(() => {
    if (freshInstall === null) return;
    let live = true;
    void (async () => {
      await initPreferences();
      const info = await commands.appInfo();
      if (info.status === "error" || !live) return;
      const current = info.data.version;
      if (compareVersions(current, current) === null) return; // A development build has no slides.
      const due = slidesDue(current, getPreferences().lastSeenVersion, freshInstall);
      // Seen (or skipped on a fresh install) once: the next start shows nothing.
      if (getPreferences().lastSeenVersion !== current) updatePreferences({ lastSeenVersion: current });
      if (live) setSlides(due);
    })().catch(logError);
    return () => {
      live = false;
    };
  }, [freshInstall]);
  return [slides, () => setSlides([])];
}

export function WhatsNewSlides({ slides, onClose }: { slides: Slide[]; onClose: () => void }) {
  const t = useT();
  const [i, setI] = useState(0);
  const s = slides[Math.min(i, slides.length - 1)];
  if (!s) return null;
  const last = i >= slides.length - 1;
  return (
    <Modal label={t("whatsNew.heading")} testId="whats-new-slides" className="support-modal" onClose={onClose}>
      <div className="whats-new-slide" data-testid="whats-new-slide" data-index={i}>
        <h4>{t(s.title)}</h4>
        <p>{t(s.text)}</p>
      </div>
      <p className="muted small">
        {i + 1} / {slides.length}
      </p>
      <div className="xp-actions">
        {s.tryIt && (
          <button
            className="btn"
            data-testid="whats-new-try"
            onClick={() => {
              onClose();
              requestAction(s.tryIt!);
            }}
          >
            {t("whatsNew.tryIt")}
          </button>
        )}
        {i > 0 && (
          <button className="btn" data-testid="whats-new-back" onClick={() => setI(i - 1)}>
            {t("whatsNew.back")}
          </button>
        )}
        <button
          className="btn primary"
          data-testid={last ? "whats-new-done" : "whats-new-next"}
          onClick={() => (last ? onClose() : setI(i + 1))}
        >
          {last ? t("whatsNew.done") : t("whatsNew.next")}
        </button>
      </div>
    </Modal>
  );
}
