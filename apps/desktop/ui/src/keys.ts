import type { TransportCommand } from "./bindings";
import { actionFor } from "./keymap/keymap";
import { currentChords } from "./keymap/live";

/** The modifier key's name on this computer (⌘ on a Mac, Ctrl elsewhere). */
export const MOD =
  typeof navigator !== "undefined" && /mac/i.test(navigator.platform)
    ? "⌘"
    : "Ctrl";

export type KeyAction =
  | { type: "transport"; command: TransportCommand }
  | { type: "toggleDiagnostics" }
  | { type: "undo" }
  | { type: "redo" }
  | { type: "delete" }
  | { type: "split" }
  | { type: "duplicate" }
  | { type: "copy" }
  | { type: "cut" }
  | { type: "paste" }
  | { type: "selectAll" }
  | { type: "zoomIn" }
  | { type: "zoomOut" }
  | { type: "zoomFit" }
  | { type: "help" }
  | { type: "escape" }
  | { type: "tool"; tool: Tool }
  | { type: "markIn" }
  | { type: "markOut" }
  | { type: "markClip" }
  | { type: "rippleTrimStart" }
  | { type: "rippleTrimEnd" }
  | { type: "rippleDelete" }
  | { type: "insert" }
  | { type: "overwrite" }
  | { type: "addMarker" }
  | { type: "angle"; n: number }
  | { type: "muteSelected" }
  | { type: "removeSilences" }
  | { type: "toggleSnapping" }
  | { type: "toggleKeyframeLanes" }
  | { type: "export" }
  | { type: "exportFrame" }
  | { type: "importMedia" }
  | { type: "toggleFullscreen" }
  | { type: "toggleChat" }
  | { type: "toggleLeftPanel" }
  | { type: "toggleTimeline" }
  | { type: "focusChat" }
  | { type: "searchProjects" }
  | { type: "openSettings" }
  | { type: "maximizePanel" }
  | { type: "layoutEdit" }
  | { type: "layoutAssistant" }
  | { type: "layoutReview" }
  | { type: "layoutVertical" };

/** Timeline tool modes: select (move and trim), blade (click to cut), trim (slip, slide and roll). */
export type Tool = "select" | "blade" | "trim";

/** Editing actions the editor handles itself (the app handles transport, undo/redo, panels, export and import). */
export const EDIT_ACTIONS = new Set([
  "delete",
  "split",
  "duplicate",
  "copy",
  "cut",
  "paste",
  "selectAll",
  "zoomIn",
  "zoomOut",
  "zoomFit",
  "help",
  "escape",
  "tool",
  "markIn",
  "markOut",
  "markClip",
  "rippleTrimStart",
  "rippleTrimEnd",
  "rippleDelete",
  "insert",
  "overwrite",
  "addMarker",
  "angle",
  "muteSelected",
  "removeSilences",
  "toggleSnapping",
  "toggleKeyframeLanes",
  "exportFrame",
]);

export interface KeyLike {
  key: string;
  code?: string;
  shiftKey: boolean;
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  target: EventTarget | null;
}

function isTextEntry(target: EventTarget | null): boolean {
  if (!target || typeof (target as HTMLElement).tagName !== "string")
    return false;
  const el = target as HTMLElement;
  return (
    el.tagName === "INPUT" ||
    el.tagName === "TEXTAREA" ||
    el.tagName === "SELECT" ||
    el.isContentEditable
  );
}

/** A key pressed inside a modal dialog belongs to it: the editor and the app behind it do not act on it (Delete on
 * a button of the Export dialog removed the selected clip, and the editor's Escape kept the dialog open). Popovers
 * and inline dialogs are not modal: the editor's keys keep working from them. */
function inDialog(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  return typeof el?.closest === "function" && el.closest('[aria-modal="true"]') !== null;
}

/** A key pressed in an open menu belongs to it too: Space chose nothing and played the timeline, the arrow keys moved
 * the playhead and Escape cleared the selection. */
function inMenu(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  return typeof el?.closest === "function" && el.closest('[role="menu"]') !== null;
}

const transport = (command: TransportCommand): KeyAction => ({ type: "transport", command });

/** What a keymap action (`keymap/registry.ts`) does. */
export function actionFromId(id: string): KeyAction | null {
  switch (id) {
    case "togglePlay":
      return transport({ kind: "togglePlay" });
    case "pause":
      return transport({ kind: "pause" });
    case "shuttleReverse":
      return transport({ kind: "shuttleReverse" });
    case "shuttleForward":
      return transport({ kind: "shuttleForward" });
    case "prevFrame":
      return transport({ kind: "step", frames: -1 });
    case "nextFrame":
      return transport({ kind: "step", frames: 1 });
    case "jumpStart":
      return transport({ kind: "goToStart" });
    case "jumpEnd":
      return transport({ kind: "goToEnd" });
    case "deleteSelected":
      return { type: "delete" };
    case "toolSelect":
      return { type: "tool", tool: "select" };
    case "toolBlade":
      return { type: "tool", tool: "blade" };
    case "toolTrim":
      return { type: "tool", tool: "trim" };
    case "split":
    case "duplicate":
    case "copy":
    case "cut":
    case "paste":
    case "selectAll":
    case "undo":
    case "redo":
    case "zoomIn":
    case "zoomOut":
    case "zoomFit":
    case "help":
    case "markIn":
    case "markOut":
    case "markClip":
    case "rippleTrimStart":
    case "rippleTrimEnd":
    case "insert":
    case "overwrite":
    case "addMarker":
    case "muteSelected":
    case "removeSilences":
    case "toggleSnapping":
    case "toggleKeyframeLanes":
    case "export":
    case "exportFrame":
    case "importMedia":
    case "toggleFullscreen":
    case "toggleChat":
    case "toggleLeftPanel":
    case "toggleTimeline":
    case "focusChat":
    case "searchProjects":
    case "openSettings":
    case "maximizePanel":
    case "layoutEdit":
    case "layoutAssistant":
    case "layoutReview":
    case "layoutVertical":
      // One object per id: TypeScript does not spread a union this long over the discriminant itself.
      return { type: id } as KeyAction;
    default:
      return null;
  }
}

/** Maps a key press to an action: the keymap first (Settings → Shortcuts), then the fixed keys (Delete, Shift+arrows,
 * Home/End, Esc, 1–9 angles, Ctrl+Y redo). */
export function keyToAction(e: KeyLike): KeyAction | null {
  const mod = e.metaKey || e.ctrlKey;
  // Playback diagnostics, even while typing.
  if (mod && e.shiftKey && !e.altKey && (e.key.toLowerCase() === "d" || e.code === "KeyD"))
    return { type: "toggleDiagnostics" };
  if (isTextEntry(e.target) || inDialog(e.target) || inMenu(e.target)) return null;
  const id = actionFor(e, currentChords());
  if (id) return actionFromId(id);
  return fixedKeyToAction(e);
}

function fixedKeyToAction(e: KeyLike): KeyAction | null {
  const mod = e.metaKey || e.ctrlKey;
  if (mod && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "y") return { type: "redo" };
  if (mod || e.altKey) return null;
  switch (e.key) {
    case "ArrowLeft":
      return e.shiftKey ? transport({ kind: "step", frames: -10 }) : null;
    case "ArrowRight":
      return e.shiftKey ? transport({ kind: "step", frames: 10 }) : null;
    case "Home":
      return transport({ kind: "goToStart" });
    case "End":
      return transport({ kind: "goToEnd" });
    case "Delete":
    case "Backspace":
      // Shift+Delete closes the space too (ripple delete).
      return e.shiftKey ? { type: "rippleDelete" } : e.key === "Delete" ? { type: "delete" } : null;
    case "Escape":
      return { type: "escape" };
    default:
      // 1–9 switch a multicam program to that angle at the playhead.
      if (/^[1-9]$/.test(e.key)) return { type: "angle", n: Number(e.key) };
      return null;
  }
}
