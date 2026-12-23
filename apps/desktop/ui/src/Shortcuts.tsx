// Keyboard shortcuts overlay (press ? in the editor). Every chord comes from the keymap in use (Settings →
// Shortcuts), so a rebind shows here at once (add-preferences-i18n-and-keymaps 6.4).

import { type MessageKey, t, useT } from "./i18n";
import { actionFor, chordLabel, sameChord } from "./keymap/keymap";
import { currentChords, useKeymap } from "./keymap/live";
import { actionDef } from "./keymap/registry";
import { useModalKeys } from "./useModalKeys";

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
const pair = (ids: string[], what: MessageKey): [string, string] => [ids.map(k).join(" / "), t(what)];

export function shortcutGroups(): { group: string; keys: [string, string][] }[] {
  return [
    {
      group: t("keymap.category.playback"),
      keys: [
        row("togglePlay"),
        pair(["shuttleReverse", "pause", "shuttleForward"], "shortcuts.shuttle"),
        pair(["prevFrame", "nextFrame"], "shortcuts.frames"),
        pair(["jumpStart", "jumpEnd"], "shortcuts.jump"),
        row("toggleFullscreen"),
      ],
    },
    {
      group: t("shortcuts.group.editing"),
      keys: [
        [k("split"), t("shortcuts.split")],
        [k("duplicate"), t("shortcuts.duplicate")],
        [k("deleteSelected"), t("shortcuts.delete")],
        [t("shortcuts.rippleDeleteKey"), t("shortcuts.rippleDelete")],
        pair(["rippleTrimStart", "rippleTrimEnd"], "shortcuts.rippleTrim"),
        pair(["insert", "overwrite"], "shortcuts.insert"),
        pair(["markIn", "markOut", "markClip"], "shortcuts.mark"),
        row("addMarker"),
        row("muteSelected"),
        row("removeSilences"),
        ["1 – 9", t("shortcuts.multicam")],
        pair(["copy", "cut", "paste"], "shortcuts.clipboard"),
        [k("selectAll"), t("shortcuts.selectAll")],
        pair(["undo", "redo"], "shortcuts.undo"),
        [t("shortcuts.shiftClickKey"), t("shortcuts.shiftClick")],
        [t("shortcuts.escKey"), t("shortcuts.clearSelection")],
      ],
    },
    {
      group: t("keymap.category.timeline"),
      keys: [
        pair(["zoomIn", "zoomOut"], "shortcuts.zoom"),
        row("zoomFit"),
        row("toggleSnapping"),
        row("toggleKeyframeLanes"),
        pair(["toolSelect", "toolBlade", "toolTrim"], "shortcuts.tools"),
        [t("shortcuts.dragEdgeKey"), t("shortcuts.dragEdge")],
        [t("shortcuts.trimToolKey"), t("shortcuts.trimTool")],
        [t("shortcuts.rightClickKey"), t("shortcuts.rightClick")],
      ],
    },
    {
      group: t("shortcuts.group.app"),
      keys: [
        [k("help"), t("shortcuts.help")],
        row("export"),
        row("importMedia"),
        pair(["toggleLeftPanel", "toggleTimeline", "toggleChat"], "shortcuts.panels"),
        row("maximizePanel"),
        pair(["layoutEdit", "layoutAssistant", "layoutReview", "layoutVertical"], "shortcuts.layouts"),
        row("focusChat"),
        [chordLabel({ key: "d", mod: true, shift: true }), t("shortcuts.diagnostics")],
      ],
    },
    {
      group: t("shortcuts.group.assistant"),
      keys: [
        ["@", t("shortcuts.mention")],
        ["/", t("shortcuts.slash")],
        [t("shortcuts.listKeys"), t("shortcuts.list")],
      ],
    },
  ];
}

export function Shortcuts({ onClose }: { onClose: () => void }) {
  // Re-render when the keymap or the language changes while the list is open.
  const chords = useKeymap();
  useT();
  // A dialog like the others: the focus goes in (the list scrolls with the keys), Tab stays inside, Escape closes it
  // and the focus goes back. Keys pressed in it do not edit the timeline behind it.
  const box = useModalKeys<HTMLDivElement>(onClose);
  return (
    <div className="modal-backdrop" onMouseDown={onClose} data-testid="shortcuts-overlay">
      <div
        className="modal shortcuts"
        ref={box}
        role="dialog"
        aria-modal="true"
        aria-label={t("menu.help.shortcuts")}
        onMouseDown={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          // The key that opened the list closes it, as it does with the focus outside.
          if (actionFor(e, chords) !== "help") return;
          e.preventDefault();
          onClose();
        }}
      >
        <header>
          <h3>{t("menu.help.shortcuts")}</h3>
          <button className="icon-btn" onClick={onClose} aria-label={t("shortcuts.close")}>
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
