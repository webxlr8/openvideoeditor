// Keymap actions that do not come from a key press: the native app menu (macOS) and in-window menus run them
// through here, and the same handlers as the keyboard pick them up (`keys.ts`, `App.tsx`, `Editor.tsx`).

const EVENT = "ove:action";

/** Runs a keymap action by id (a registry id, or `openSettings`). */
export function runMenuAction(id: string): void {
  if (typeof window === "undefined") return;
  window.dispatchEvent(new CustomEvent<string>(EVENT, { detail: id }));
}

/** Calls `cb` for every action run from a menu; returns the unsubscribe. */
export function onMenuAction(cb: (id: string) => void): () => void {
  const on = (e: Event) => cb((e as CustomEvent<string>).detail);
  window.addEventListener(EVENT, on);
  return () => window.removeEventListener(EVENT, on);
}
