// The window's view of the native preferences store (add-preferences-i18n-and-keymaps D1, `preferences.rs`).
//
// - `initPreferences()` runs once at start: it reads the file, moves the old web-storage keys in (once), and
//   subscribes to `preferencesChanged`, so a change made in another window shows here at once.
// - `usePreferences()` re-renders a component on every change; `getPreferences()` reads without a component.
// - `updatePreferences(patch)` applies the change here at once and sends it; the native answer replaces it.
//
// The native side owns the file. Nothing here writes web storage.

import { useSyncExternalStore } from "react";
import type {
  KeymapNotice,
  PreferencesPatch_Deserialize as PreferencesPatch,
  Preferences_Serialize as Preferences,
} from "../bindings";
import { commands, events } from "../bridge";
import { fire } from "../notify";

export type { KeymapNotice, Preferences, PreferencesPatch };

/** What the app uses until the file is read (the same defaults as the native side). */
export const DEFAULT_PREFERENCES: Preferences = {
  version: 1,
  language: "system",
  notifications: true,
  crashReports: false,
  keymap: { preset: "default", overrides: {} },
  keymapNotice: "notNeeded",
  clipColors: {},
  clipPalette: "default",
  webStorageMigrated: false,
};

/** The old web-storage keys moved into the file on the first start after this change. */
export const OLD_SHORTCUTS_KEY = "ove.shortcuts";
export const OLD_CRASH_KEY = "ove.crashReports";

let current: Preferences = DEFAULT_PREFERENCES;
let recovered: string | null = null;
const listeners = new Set<() => void>();
let started: Promise<void> | null = null;

function set(next: Preferences) {
  current = next;
  listeners.forEach((l) => l());
}

export function getPreferences(): Preferences {
  return current;
}

export function subscribePreferences(cb: () => void): () => void {
  listeners.add(cb);
  return () => listeners.delete(cb);
}

export function usePreferences(): Preferences {
  return useSyncExternalStore(subscribePreferences, getPreferences, getPreferences);
}

/** Where an unreadable preferences file was kept, once (`""`: it could not be kept); null otherwise. */
export function takeRecoveredNotice(): string | null {
  const r = recovered;
  recovered = null;
  return r;
}

function readOld(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

/** Reads the preferences, moves the old web-storage keys in once, and follows changes from every window. */
export function initPreferences(): Promise<void> {
  started ??= (async () => {
    await events.preferencesChanged.listen((e) => set(e.payload));
    const view = await commands.preferencesGet();
    if (view.status === "error") return;
    recovered = view.data.recoveredFrom ?? null;
    set(view.data.preferences);
    if (!current.webStorageMigrated) {
      const migrated = await commands.preferencesMigrateWeb({
        shortcuts: readOld(OLD_SHORTCUTS_KEY),
        crashReports: readOld(OLD_CRASH_KEY),
      });
      if (migrated.status === "ok") {
        set(migrated.data);
        try {
          localStorage.removeItem(OLD_SHORTCUTS_KEY);
          localStorage.removeItem(OLD_CRASH_KEY);
        } catch {
          // Nothing to remove (private window).
        }
      }
    }
  })();
  return started;
}

/** Changes preferences: here at once, then in the file and in every other window. */
export function updatePreferences(patch: PreferencesPatch): void {
  const local = { ...current };
  for (const [k, v] of Object.entries(patch)) if (v !== undefined && v !== null) Object.assign(local, { [k]: v });
  set(local);
  fire(
    (async () => {
      const r = await commands.preferencesUpdate(patch);
      if (r.status === "ok") set(r.data);
      else throw new Error(r.error.message);
    })(),
  );
}

/** Tests: back to defaults and not started. */
export function resetPreferencesForTests(): void {
  started = null;
  recovered = null;
  set(DEFAULT_PREFERENCES);
}
