// Settings → Appearance (add-preferences-i18n-and-keymaps 7.3): one colour per clip kind, the colour-blind-safe
// palette, and reset. Each row previews the clip label as the timeline draws it, with its contrast ratio.

import { type MessageKey, useT } from "../i18n";
import { updatePreferences, usePreferences } from "../prefs/store";
import { CLIP_KINDS, PALETTES, clipColors, contrast, labelColor } from "./clipColors";

export function AppearanceSettings() {
  const t = useT();
  const prefs = usePreferences();
  const colors = clipColors(prefs);
  return (
    <section data-testid="appearance-settings">
      <h3>{t("settings.appearance")}</h3>
      <label className="set-row">
        <span>{t("settings.theme")}</span>
        <select
          data-testid="theme-select"
          value={prefs.theme === "light" || prefs.theme === "system" ? prefs.theme : "dark"}
          onChange={(e) => updatePreferences({ theme: e.target.value })}
        >
          <option value="dark">{t("settings.theme.dark")}</option>
          <option value="light">{t("settings.theme.light")}</option>
          <option value="system">{t("settings.theme.system")}</option>
        </select>
      </label>
      <h4>{t("settings.clipColors")}</h4>
      <p className="muted small">{t("settings.clipColors.intro")}</p>
      <label className="set-row">
        <span>{t("settings.clipColors.palette")}</span>
        <select
          data-testid="clip-palette"
          value={prefs.clipPalette in PALETTES ? prefs.clipPalette : "default"}
          onChange={(e) => updatePreferences({ clipPalette: e.target.value, clipColors: {} })}
        >
          {Object.keys(PALETTES).map((p) => (
            <option key={p} value={p}>
              {t(`settings.clipColors.palette.${p}` as MessageKey)}
            </option>
          ))}
        </select>
      </label>
      <table className="set-table">
        <tbody>
          {CLIP_KINDS.map((kind) => {
            const bg = colors[kind];
            const label = labelColor(bg);
            return (
              <tr key={kind} data-testid={`clip-color-${kind}`}>
                <td>{t(`clipKind.${kind}` as MessageKey)}</td>
                <td>
                  <input
                    type="color"
                    value={bg}
                    aria-label={t(`clipKind.${kind}` as MessageKey)}
                    data-testid={`clip-color-input-${kind}`}
                    onChange={(e) =>
                      updatePreferences({ clipColors: { ...prefs.clipColors, [kind]: e.target.value } })
                    }
                  />
                </td>
                <td>
                  <span
                    className="clip-swatch"
                    data-testid={`clip-swatch-${kind}`}
                    data-label={label}
                    style={{ background: bg, color: label }}
                  >
                    {t(`clipKind.${kind}` as MessageKey)}
                  </span>
                </td>
                <td className="muted small">{contrast(label, bg).toFixed(1)}:1</td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <button
        className="btn"
        data-testid="clip-colors-reset"
        disabled={Object.keys(prefs.clipColors).length === 0 && prefs.clipPalette === "default"}
        onClick={() => updatePreferences({ clipColors: {}, clipPalette: "default" })}
      >
        {t("settings.clipColors.reset")}
      </button>
    </section>
  );
}
