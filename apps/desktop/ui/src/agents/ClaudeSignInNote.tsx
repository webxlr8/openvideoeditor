// Settings → Assistant: says that Claude uses a sign-in another app keeps (chosen on the chat's sign-in card), with
// the way back to Claude's own.
import { useT } from "../i18n";
import { updatePreferences, usePreferences } from "../prefs/store";

export function ClaudeSignInNote() {
  const t = useT();
  const { claudeProfile } = usePreferences();
  if (!claudeProfile) return null;
  return (
    <p className="muted small" data-testid="claude-sign-in-note" title={claudeProfile}>
      {t("settings.assistant.otherSignIn")}{" "}
      <button
        className="link"
        data-testid="claude-sign-in-own"
        onClick={() => updatePreferences({ claudeProfile: "" })}
      >
        {t("settings.assistant.ownSignIn")}
      </button>
    </p>
  );
}
