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
export const SHIPPED_LANGUAGES = ["en"];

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
  if (typeof document !== "undefined") document.documentElement.lang = next;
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
