// Settings → General (add-preferences-i18n-and-keymaps 7.3): the interface language and notifications.
// Only reviewed languages are listed; until a translation is reviewed that is English alone.
// Background mode (add-workspace-modes-and-background-access D3) lives here too, off by default.

import { SHIPPED_LANGUAGES, useT } from "../i18n";
import { updatePreferences, usePreferences } from "./store";

/** A language's name in itself. */
function nativeName(tag: string): string {
  try {
    return new Intl.DisplayNames([tag], { type: "language" }).of(tag) ?? tag;
  } catch {
    return tag;
  }
}

export function GeneralSettings() {
  const t = useT();
  const prefs = usePreferences();
  const known = prefs.language === "system" || SHIPPED_LANGUAGES.includes(prefs.language);
  return (
    <section data-testid="general-settings">
      <h3>{t("settings.general")}</h3>
      <label className="set-row">
        <span>{t("settings.language")}</span>
        <select
          data-testid="language-select"
          value={known ? prefs.language : "system"}
          onChange={(e) => updatePreferences({ language: e.target.value })}
        >
          <option value="system">{t("settings.language.system")}</option>
          {SHIPPED_LANGUAGES.map((tag) => (
            <option key={tag} value={tag}>
              {nativeName(tag)}
            </option>
          ))}
        </select>
      </label>
      <p className="muted small">{t("settings.language.more")}</p>
      <label className="gen-check">
        <input
          type="checkbox"
          checked={prefs.notifications}
          data-testid="notifications-toggle"
          onChange={(e) => updatePreferences({ notifications: e.target.checked })}
        />{" "}
        {t("settings.notifications")}
      </label>
      <label className="gen-check">
        <input
          type="checkbox"
          checked={prefs.backgroundMode}
          data-testid="background-toggle"
          onChange={(e) => updatePreferences({ backgroundMode: e.target.checked })}
        />{" "}
        {t("settings.background")}
      </label>
      <p className="muted small">{t("settings.background.hint")}</p>
    </section>
  );
}
