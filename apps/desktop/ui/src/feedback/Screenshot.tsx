// The window screenshot in Send feedback (add-workspace-modes-and-background-access D8, task 6.1): off by default;
// when the person turns it on, the dialog steps aside, the window's web view is captured (no OS permission), and the
// preview shows the video frame blurred by default. Dragging on the preview crops it. Nothing is saved until the
// person presses Save report, and nothing is ever sent.

import { useEffect, useRef, useState } from "react";
import type { AppError, ShotOptions_Deserialize as ShotOptions } from "../bindings";
import { commands } from "../bridge";
import { useT } from "../i18n";
import { fire, runCommand } from "../notify";

type Rect = { x: number; y: number; width: number; height: number };

/** The viewer's rectangle in the window (CSS pixels), if it is on screen. */
function viewerRect(): Rect | null {
  const el = document.querySelector('[data-testid="viewer-rect"]');
  if (!el) return null;
  const r = el.getBoundingClientRect();
  return r.width > 0 && r.height > 0 ? { x: r.left, y: r.top, width: r.width, height: r.height } : null;
}

const frames = (n: number) =>
  new Promise<void>((done) => {
    const step = (left: number) => (left <= 0 ? done() : requestAnimationFrame(() => step(left - 1)));
    step(n);
  });

export interface ScreenshotState {
  /** The options to save the screenshot with, or null when it is not included. */
  options: ShotOptions | null;
}

export function ScreenshotSection({
  onChange,
  onHide,
  onError,
}: {
  onChange: (s: ScreenshotState) => void;
  /** The dialog hides itself while the window is captured. */
  onHide: (hidden: boolean) => void;
  onError: (e: AppError) => void;
}) {
  const t = useT();
  const [on, setOn] = useState(false);
  const [blur, setBlur] = useState(true);
  const [base, setBase] = useState<{ viewer: Rect | null; cssWidth: number; cssHeight: number } | null>(null);
  const [crop, setCrop] = useState<Rect | null>(null);
  const [preview, setPreview] = useState<string | null>(null);
  const drag = useRef<{ x: number; y: number } | null>(null);
  const img = useRef<HTMLImageElement>(null);

  const options: ShotOptions | null =
    on && base ? { viewer: base.viewer, blurViewer: blur, crop, cssWidth: base.cssWidth } : null;
  const key = JSON.stringify(options);
  useEffect(() => {
    onChange({ options });
    if (!options) return;
    runCommand(commands.feedbackPreview(options), setPreview, onError);
    // `key` stands for the options.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  const capture = async () => {
    onHide(true);
    await frames(2);
    const shot = { viewer: viewerRect(), cssWidth: window.innerWidth, cssHeight: window.innerHeight };
    const r = await commands.feedbackCapture();
    onHide(false);
    if (r.status === "error") {
      setOn(false);
      return onError(r.error);
    }
    setCrop(null);
    setBase(shot);
  };

  /** A point on the preview in window CSS pixels. */
  const at = (e: React.PointerEvent) => {
    const box = img.current?.getBoundingClientRect();
    if (!box || !base || box.width <= 0) return null;
    const s = base.cssWidth / box.width;
    return { x: (e.clientX - box.left) * s, y: (e.clientY - box.top) * s };
  };

  return (
    <div className="feedback-shot" data-testid="feedback-shot">
      <label className="gen-check">
        <input
          type="checkbox"
          checked={on}
          data-testid="feedback-shot-toggle"
          onChange={(e) => {
            setOn(e.target.checked);
            if (e.target.checked) fire(capture(), onError);
            else {
              setBase(null);
              setPreview(null);
              runCommand(commands.feedbackDiscard(), undefined, onError);
            }
          }}
        />{" "}
        {t("feedback.shot.include")}
      </label>
      {on && base && (
        <>
          <label className="gen-check">
            <input
              type="checkbox"
              checked={blur}
              data-testid="feedback-shot-blur"
              onChange={(e) => setBlur(e.target.checked)}
            />{" "}
            {t("feedback.shot.blur")}
          </label>
          <p className="muted small">{t("feedback.shot.cropHint")}</p>
          {preview && (
            <div className="feedback-shot-preview">
              <img
                ref={img}
                src={preview}
                alt={t("feedback.shot.preview")}
                data-testid="feedback-shot-preview"
                draggable={false}
                onPointerDown={(e) => {
                  // A cropped preview shows the crop only: reset it to crop again.
                  if (crop) return;
                  const p = at(e);
                  if (p) drag.current = p;
                }}
                onPointerUp={(e) => {
                  const a = drag.current;
                  const b = at(e);
                  drag.current = null;
                  if (!a || !b) return;
                  const r = {
                    x: Math.min(a.x, b.x),
                    y: Math.min(a.y, b.y),
                    width: Math.abs(a.x - b.x),
                    height: Math.abs(a.y - b.y),
                  };
                  if (r.width >= 8 && r.height >= 8) setCrop(r);
                }}
              />
            </div>
          )}
          {crop && (
            <button className="btn link" data-testid="feedback-shot-uncrop" onClick={() => setCrop(null)}>
              {t("feedback.shot.uncrop")}
            </button>
          )}
        </>
      )}
    </div>
  );
}
