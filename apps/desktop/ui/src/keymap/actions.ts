// Keymap actions that do not come from a key press reach their handlers here: the native app menu (macOS) runs
// them by id, and actions owned by one component (full screen in the viewer, focus in the chat composer, the
// transcript's pause removal, the project search on Home) are requested here by the app's key handler.

import { useEffect, useRef } from "react";

const EVENT = "ove:action";
/** Requests no mounted component has taken yet: the component takes them when it mounts (the chat panel opens). */
const pending = new Set<string>();
/** Actions being run now: the run under way reaches every listener, the owner included. */
const running = new Set<string>();

/** Runs a keymap action by id (a registry id, or `openSettings`). */
export function runMenuAction(id: string): void {
  if (typeof window === "undefined") return;
  running.add(id);
  try {
    window.dispatchEvent(new CustomEvent<string>(EVENT, { detail: id }));
  } finally {
    running.delete(id);
  }
}

/** Calls `cb` for every action run from a menu; returns the unsubscribe. */
export function onMenuAction(cb: (id: string) => void): () => void {
  const on = (e: Event) => cb((e as CustomEvent<string>).detail);
  window.addEventListener(EVENT, on);
  return () => window.removeEventListener(EVENT, on);
}

/** Asks the component that owns `id` to run it, now if it is mounted, else when it mounts. */
export function requestAction(id: string): void {
  // Asked again by a listener of the same run (the editor hears menu runs and asks the owner): asking again ran the
  // action until the call stack overflowed.
  if (running.has(id)) return;
  pending.add(id);
  runMenuAction(id);
}

/** For the component that owns an action: runs `cb` for requests and menu runs of `id`, and for a request made
 * before it mounted. */
export function useActionRequest(id: string, cb: () => void): void {
  const ref = useRef(cb);
  useEffect(() => {
    ref.current = cb;
  });
  useEffect(() => {
    if (pending.delete(id)) ref.current();
    return onMenuAction((got) => {
      if (got !== id) return;
      pending.delete(id);
      ref.current();
    });
  }, [id]);
}
