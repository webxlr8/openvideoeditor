// The keymap registry (add-preferences-i18n-and-keymaps D8): every rebindable action with its category, label key
// and Default chord. The 27 reference actions (docs/spec/presets.md, Keyboard shortcuts) come first; the editor's
// own actions (J/K/L shuttle, tools, marks, ripple trims, insert/overwrite, markers, zoom) follow.
//
// `docs/keymaps.md` lists the same actions; `keymap.test.ts` fails when the two differ.

/** A key chord. `mod` is Command on macOS and Ctrl on Windows. Same shape as the native `Chord`. */
export interface Chord {
  /** `KeyboardEvent.key` on a Latin layout, lower case for letters (`"b"`, `" "`, `"ArrowLeft"`, `"\\"`). */
  key: string;
  /** `KeyboardEvent.code` of a letter key (`"KeyB"`), matched when the layout does not type Latin letters. */
  code?: string | null;
  mod?: boolean;
  shift?: boolean;
  alt?: boolean;
}

export type ActionCategory = "playback" | "timeline" | "general" | "tools";

export interface ActionDef {
  id: string;
  category: ActionCategory;
  /** Key of the action's label in `locales/en.json`. */
  label: string;
  /** The Default preset's chord. */
  chord: Chord;
  /** Other keys that also run it under Default and are not shown (`+` for zoom in on most layouts). */
  aliases?: Chord[];
  /** One of the 27 actions of the reference spec. */
  reference?: boolean;
}

const c = (key: string, flags: Omit<Chord, "key"> = {}): Chord => ({ key, ...flags });

/** Every action, Default chords included. Order is the order of Settings → Shortcuts. */
export const ACTIONS: ActionDef[] = [
  // The 27 reference actions.
  { id: "togglePlay", category: "playback", label: "action.togglePlay", chord: c(" "), reference: true },
  { id: "prevFrame", category: "playback", label: "action.prevFrame", chord: c("ArrowLeft"), reference: true },
  { id: "nextFrame", category: "playback", label: "action.nextFrame", chord: c("ArrowRight"), reference: true },
  { id: "jumpStart", category: "playback", label: "action.jumpStart", chord: c("ArrowLeft", { mod: true }), reference: true },
  { id: "jumpEnd", category: "playback", label: "action.jumpEnd", chord: c("ArrowRight", { mod: true }), reference: true },
  { id: "split", category: "timeline", label: "action.split", chord: c("b"), reference: true },
  { id: "deleteSelected", category: "timeline", label: "action.deleteSelected", chord: c("Backspace"), reference: true },
  { id: "duplicate", category: "timeline", label: "action.duplicate", chord: c("d", { mod: true }), reference: true },
  { id: "copy", category: "timeline", label: "action.copy", chord: c("c", { mod: true }), reference: true },
  { id: "cut", category: "timeline", label: "action.cut", chord: c("x", { mod: true }), reference: true },
  { id: "paste", category: "timeline", label: "action.paste", chord: c("v", { mod: true }), reference: true },
  { id: "muteSelected", category: "timeline", label: "action.muteSelected", chord: c("m"), reference: true },
  { id: "removeSilences", category: "timeline", label: "action.removeSilences", chord: c("s", { shift: true }), reference: true },
  { id: "undo", category: "timeline", label: "action.undo", chord: c("z", { mod: true }), reference: true },
  { id: "redo", category: "timeline", label: "action.redo", chord: c("z", { mod: true, shift: true }), reference: true },
  { id: "selectAll", category: "timeline", label: "action.selectAll", chord: c("a", { mod: true }), reference: true },
  { id: "toggleSnapping", category: "timeline", label: "action.toggleSnapping", chord: c("s"), reference: true },
  { id: "toggleKeyframeLanes", category: "timeline", label: "action.toggleKeyframeLanes", chord: c("u"), reference: true },
  { id: "export", category: "general", label: "action.export", chord: c("e", { mod: true }), reference: true },
  { id: "exportFrame", category: "general", label: "action.exportFrame", chord: c("e", { mod: true, shift: true }), reference: true },
  { id: "importMedia", category: "general", label: "action.importMedia", chord: c("i", { mod: true }), reference: true },
  { id: "toggleFullscreen", category: "playback", label: "action.toggleFullscreen", chord: c("f"), reference: true },
  { id: "toggleChat", category: "general", label: "action.toggleChat", chord: c("]"), reference: true },
  { id: "toggleLeftPanel", category: "general", label: "action.toggleLeftPanel", chord: c("["), reference: true },
  { id: "toggleTimeline", category: "general", label: "action.toggleTimeline", chord: c("\\"), reference: true },
  { id: "focusChat", category: "general", label: "action.focusChat", chord: c("/"), reference: true },
  { id: "searchProjects", category: "general", label: "action.searchProjects", chord: c("f", { mod: true }), reference: true },
  // The editor's own actions.
  { id: "pause", category: "playback", label: "action.pause", chord: c("k") },
  { id: "shuttleReverse", category: "playback", label: "action.shuttleReverse", chord: c("j") },
  { id: "shuttleForward", category: "playback", label: "action.shuttleForward", chord: c("l") },
  { id: "markIn", category: "timeline", label: "action.markIn", chord: c("i") },
  { id: "markOut", category: "timeline", label: "action.markOut", chord: c("o") },
  { id: "markClip", category: "timeline", label: "action.markClip", chord: c("x") },
  { id: "rippleTrimStart", category: "timeline", label: "action.rippleTrimStart", chord: c("q") },
  { id: "rippleTrimEnd", category: "timeline", label: "action.rippleTrimEnd", chord: c("w") },
  { id: "insert", category: "timeline", label: "action.insert", chord: c(",") },
  { id: "overwrite", category: "timeline", label: "action.overwrite", chord: c(".") },
  { id: "addMarker", category: "timeline", label: "action.addMarker", chord: c("m", { alt: true }) },
  { id: "zoomIn", category: "timeline", label: "action.zoomIn", chord: c("="), aliases: [c("+")] },
  { id: "zoomOut", category: "timeline", label: "action.zoomOut", chord: c("-"), aliases: [c("_")] },
  { id: "zoomFit", category: "timeline", label: "action.zoomFit", chord: c("0", { mod: true }) },
  { id: "toolSelect", category: "tools", label: "action.toolSelect", chord: c("v") },
  { id: "toolBlade", category: "tools", label: "action.toolBlade", chord: c("c") },
  { id: "toolTrim", category: "tools", label: "action.toolTrim", chord: c("t") },
  { id: "help", category: "general", label: "action.help", chord: c("?") },
  // Workspace layouts (add-workspace-modes-and-background-access D1).
  { id: "maximizePanel", category: "general", label: "action.maximizePanel", chord: c("`") },
  { id: "layoutEdit", category: "general", label: "action.layoutEdit", chord: c("1", { mod: true }) },
  { id: "layoutAssistant", category: "general", label: "action.layoutAssistant", chord: c("2", { mod: true }) },
  { id: "layoutReview", category: "general", label: "action.layoutReview", chord: c("3", { mod: true }) },
  { id: "layoutVertical", category: "general", label: "action.layoutVertical", chord: c("4", { mod: true }) },
];

export const ACTION_IDS = new Set(ACTIONS.map((a) => a.id));

export function actionDef(id: string): ActionDef | undefined {
  return ACTIONS.find((a) => a.id === id);
}
