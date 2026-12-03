// The two-up viewer (add-edit-planners-and-links 5.3): while a slip, slide or roll is dragged in the trim tool, the
// viewer shows the frames at the affected edit points side by side. The timeline asks for the frames of the planned
// edit at each pointer move; one request is in flight at a time and only the newest waiting one is sent next, so the
// latest request wins (the core also drops a request a newer one overtook).
import { useSyncExternalStore } from "react";
import type { TwoUpFrame } from "./bindings";
import { commands } from "./bridge";

export type TwoUpState = {
  left: TwoUpFrame | null;
  right: TwoUpFrame | null;
  /** `performance.now()` of the pointer move these frames answer. */
  asked: number;
  /** Time the core spent on them, milliseconds. */
  coreMs: number;
};

/** Each side's width in pixels: the core scales frames to this (one size per drag keeps its decoders open). */
export const TWO_UP_WIDTH = 640;

let state: TwoUpState | null = null;
const listeners = new Set<() => void>();
let lastSeq = 0;
let inFlight = false;
let waiting: { request: string; asked: number; drag: number } | null = null;
/** The drag in progress (0: none). */
let drag = 0;
let drags = 0;

function publish(next: TwoUpState | null) {
  state = next;
  listeners.forEach((l) => l());
}

/** A request number above every earlier one, also across reloads of the page (the core keeps the highest seen). */
function nextSeq() {
  lastSeq = Math.max(lastSeq + 1, Date.now() * 1000);
  return lastSeq;
}

async function pump() {
  if (inFlight) return;
  while (waiting) {
    const { request, asked, drag: of } = waiting;
    waiting = null;
    inFlight = true;
    try {
      const r = await commands.twoUp(request, nextSeq(), TWO_UP_WIDTH);
      if (of === drag && r.status === "ok" && !r.data.stale)
        publish({ left: r.data.left ?? null, right: r.data.right ?? null, asked, coreMs: r.data.ms ?? 0 });
    } catch {
      // A failed request only means the previous pair stays up.
    } finally {
      inFlight = false;
    }
  }
}

/** Starts a drag that shows two-up frames. */
export function beginTwoUp() {
  drag = ++drags;
  waiting = null;
}

/** Asks for the frames of a planned slip, slide or roll (the `ove-edit` request the drag would apply). */
export function requestTwoUp(request: object) {
  if (!drag) beginTwoUp();
  waiting = { request: JSON.stringify(request), asked: performance.now(), drag };
  pump().catch(() => undefined);
}

/** The drag ended: back to the normal view. */
export function endTwoUp() {
  drag = 0;
  waiting = null;
  if (state) publish(null);
}

export function useTwoUp(): TwoUpState | null {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => state,
  );
}
