// The localization runtime (add-preferences-i18n-and-keymaps D2, D4): ICU messages from `locales/<tag>.json`
// behind a typed `t()`. A string missing in the interface language falls back to English, never to its key.
// The interface language comes from the preferences store (`language`: a tag or "system").
//
// How to add strings and locales: docs/i18n.md.

import { useSyncExternalStore } from "react";
import { IntlMessageFormat } from "intl-messageformat";
import enJson from "../../../locales/en.json?raw";
import type { MessageKey } from "./keys.gen";

export type { MessageKey };
export type MessageArgs = Record<string, string | number | boolean | Date | null | undefined>;
type Messages = Partial<Record<string, string>>;

const EN: Messages = JSON.parse(enJson) as Messages;
const catalogs = new Map<string, Messages>([["en", EN]]);

/** Languages Settings → General offers (each reviewed by a fluent reader before it is listed). */
export const REVIEWED_LANGUAGES = ["en"];

/** The pseudo-locales (D6), for finding untranslated strings, clipping and right-to-left problems. Development builds
 * only: a release build never lists or loads them. */
export const PSEUDO_LANGUAGES = ["en-XA", "ar-XB"];

/** What Settings → General lists: the reviewed languages, plus the pseudo-locales in a development build. */
export function offeredLanguages(dev: boolean): string[] {
  return dev ? [...REVIEWED_LANGUAGES, ...PSEUDO_LANGUAGES] : [...REVIEWED_LANGUAGES];
}

// The app in development (`pnpm tauri dev`) offers them; tests (`vitest`, mode "test") see the list a person gets.
export const SHIPPED_LANGUAGES = offeredLanguages(import.meta.env.DEV && import.meta.env.MODE !== "test");

/** Applies `fn` to the message text of an ICU message, leaving its syntax alone: argument names, `plural` / `select`
 * keywords and options, `#`, and quoted literals stay as they are; the text inside each branch is changed too. */
export function mapMessageText(message: string, fn: (text: string) => string): string {
  let out = "";
  let text = "";
  // Brace depth: even depths (0, 2, …) hold message text, odd depths an argument and its options.
  let depth = 0;
  const flush = () => {
    if (text) out += fn(text);
    text = "";
  };
  for (let i = 0; i < message.length; i++) {
    const c = message[i];
    if (c === "'" && depth % 2 === 0 && /['{}#|]/.test(message[i + 1] ?? "")) {
      // ICU quoting: '' is an apostrophe; '{…}' is literal syntax. Kept as written. An apostrophe before anything
      // else ("can't") is plain text, as ICU reads it.
      const end = message[i + 1] === "'" ? i + 1 : message.indexOf("'", i + 1);
      const stop = end < 0 ? message.length - 1 : end;
      flush();
      out += message.slice(i, stop + 1);
      i = stop;
    } else if (c === "{") {
      if (depth % 2 === 0) flush();
      depth++;
      out += c;
    } else if (c === "}") {
      if (depth % 2 === 0) flush();
      depth = Math.max(0, depth - 1);
      out += c;
    } else if (depth % 2 === 0 && c !== "#") {
      text += c;
    } else {
      if (depth % 2 === 0) flush();
      out += c;
    }
  }
  flush();
  return out;
}

const ACCENTS: Record<string, string> = Object.fromEntries(
  [..."abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ"].map((c, i) => [
    c,
    [..."åƀçđéƒĝĥîĵķļɱñöþǫŕšţûṽŵẋýžÅƁÇĐÉƑĜĤÎĴĶĻṀÑÖÞǪŔŠŢÛṼŴẊÝŽ"][i],
  ]),
);

/** `en-XA`: every letter accented, about 35% longer, in brackets, so English left in the interface and text that
 * does not fit stand out. */
export function pseudoAccented(message: string): string {
  const body = mapMessageText(message, (text) => [...text].map((c) => ACCENTS[c] ?? c).join(""));
  const letters = message.replace(/\{[^}]*\}/g, "").length;
  const pad = "·".repeat(Math.max(1, Math.round(letters * 0.35)));
  return `[${body} ${pad}]`;
}

/** `ar-XB`: the English text shown right to left (each text run wrapped in a right-to-left override), with
 * placeholders left as they are, so mirrored layout can be checked without a translation. */
export function pseudoMirrored(message: string): string {
  return mapMessageText(message, (text) => (text.trim() ? `\u202e${text}\u202c` : text));
}

/** Whether a language is written right to left. */
export function isRightToLeft(tag: string): boolean {
  return ["ar", "he", "fa", "ur"].includes(tag.split("-")[0]);
}

if (import.meta.env.DEV) {
  const map = (f: (m: string) => string) =>
    Object.fromEntries(Object.entries(EN).map(([k, v]) => [k, f(v ?? "")])) as Messages;
  catalogs.set("en-XA", map(pseudoAccented));
  catalogs.set("ar-XB", map(pseudoMirrored));
}

let locale = "en";
const listeners = new Set<() => void>();

/** Adds or replaces a locale's messages (tests, and locales loaded later). */
export function registerLocale(tag: string, messages: Messages): void {
  catalogs.set(tag, messages);
  cache.clear();
}

/** The language a preference means: the tag itself when it is available, else the first available system language
 * (exact, then its base language), else English. */
export function resolveLanguage(
  pref: string,
  system: readonly string[] = typeof navigator !== "undefined" ? navigator.languages : [],
): string {
  const pick = (tag: string) => {
    if (catalogs.has(tag)) return tag;
    const base = tag.split("-")[0];
    return catalogs.has(base) ? base : null;
  };
  if (pref && pref !== "system") {
    const p = pick(pref);
    if (p) return p;
  }
  for (const tag of system) {
    const p = pick(tag);
    if (p) return p;
  }
  return "en";
}

/** The interface language now (a tag with a catalog). */
export function interfaceLanguage(): string {
  return locale;
}

/** Applies a language preference at once: every `useT()` component re-renders and `<html lang>` follows. */
export function setLanguage(pref: string): void {
  const next = resolveLanguage(pref);
  if (next === locale) return;
  locale = next;
  if (typeof document !== "undefined") {
    document.documentElement.lang = next;
    document.documentElement.dir = isRightToLeft(next) ? "rtl" : "ltr";
  }
  cache.clear();
  listeners.forEach((l) => l());
}

export function subscribeLanguage(cb: () => void): () => void {
  listeners.add(cb);
  return () => listeners.delete(cb);
}

const cache = new Map<string, IntlMessageFormat>();

/** A message in a given locale, with English as the fallback (formatted with English plural rules then). */
export function formatIn(tag: string, key: string, args?: MessageArgs): string {
  const own = catalogs.get(tag)?.[key];
  const [loc, source] = own !== undefined ? [tag, own] : ["en", EN[key]];
  if (source === undefined) return "";
  const id = `${loc}\u0000${key}`;
  let fmt = cache.get(id);
  if (!fmt) {
    fmt = new IntlMessageFormat(source, loc);
    cache.set(id, fmt);
  }
  const out = fmt.format(args);
  return Array.isArray(out) ? out.join("") : String(out);
}

/** A message in the interface language. Unknown keys fail the type check (`keys.gen.ts`). */
export function t(key: MessageKey, args?: MessageArgs): string {
  return formatIn(locale, key, args);
}

/** `t` for components: they re-render when the language changes. */
export function useT(): typeof t {
  useSyncExternalStore(subscribeLanguage, interfaceLanguage, interfaceLanguage);
  return t;
}

/** True when the interface language has its own text for a key (no English fallback). */
export function hasOwnMessage(key: string, tag: string = locale): boolean {
  return catalogs.get(tag)?.[key] !== undefined;
}

/** An error from the native side in the interface language (D4): the translation of `error.<code>` when the
 * language has one, else the native English message followed by the code. In English the native message is shown as
 * it is (it is more specific than the generic text). */
export function errorText(err: { code: string; message: string }, tag: string = locale): string {
  if (tag === "en") return err.message;
  const key = `error.${err.code}`;
  if (hasOwnMessage(key, tag)) return formatIn(tag, key);
  return `${err.message} (${err.code})`;
}
