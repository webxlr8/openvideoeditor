// Keyboard shortcuts overlay (press ? in the editor). Every chord comes from the keymap in use (Settings →
// Shortcuts), so a rebind shows here at once (add-preferences-i18n-and-keymaps 6.4).

import { type MessageKey, t } from "./i18n";
import { chordLabel, sameChord } from "./keymap/keymap";
import { currentChords, useKeymap } from "./keymap/live";
import { actionDef } from "./keymap/registry";

/** A bound action's chord as it reads now (zoom keys read best as + and − while they keep their defaults). */
const k = (id: string) => {
  const chord = currentChords().get(id) ?? null;
  const def = actionDef(id)?.chord;
  if (chord && def && sameChord(chord, def)) {
    if (id === "zoomIn") return "+";
    if (id === "zoomOut") return "−";
  }
  return chordLabel(chord);
};

/** One row per action: its chord now and its label. */
const row = (id: string): [string, string] => [k(id), t((actionDef(id)?.label ?? "action.help") as MessageKey)];
const pair = (ids: string[], what: string): [string, string] => [ids.map(k).join(" / "), what];

export function shortcutGroups(): { group: string; keys: [string, string][] }[] {
  return [
    {
      group: t("keymap.category.playback"),
      keys: [
        row("togglePlay"),
        pair(["shuttleReverse", "pause", "shuttleForward"], "Reverse, pause, forward (repeat for 2×)"),
        pair(["prevFrame", "nextFrame"], "Previous / next frame (Shift: 10 frames)"),
        pair(["jumpStart", "jumpEnd"], "Go to start / end (also Home / End)"),
        row("toggleFullscreen"),
      ],
    },
    {
      group: "Editing",
      keys: [
        [k("split"), "Split the selected clip at the playhead"],
        [k("duplicate"), "Duplicate selection"],
        [k("deleteSelected"), "Delete selection (linked items too)"],
        ["⇧ Delete", "Ripple delete: the selection, or the marked range"],
        pair(["rippleTrimStart", "rippleTrimEnd"], "Ripple trim the start / end to the playhead"),
        pair(["insert", "overwrite"], "Insert / overwrite with the source clip at the playhead"),
        pair(["markIn", "markOut", "markClip"], "Mark in / out / the selected clip"),
        row("addMarker"),
        row("muteSelected"),
        row("removeSilences"),
        ["1 – 9", "Multicam: switch the program to that angle at the playhead"],
        pair(["copy", "cut", "paste"], "Copy / cut / paste at the playhead"),
        [k("selectAll"), "Select all on the track"],
        pair(["undo", "redo"], "Undo / redo"),
        ["Shift-click", "Add to selection"],
        ["Esc", "Clear selection"],
      ],
    },
    {
      group: t("keymap.category.timeline"),
      keys: [
        pair(["zoomIn", "zoomOut"], "Zoom in / out"),
        row("zoomFit"),
        row("toggleSnapping"),
        row("toggleKeyframeLanes"),
        pair(["toolSelect", "toolBlade", "toolTrim"], "Select, blade and trim tools"),
        ["Drag an edge", "Trim (the start edge moves the in-point; Alt: this side only)"],
        ["Trim tool", "Drag a clip to slip, Alt-drag to slide, drag an edit point to roll"],
        ["Right-click", "Clip and lane actions"],
      ],
    },
    {
      group: "App",
      keys: [
        [k("help"), "Show this list"],
        row("export"),
        row("importMedia"),
        pair(["toggleLeftPanel", "toggleTimeline", "toggleChat"], "Show / hide the left panel, timeline, chat"),
        row("focusChat"),
        [chordLabel({ key: "d", mod: true, shift: true }), "Playback diagnostics"],
      ],
    },
    {
      group: "Assistant",
      keys: [
        ["@", "Mention a media file, a clip or the marked range: the assistant gets its exact timeline lines and can edit it at once"],
        ["/", "At the start of a message: pick a skill for the assistant to follow, or a template"],
        ["↑ / ↓, Enter", "Move in the @ or / list, pick (Esc closes it)"],
      ],
    },
  ];
}

export function Shortcuts({ onClose }: { onClose: () => void }) {
  // Re-render when the keymap changes while the list is open.
  useKeymap();
  return (
    <div className="modal-backdrop" onMouseDown={onClose} data-testid="shortcuts-overlay">
      <div className="modal shortcuts" role="dialog" aria-label="Keyboard shortcuts" onMouseDown={(e) => e.stopPropagation()}>
        <header>
          <h3>{t("menu.help.shortcuts")}</h3>
          <button className="icon-btn" onClick={onClose} aria-label="Close">
            ×
          </button>
        </header>
        <div className="shortcut-groups">
          {shortcutGroups().map((g) => (
            <section key={g.group}>
              <h4>{g.group}</h4>
              {g.keys.map(([key, what]) => (
                <div className="shortcut-row" key={what}>
                  <kbd>{key}</kbd>
                  <span>{what}</span>
                </div>
              ))}
            </section>
          ))}
        </div>
      </div>
    </div>
  );
}
