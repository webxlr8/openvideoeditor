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
import { runMenuAction } from "../keymap/actions";
import { menuAccelerators } from "../keymap/live";
import { setLanguage } from "../i18n";
import { applyClipColors } from "../theme/clipColors";
import { applyTheme } from "../theme/theme";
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
  layout: { preset: "edit", sizes: {} },
  verticalSuggested: [],
  aspectChosen: [],
  aspectPrompt: true,
  backgroundMode: false,
  backgroundNoticeShown: false,
  theme: "dark",
  lastSeenVersion: null,
  claudeProfile: null,
};

/** The old web-storage keys moved into the file on the first start after this change. */
export const OLD_SHORTCUTS_KEY = "ove.shortcuts";
export const OLD_CRASH_KEY = "ove.crashReports";

let current: Preferences = DEFAULT_PREFERENCES;
let recovered: string | null = null;
const listeners = new Set<() => void>();
let started: Promise<void> | null = null;
/** The native events are followed once per window (tests start the store again; the listeners stay). */
let listening: Promise<void> | null = null;

function set(next: Preferences) {
  current = next;
  // The interface language and the clip colours follow at once (no restart).
  setLanguage(next.language);
  applyClipColors(next);
  applyTheme(next.theme);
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
    listening ??= (async () => {
      await events.preferencesChanged.listen((e) => set(e.payload));
      await events.menuAction.listen((e) => runMenuAction(e.payload.action));
      subscribePreferences(syncAppMenu);
    })();
    await listening;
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
    // The native app menu (macOS) follows the keymap and the language; the window knows the system language.
    syncAppMenu();
  })();
  return started;
}

let menuSent = "";

/** Sends the keymap's accelerators and the system language to the native app menu when they changed. */
function syncAppMenu() {
  const accelerators = menuAccelerators();
  const system = typeof navigator !== "undefined" ? (navigator.language ?? null) : null;
  const key = JSON.stringify([accelerators, system]);
  if (key === menuSent) return;
  menuSent = key;
  fire(commands.appMenuSync(accelerators, system));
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
  menuSent = "";
  recovered = null;
  set(DEFAULT_PREFERENCES);
}
