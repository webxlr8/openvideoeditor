// Presets, reserved chords, matching, rebinding and keymap files (add-preferences-i18n-and-keymaps D8, D9).
// Pure functions: the live keymap (the person's preferences) is in `./live.ts`.

import { ACTIONS, ACTION_IDS, actionDef, type Chord } from "./registry";

export type { Chord };
export type Platform = "mac" | "windows";

/** This computer's platform (Windows rules for anything that is not a Mac). */
export const PLATFORM: Platform =
  typeof navigator !== "undefined" && /mac/i.test(navigator.platform) ? "mac" : "windows";

/** The stored keymap: a preset and the person's own rebinds (`null`: the action has no chord). */
export interface KeymapPrefs {
  preset: string;
  overrides: Partial<Record<string, Chord | null>>;
}

export const DEFAULT_KEYMAP: KeymapPrefs = { preset: "default", overrides: {} };

const c = (key: string, flags: Omit<Chord, "key"> = {}): Chord => ({ key, ...flags });

export interface Preset {
  id: string;
  /** Key of the preset's name in `locales/en.json`. */
  label: string;
  /** Only the overrides docs/spec/presets.md lists; every other action keeps its Default chord. */
  overrides: Record<string, Chord>;
}

export const PRESETS: Preset[] = [
  { id: "default", label: "keymap.preset.default", overrides: {} },
  {
    id: "premiere",
    label: "keymap.preset.premiere",
    overrides: {
      jumpStart: c("Home"),
      jumpEnd: c("End"),
      split: c("k", { mod: true }),
      export: c("m", { mod: true }),
      toggleFullscreen: c("`"),
      toggleKeyframeLanes: c("+", { shift: true }),
    },
  },
  {
    id: "resolve",
    label: "keymap.preset.resolve",
    overrides: { split: c("\\", { mod: true }), toggleSnapping: c("n"), toggleFullscreen: c("p") },
  },
  {
    id: "finalcut",
    label: "keymap.preset.finalcut",
    overrides: {
      split: c("b", { mod: true }),
      toggleSnapping: c("n"),
      toggleFullscreen: c("f", { mod: true, shift: true }),
    },
  },
  {
    id: "capcut",
    label: "keymap.preset.capcut",
    overrides: { split: c("b", { mod: true }), muteSelected: c("m", { shift: true }), toggleSnapping: c("n") },
  },
];

export function presetOf(id: string): Preset {
  return PRESETS.find((p) => p.id === id) ?? PRESETS[0];
}

/** "Keep my old keys": the keys this app used before the Default preset followed the reference spec. */
export const OLD_KEYS: Record<string, Chord> = {
  split: c("s"),
  toolBlade: c("b"),
  addMarker: c("m"),
  duplicate: c("d"),
  toggleSnapping: c("n"),
  muteSelected: c("m", { shift: true }),
};

/** Chords the operating system keeps for itself. */
const OS_RESERVED: Record<Platform, Chord[]> = {
  mac: [
    c("h", { mod: true }), // Hide
    c("h", { mod: true, alt: true }), // Hide others
    c("m", { mod: true }), // Minimise
    c("q", { mod: true }), // Quit
    c("Tab", { mod: true }), // App switcher
    c(" ", { mod: true }), // Spotlight
    c("`", { mod: true }), // Next window
    c("Escape", { mod: true, alt: true }), // Force quit
  ],
  windows: [
    c("Delete", { mod: true, alt: true }),
    c("F4", { alt: true }),
    c("Tab", { alt: true }),
    c("Escape", { mod: true }),
    c("Escape", { alt: true }),
    c(" ", { alt: true }), // Window menu
  ],
};

/** Chords the app keeps (closing dialogs, focus, playback diagnostics). */
const APP_RESERVED: Chord[] = [c("Escape"), c("Tab"), c("Enter"), c("d", { mod: true, shift: true })];

export const isLetter = (key: string) => /^[a-z]$/.test(key);
/** A printed symbol or digit: Shift is part of the character itself, so it is not compared. */
const isSymbol = (key: string) => key.length === 1 && !isLetter(key.toLowerCase());

/** The same chord (letters without case; Shift ignored for symbols). */
export function sameChord(a: Chord, b: Chord): boolean {
  const ka = a.key.length === 1 ? a.key.toLowerCase() : a.key;
  const kb = b.key.length === 1 ? b.key.toLowerCase() : b.key;
  return (
    ka === kb &&
    !!a.mod === !!b.mod &&
    !!a.alt === !!b.alt &&
    (isSymbol(ka) || !!a.shift === !!b.shift)
  );
}

/** Why a chord cannot be bound: a `locales/en.json` key, or null when it can. */
export function reservedReason(chord: Chord, platform: Platform = PLATFORM): string | null {
  if (OS_RESERVED[platform].some((r) => sameChord(r, chord))) return "keymap.reserved.os";
  if (APP_RESERVED.some((r) => sameChord(r, chord))) return "keymap.reserved.app";
  if (["Shift", "Control", "Alt", "Meta", "OS"].includes(chord.key)) return "keymap.reserved.modifier";
  return null;
}

/** A preset's chords on this platform: Default, then the preset's overrides that the OS allows. */
export function presetChords(presetId: string, platform: Platform = PLATFORM): Map<string, Chord> {
  const out = new Map<string, Chord>(ACTIONS.map((a) => [a.id, a.chord]));
  for (const [id, chord] of Object.entries(presetOf(presetId).overrides))
    if (!reservedReason(chord, platform)) out.set(id, chord);
  return out;
}

/** The chord of every action now (`null`: none). */
export function effectiveChords(prefs: KeymapPrefs, platform: Platform = PLATFORM): Map<string, Chord | null> {
  const out = new Map<string, Chord | null>(presetChords(prefs.preset, platform));
  for (const [id, chord] of Object.entries(prefs.overrides)) {
    if (!ACTION_IDS.has(id) || chord === undefined) continue;
    out.set(id, chord && !reservedReason(chord, platform) ? normalise(chord) : null);
  }
  return out;
}

/** A chord as stored: lower-case letters with their physical key, no false flags. */
export function normalise(chord: Chord): Chord {
  const key = chord.key.length === 1 ? chord.key.toLowerCase() : chord.key;
  const out: Chord = { key };
  if (isLetter(key)) out.code = `Key${key.toUpperCase()}`;
  if (chord.mod) out.mod = true;
  if (chord.shift) out.shift = true;
  if (chord.alt) out.alt = true;
  return out;
}

export interface KeyEventLike {
  key: string;
  code?: string;
  shiftKey: boolean;
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
}

/** Does a key press fire a chord? Letters match the typed letter on Latin layouts and the physical key (`code`)
 * on others (Cyrillic, Greek) and when Option/Alt changed the character (macOS Option+M types µ). */
export function matches(e: KeyEventLike, chord: Chord): boolean {
  let mod = e.metaKey || e.ctrlKey;
  let alt = e.altKey;
  const typed = e.key.length === 1 ? e.key.toLowerCase() : e.key;
  const key = chord.key.length === 1 ? chord.key.toLowerCase() : chord.key;
  // AltGr on Windows reports Ctrl+Alt: a symbol typed with it is a plain key (\ on a German layout).
  if (e.ctrlKey && e.altKey && !e.metaKey && isSymbol(typed) && isSymbol(key)) {
    mod = false;
    alt = false;
  }
  if (mod !== !!chord.mod || alt !== !!chord.alt) return false;
  if (isLetter(key)) {
    if (e.shiftKey !== !!chord.shift) return false;
    if (typed === key) return true;
    const code = chord.code ?? `Key${key.toUpperCase()}`;
    return !/^[a-z]$/.test(typed) && e.code === code;
  }
  if (!isSymbol(key) && e.shiftKey !== !!chord.shift) return false;
  return typed === key;
}

/** The action a key press runs, or null. Exact chords win over Default aliases (`+` for zoom in). */
export function actionFor(e: KeyEventLike, chords: Map<string, Chord | null>): string | null {
  for (const [id, chord] of chords) if (chord && matches(e, chord)) return id;
  for (const a of ACTIONS) {
    if (!a.aliases) continue;
    const now = chords.get(a.id);
    if (!now || !sameChord(now, a.chord)) continue;
    if (a.aliases.some((al) => matches(e, al))) return a.id;
  }
  return null;
}

/** A chord from a key press in the rebind field; null for a lone modifier. */
export function chordFromEvent(e: KeyEventLike): Chord | null {
  if (["Shift", "Control", "Alt", "Meta", "OS", "AltGraph"].includes(e.key)) return null;
  let key = e.key.length === 1 ? e.key.toLowerCase() : e.key;
  // A non-Latin letter or an Option-changed character: store the physical letter key.
  if (e.code && /^Key[A-Z]$/.test(e.code) && !/^[a-z]$/.test(key) && (e.altKey || key.length === 1))
    key = e.code.slice(3).toLowerCase();
  return normalise({ key, mod: e.metaKey || e.ctrlKey, shift: e.shiftKey, alt: e.altKey });
}

const MAC_KEYS: Record<string, string> = {
  " ": "Space",
  ArrowLeft: "←",
  ArrowRight: "→",
  ArrowUp: "↑",
  ArrowDown: "↓",
  Backspace: "⌫",
  Delete: "⌦",
  Enter: "↩",
  Escape: "Esc",
};
const WIN_KEYS: Record<string, string> = {
  " ": "Space",
  ArrowLeft: "←",
  ArrowRight: "→",
  ArrowUp: "↑",
  ArrowDown: "↓",
  Escape: "Esc",
};

/** How a chord reads: `⌘⇧E` on a Mac, `Ctrl+Shift+E` on Windows; `—` for none. */
export function chordLabel(chord: Chord | null | undefined, platform: Platform = PLATFORM): string {
  if (!chord) return "—";
  const k = chord.key.length === 1 ? chord.key.toUpperCase() : chord.key;
  if (platform === "mac") {
    const name = MAC_KEYS[chord.key] ?? k;
    return `${chord.alt ? "⌥" : ""}${chord.shift && !isSymbol(chord.key) ? "⇧" : ""}${chord.mod ? "⌘" : ""}${name}`;
  }
  const parts: string[] = [];
  if (chord.mod) parts.push("Ctrl");
  if (chord.shift && !isSymbol(chord.key)) parts.push("Shift");
  if (chord.alt) parts.push("Alt");
  parts.push(WIN_KEYS[chord.key] ?? k);
  return parts.join("+");
}

/** The accelerator string of the native menu (Tauri syntax): `CmdOrCtrl+Shift+E`; null for a chord without Command
 * or Ctrl, which a menu would take from text fields. */
export function accelerator(chord: Chord | null | undefined): string | null {
  if (!chord || !chord.mod) return null;
  const named: Record<string, string> = {
    " ": "Space",
    ArrowLeft: "Left",
    ArrowRight: "Right",
    ArrowUp: "Up",
    ArrowDown: "Down",
    "\\": "Backslash",
    "/": "Slash",
    "[": "BracketLeft",
    "]": "BracketRight",
    "`": "Backquote",
    "=": "Equal",
    "-": "Minus",
    ",": "Comma",
    ".": "Period",
  };
  const key = named[chord.key] ?? (chord.key.length === 1 ? chord.key.toUpperCase() : chord.key);
  return ["CmdOrCtrl", chord.shift ? "Shift" : "", chord.alt ? "Alt" : "", key].filter(Boolean).join("+");
}

export type RebindResult =
  | { kind: "ok"; prefs: KeymapPrefs }
  | { kind: "conflict"; other: string }
  | { kind: "reserved"; reason: string };

/** Binds `chord` to an action. A chord another action uses is a conflict unless `swap`: then the other action takes
 * this action's chord. Reserved chords are refused. */
export function rebind(
  prefs: KeymapPrefs,
  id: string,
  chord: Chord,
  opts: { swap?: boolean; platform?: Platform } = {},
): RebindResult {
  const platform = opts.platform ?? PLATFORM;
  const reason = reservedReason(chord, platform);
  if (reason) return { kind: "reserved", reason };
  const chords = effectiveChords(prefs, platform);
  const next = normalise(chord);
  const other = [...chords].find(([o, ch]) => o !== id && ch && sameChord(ch, next))?.[0];
  const overrides = { ...prefs.overrides };
  if (other) {
    if (!opts.swap) return { kind: "conflict", other };
    overrides[other] = chords.get(id) ?? null;
  }
  overrides[id] = next;
  return { kind: "ok", prefs: { ...prefs, overrides: tidy(overrides, prefs.preset, platform) } };
}

/** Drops overrides that equal the preset's chord, so "Reset" shows only for real rebinds. */
function tidy(
  overrides: KeymapPrefs["overrides"],
  preset: string,
  platform: Platform,
): KeymapPrefs["overrides"] {
  const base = presetChords(preset, platform);
  const out: KeymapPrefs["overrides"] = {};
  for (const [id, ch] of Object.entries(overrides)) {
    if (ch === undefined) continue;
    const b = base.get(id);
    if (ch && b && sameChord(ch, b)) continue;
    out[id] = ch;
  }
  return out;
}

/** The action back on its preset chord. */
export function resetAction(prefs: KeymapPrefs, id: string): KeymapPrefs {
  const overrides = { ...prefs.overrides };
  delete overrides[id];
  return { ...prefs, overrides };
}

/** Another preset. The person's own rebinds stay unless `reset` ("Reset to preset"). */
export function choosePreset(prefs: KeymapPrefs, preset: string, reset = false): KeymapPrefs {
  const id = presetOf(preset).id;
  return { preset: id, overrides: reset ? {} : { ...prefs.overrides } };
}

/** "Keep my old keys": the old chords as the person's own rebinds. */
export function keepOldKeys(prefs: KeymapPrefs, platform: Platform = PLATFORM): KeymapPrefs {
  return {
    ...prefs,
    overrides: tidy({ ...prefs.overrides, ...Object.fromEntries(Object.entries(OLD_KEYS).map(([k, v]) => [k, normalise(v)])) }, prefs.preset, platform),
  };
}

export const KEYMAP_FORMAT = "openvideoeditor-keymap";
export const KEYMAP_VERSION = 1;

/** A keymap file: the preset and the person's rebinds. `mod` means Command on macOS and Ctrl on Windows. */
export function exportKeymap(prefs: KeymapPrefs): string {
  return `${JSON.stringify(
    { format: KEYMAP_FORMAT, version: KEYMAP_VERSION, preset: prefs.preset, bindings: prefs.overrides },
    null,
    2,
  )}\n`;
}

export type ImportResult =
  | { kind: "ok"; prefs: KeymapPrefs; unknown: string[]; refused: string[] }
  | { kind: "error"; reason: "notKeymap" | "version" };

function isChord(v: unknown): v is Chord {
  if (!v || typeof v !== "object") return false;
  const o = v as Record<string, unknown>;
  return (
    typeof o.key === "string" &&
    o.key.length > 0 &&
    o.key.length <= 20 &&
    ["mod", "shift", "alt"].every((f) => o[f] === undefined || typeof o[f] === "boolean")
  );
}

/** Reads a keymap file. Unknown action ids and reserved or malformed chords are reported and not applied; a file
 * that is not a keymap, or from an unknown version, changes nothing. */
export function importKeymap(text: string, platform: Platform = PLATFORM): ImportResult {
  let data: unknown;
  try {
    data = JSON.parse(text);
  } catch {
    return { kind: "error", reason: "notKeymap" };
  }
  if (!data || typeof data !== "object") return { kind: "error", reason: "notKeymap" };
  const o = data as Record<string, unknown>;
  if (o.format !== KEYMAP_FORMAT || !o.bindings || typeof o.bindings !== "object")
    return { kind: "error", reason: "notKeymap" };
  if (o.version !== KEYMAP_VERSION) return { kind: "error", reason: "version" };
  const unknown: string[] = [];
  const refused: string[] = [];
  const overrides: KeymapPrefs["overrides"] = {};
  for (const [id, v] of Object.entries(o.bindings as Record<string, unknown>)) {
    if (!actionDef(id)) unknown.push(id);
    else if (v === null) overrides[id] = null;
    else if (!isChord(v) || reservedReason(v, platform)) refused.push(id);
    else overrides[id] = normalise(v);
  }
  const preset = typeof o.preset === "string" ? presetOf(o.preset).id : "default";
  return { kind: "ok", prefs: { preset, overrides }, unknown, refused };
}
