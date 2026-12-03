// The one-time notice after the Default keymap moved to the reference chords: four keys changed (B splits, S
// toggles snapping, M mutes, Ctrl/Cmd+D duplicates). Shown once to an older install; "Keep my old keys" saves the old
// keys as the person's own rebinds.

import { useT } from "../i18n";
import { updatePreferences, usePreferences } from "../prefs/store";
import { PLATFORM, keepOldKeys } from "./keymap";
import { keymapPatch } from "./live";

export function KeymapNotice() {
  const t = useT();
  const prefs = usePreferences();
  if (prefs.keymapNotice !== "pending") return null;
  const mod = PLATFORM === "mac" ? "⌘" : "Ctrl";
  return (
    <div className="toast info keymap-notice" role="status" data-testid="keymap-notice">
      <div>
        <strong>{t("keymap.notice.title")}</strong>
        <p className="small">{t("keymap.notice.body", { mod })}</p>
        <div className="set-row">
          <button
            className="btn"
            data-testid="keymap-notice-keep"
            onClick={() => updatePreferences({ keymap: keymapPatch(keepOldKeys(prefs.keymap)), keymapNotice: "done" })}
          >
            {t("keymap.notice.keep")}
          </button>
          <button
            className="btn primary"
            data-testid="keymap-notice-accept"
            onClick={() => updatePreferences({ keymapNotice: "done" })}
          >
            {t("keymap.notice.accept")}
          </button>
        </div>
      </div>
    </div>
  );
}
