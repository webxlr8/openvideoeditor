// Types for scripts/i18n-check.mjs (its fixture tests are TypeScript).
export interface Problem {
  kind: "missing" | "unused" | "placeholder" | "plural" | "agent" | "duplicate";
  key?: string;
  locale?: string;
  path?: string;
  message: string;
}
export interface SourceFile {
  path: string;
  text: string;
}
export const KEEP: Record<string, string>;
export const AGENT_PATHS: string[];
export function argumentNames(message: string): string[];
export function hasPluralOrSelect(message: string): boolean;
export function withoutTests(text: string): string;
export function duplicateKeys(text: string): string[];
export function check(input: {
  locales: Record<string, Record<string, string>>;
  ui: SourceFile[];
  native: SourceFile[];
  agent: SourceFile[];
}): Problem[];
