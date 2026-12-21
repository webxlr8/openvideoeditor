// Removing a saved API key asks first (Settings → API keys and the chat's model menu): one click on Remove only shows
// this, naming the key; the key goes when the person confirms.

import { useT } from "../i18n";

export function RemoveKeyConfirm({
  provider,
  onRemove,
  onCancel,
}: {
  /** The service the key is for, as shown to the person ("Anthropic", "ElevenLabs"). */
  provider: string;
  onRemove: () => void;
  onCancel: () => void;
}) {
  const t = useT();
  return (
    <div
      className="key-remove-confirm"
      role="dialog"
      aria-label={t("settings.keys.removeTitle", { provider })}
      data-testid="key-remove-confirm"
    >
      <p>{t("settings.keys.removeConfirm", { provider })}</p>
      <div className="key-remove-actions">
        <button className="btn primary warn" onClick={onRemove} data-testid="key-remove-yes">
          {t("settings.keys.removeKey")}
        </button>
        <button className="btn" onClick={onCancel} data-testid="key-remove-cancel">
          {t("settings.keys.cancel")}
        </button>
      </div>
    </div>
  );
}
