// The keymap in use now: the person's preferences on top of the registry (add-preferences-i18n-and-keymaps D8).
// Key handling, the shortcut overlay, the in-window menus and the native app menu all read it from here, so a
// rebind shows everywhere at once.

import { useSyncExternalStore } from "react";
import { getPreferences, subscribePreferences, updatePreferences } from "../prefs/store";
import {
  type Chord,
  type KeymapPrefs,
  PLATFORM,
  type RebindResult,
  accelerator,
  chordLabel,
  effectiveChords,
  rebind,
} from "./keymap";
import { ACTIONS } from "./registry";

let source: KeymapPrefs | null = null;
let chords = new Map<string, Chord | null>();

/** Every action's chord now (`null`: none). */
export function currentChords(): Map<string, Chord | null> {
  const prefs = getPreferences().keymap;
  if (prefs !== source) {
    source = prefs;
    chords = effectiveChords(prefs);
  }
  return chords;
}

export function chordOf(id: string): Chord | null {
  return currentChords().get(id) ?? null;
}

/** How an action's chord reads now (`—` when it has none). */
export function shortcutOf(id: string): string {
  return chordLabel(chordOf(id));
}

/** The native menu's accelerators: actions whose chord uses Command or Ctrl. */
export function menuAccelerators(): Record<string, string> {
  const out: Record<string, string> = {};
  for (const a of ACTIONS) {
    const acc = accelerator(chordOf(a.id));
    if (acc) out[a.id] = acc;
  }
  return out;
}

/** Rebinds an action in the person's keymap (Settings → Shortcuts); a conflict or a reserved chord changes nothing
 * and is returned for the caller to show. */
export function rebindAction(id: string, chord: Chord, opts: { swap?: boolean } = {}): RebindResult {
  const r = rebind(getPreferences().keymap, id, chord, opts);
  if (r.kind === "ok") setKeymap(r.prefs);
  return r;
}

/** Replaces the person's keymap (preset and rebinds). */
export function setKeymap(next: KeymapPrefs): void {
  updatePreferences({ keymap: keymapPatch(next) });
}

/** A keymap as the preferences store takes it. */
export function keymapPatch(next: KeymapPrefs): { preset: string; overrides: Record<string, Chord | null> } {
  const overrides: Record<string, Chord | null> = {};
  for (const [id, chord] of Object.entries(next.overrides)) if (chord !== undefined) overrides[id] = chord;
  return { preset: next.preset, overrides };
}

/** The person's keymap as stored. */
export function keymapPrefs(): KeymapPrefs {
  return getPreferences().keymap;
}

/** For components: re-renders when the keymap changes; returns the chords map. */
export function useKeymap(): Map<string, Chord | null> {
  return useSyncExternalStore(subscribePreferences, currentChords, currentChords);
}

export { PLATFORM };
