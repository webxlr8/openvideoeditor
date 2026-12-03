// The interface theme (add-workspace-modes-and-background-access D11): Dark, Light or Same as system, from the
// `theme` preference. It applies at once, and "Same as system" follows the OS while the app runs (no restart).

export type ThemeChoice = "dark" | "light" | "system";

const QUERY = "(prefers-color-scheme: light)";
let choice: ThemeChoice = "dark";
let watching: MediaQueryList | null = null;
/** The matchMedia the watch was made with (tests replace it). */
let watchedWith: typeof window.matchMedia | null = null;

function systemIsLight(): boolean {
  return typeof window !== "undefined" && !!window.matchMedia?.(QUERY).matches;
}

/** The theme a choice shows now. */
export function resolveTheme(c: string): "dark" | "light" {
  if (c === "light") return "light";
  if (c === "system") return systemIsLight() ? "light" : "dark";
  return "dark";
}

function paint() {
  if (typeof document === "undefined") return;
  document.documentElement.dataset.theme = resolveTheme(choice);
}

const onSystemChange = () => {
  if (choice === "system") paint();
};

/** Applies the preference (called by the preferences store on every change). */
export function applyTheme(c: string): void {
  choice = c === "light" || c === "system" ? c : "dark";
  if (typeof window !== "undefined" && window.matchMedia && watchedWith !== window.matchMedia) {
    watching?.removeEventListener?.("change", onSystemChange);
    // eslint-disable-next-line @typescript-eslint/unbound-method -- kept to compare, never called
    watchedWith = window.matchMedia;
    watching = window.matchMedia(QUERY);
    watching.addEventListener?.("change", onSystemChange);
  }
  paint();
}
