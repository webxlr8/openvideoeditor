// The browser mock's preferences rules: the same as `preferences.rs` (patch, one-time web-storage migration), so
// tests and UI development behave like the app.

import type {
  Chord_Serialize,
  Preferences_Serialize as Preferences,
  PreferencesPatch_Deserialize as PreferencesPatch,
  WebStorageValues_Deserialize as WebStorageValues,
} from "../bindings";

export const MOCK_DEFAULT_PREFERENCES: Preferences = {
  version: 1,
  language: "system",
  notifications: true,
  crashReports: false,
  keymap: { preset: "default", overrides: {} },
  keymapNotice: "notNeeded",
  clipColors: {},
  clipPalette: "default",
  // The mock starts as a profile that already moved its keys (tests of the migration set it to false).
  webStorageMigrated: true,
  layout: { preset: "edit", sizes: {} },
  verticalSuggested: [],
  aspectChosen: [],
  aspectPrompt: true,
  backgroundMode: false,
  backgroundNoticeShown: false,
  theme: "dark",
  // The mock is a profile that already saw this version's slides (tests of what's new clear it).
  lastSeenVersion: "0.1.0",
  claudeProfile: null,
};

const SEEN_LIMIT = 500;
const keepLast = (ids: string[]) => [...new Set(ids.filter((x) => x))].slice(-SEEN_LIMIT);
const clampSize = (n: number | undefined) => Math.min(900, Math.max(0, Math.round(n ?? 0)));

const HEX = /^#[0-9a-fA-F]{6}$/;
const plain = (key: string): Chord_Serialize => ({ key, code: null, mod: false, shift: false, alt: false });

function full(c: { key: string; code?: string | null; mod?: boolean; shift?: boolean; alt?: boolean }): Chord_Serialize {
  return { key: c.key, code: c.code ?? null, mod: !!c.mod, shift: !!c.shift, alt: !!c.alt };
}

export function applyPatch(p: Preferences, patch: PreferencesPatch): Preferences {
  const next = structuredClone(p);
  if (patch.language != null) next.language = patch.language.trim() || "system";
  if (patch.notifications != null) next.notifications = patch.notifications;
  if (patch.crashReports != null) next.crashReports = patch.crashReports;
  if (patch.keymap != null)
    next.keymap = {
      preset: patch.keymap.preset ?? "default",
      overrides: Object.fromEntries(
        Object.entries(patch.keymap.overrides ?? {}).map(([k, v]) => [k, v ? full(v) : null]),
      ),
    };
  if (patch.keymapNotice != null) next.keymapNotice = patch.keymapNotice;
  if (patch.clipColors != null)
    next.clipColors = Object.fromEntries(Object.entries(patch.clipColors).filter(([, c]) => HEX.test(c)));
  if (patch.clipPalette != null) next.clipPalette = patch.clipPalette;
  if (patch.layout != null)
    next.layout = {
      preset: patch.layout.preset?.trim() || "edit",
      sizes: Object.fromEntries(
        Object.entries(patch.layout.sizes ?? {}).map(([k, s]) => [
          k,
          { panel: clampSize(s.panel), chat: clampSize(s.chat), timeline: clampSize(s.timeline) },
        ]),
      ),
    };
  if (patch.verticalSuggested != null) next.verticalSuggested = keepLast(patch.verticalSuggested);
  if (patch.aspectChosen != null) next.aspectChosen = keepLast(patch.aspectChosen);
  if (patch.aspectPrompt != null) next.aspectPrompt = patch.aspectPrompt;
  if (patch.backgroundMode != null) next.backgroundMode = patch.backgroundMode;
  if (patch.backgroundNoticeShown != null) next.backgroundNoticeShown = patch.backgroundNoticeShown;
  if (patch.theme != null) next.theme = ["dark", "light", "system"].includes(patch.theme) ? patch.theme : "dark";
  if (patch.lastSeenVersion != null) next.lastSeenVersion = patch.lastSeenVersion;
  if (patch.claudeProfile != null) next.claudeProfile = patch.claudeProfile || null;
  return next;
}

export function migrateWeb(p: Preferences, web: WebStorageValues, olderInstall: boolean): Preferences {
  if (p.webStorageMigrated) return p;
  const next = structuredClone(p);
  if (web.shortcuts != null) {
    try {
      const map = JSON.parse(web.shortcuts) as unknown;
      if (map && typeof map === "object" && !Array.isArray(map))
        for (const [id, v] of Object.entries(map as Record<string, unknown>)) {
          if (v === "") next.keymap.overrides[id] = null;
          else if (typeof v === "string" && [...v].length <= 12)
            next.keymap.overrides[id] = plain([...v].length === 1 ? v.toLowerCase() : v);
        }
    } catch {
      // Unreadable: defaults apply.
    }
  }
  if (web.crashReports === "on") next.crashReports = true;
  else if (web.crashReports === "off") next.crashReports = false;
  if ((web.shortcuts != null || olderInstall) && next.keymapNotice === "notNeeded") next.keymapNotice = "pending";
  next.webStorageMigrated = true;
  return next;
}
