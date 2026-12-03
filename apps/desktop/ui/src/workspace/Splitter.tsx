// A draggable splitter between two regions (add-workspace-modes-and-background-access D1, task 1.1-1.2).
// The size follows the pointer at once (local state); the preference is written once, when the drag ends.
// While a splitter is dragged, the stream backend keeps the last frame on screen (`isSplitterDragging`), and the
// native viewer rectangle follows once per animation frame (`useViewerRectSync`).

import { useRef } from "react";
import type { PanelSizes_Serialize as PanelSizes } from "../bindings";
import { dragSize } from "./layout";

let dragging = 0;
const listeners = new Set<(on: boolean) => void>();

/** True while any splitter is being dragged. */
export function isSplitterDragging(): boolean {
  return dragging > 0;
}

/** Calls `cb` when a drag starts (true) and ends (false); returns the unsubscribe. */
export function onSplitterDrag(cb: (on: boolean) => void): () => void {
  listeners.add(cb);
  return () => listeners.delete(cb);
}

function setDragging(on: boolean) {
  dragging = Math.max(0, dragging + (on ? 1 : -1));
  listeners.forEach((l) => l(dragging > 0));
}

export function Splitter({
  region,
  value,
  sign,
  onChange,
  onCommit,
  label,
}: {
  /** Which size it changes. */
  region: keyof PanelSizes;
  /** The size now, in thousandths. */
  value: number;
  /** +1 when moving right (or down) grows the region. */
  sign: 1 | -1;
  onChange: (v: number) => void;
  onCommit: (v: number) => void;
  label: string;
}) {
  const drag = useRef<{ start: number; from: number; extent: number; last: number } | null>(null);
  const vertical = region === "timeline";
  const finish = (el: HTMLElement, id: number) => {
    const d = drag.current;
    drag.current = null;
    if (el.hasPointerCapture?.(id)) el.releasePointerCapture(id);
    if (!d) return;
    setDragging(false);
    onCommit(d.last);
  };
  return (
    <div
      className={`splitter ${vertical ? "splitter-row" : "splitter-col"}`}
      role="separator"
      aria-orientation={vertical ? "horizontal" : "vertical"}
      aria-label={label}
      aria-valuenow={value}
      aria-valuemin={0}
      aria-valuemax={1000}
      tabIndex={0}
      data-testid={`splitter-${region}`}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        e.currentTarget.setPointerCapture?.(e.pointerId);
        drag.current = {
          start: vertical ? e.clientY : e.clientX,
          from: value,
          extent: vertical ? window.innerHeight : window.innerWidth,
          last: value,
        };
        setDragging(true);
      }}
      onPointerMove={(e) => {
        const d = drag.current;
        if (!d) return;
        const pos = vertical ? e.clientY : e.clientX;
        d.last = dragSize(region, d.from, pos - d.start, d.extent, sign);
        onChange(d.last);
      }}
      onPointerUp={(e) => finish(e.currentTarget, e.pointerId)}
      onPointerCancel={(e) => finish(e.currentTarget, e.pointerId)}
      onKeyDown={(e) => {
        // Arrow keys move it by 2% of the editor.
        const step = { ArrowLeft: -20, ArrowUp: -20, ArrowRight: 20, ArrowDown: 20 }[e.key];
        if (step === undefined) return;
        e.preventDefault();
        e.stopPropagation();
        const next = dragSize(region, value, step * sign, 1000, 1);
        onChange(next);
        onCommit(next);
      }}
    />
  );
}
