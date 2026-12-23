// The welcome: three screens before Home on a first launch (what the app does, pick an assistant, privacy), each
// with Skip. It never asks for a key. Help → "Show the welcome again" opens the same thing later.

import { type KeyboardEvent as ReactKeyboardEvent, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useT } from "../i18n";
import { tRich } from "../i18n/rich";
import { focusables } from "../useModalKeys";
import { AssistantStep } from "./AssistantStep";
import "./onboarding.css";

const SCREENS = ["what", "assistant", "privacy"] as const;

/** Tab and Shift+Tab go round the welcome's own buttons: the focus never moves to the window behind it, where Enter
 * or Space would press a button the person cannot see. */
function keepTab(box: HTMLElement | null, e: KeyboardEvent | ReactKeyboardEvent) {
  if (e.key !== "Tab" || !box) return;
  const list = focusables(box);
  if (list.length === 0) return;
  const first = list[0];
  const last = list[list.length - 1];
  const at = document.activeElement;
  const to = !box.contains(at)
    ? e.shiftKey ? last : first
    : e.shiftKey && at === first ? last
    : !e.shiftKey && at === last ? first
    : null;
  if (!to) return;
  e.preventDefault();
  to.focus();
}

export function Welcome({
  assistant: initial,
  onFinish,
  onSkip,
}: {
  /** The assistant chosen earlier, when the welcome is shown again. */
  assistant?: string | null;
  /** The last screen was reached and left: with the chosen assistant, and whether to open the sample project. */
  onFinish: (assistant: string | null, sample: boolean) => void;
  onSkip: () => void;
}) {
  const t = useT();
  const [step, setStep] = useState(0);
  const [assistant, setAssistant] = useState<string | null>(initial ?? null);
  const root = useRef<HTMLDivElement>(null);
  const primary = useRef<HTMLButtonElement>(null);
  const screen = SCREENS[step];
  const last = step === SCREENS.length - 1;

  // Enter moves on from each screen.
  useEffect(() => primary.current?.focus(), [step]);

  // The window under the welcome (Home, or the editor when it is shown again) must not act on keys meant for it:
  // keys pressed with the focus outside the welcome stop here. Escape skips. In place as soon as the welcome is on
  // screen (a layout effect), so no key slips through before it.
  useLayoutEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (root.current?.contains(e.target as Node)) return;
      e.stopPropagation();
      keepTab(root.current, e);
      if (e.key === "Escape") onSkip();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onSkip]);

  return (
    <div
      className="welcome"
      role="dialog"
      aria-modal="true"
      aria-label={t("welcome.label")}
      data-testid="welcome"
      ref={root}
      onKeyDown={(e) => {
        // Keys pressed inside go no further than the welcome either.
        e.stopPropagation();
        keepTab(root.current, e);
        if (e.key === "Escape") onSkip();
      }}
    >
      <div className="welcome-card" data-testid={`welcome-screen-${screen}`}>
        <div className="welcome-progress" data-testid="welcome-progress">
          {SCREENS.map((s, i) => (
            <span key={s} className={i === step ? "on" : ""} />
          ))}
          <span className="muted small">{t("welcome.progress", { step: step + 1, count: SCREENS.length })}</span>
        </div>

        {screen === "what" && (
          <>
            <h1>{t("welcome.what.title")}</h1>
            <p>{t("welcome.what.intro")}</p>
            <ul className="welcome-points">
              <li>
                {tRich("welcome.what.saved", { lead: <strong>{t("welcome.what.savedLead")}</strong> })}
              </li>
              <li>
                {tRich("welcome.what.assistant", { lead: <strong>{t("welcome.what.assistantLead")}</strong> })}
              </li>
              <li>
                {tRich("welcome.what.sample", { lead: <strong>{t("welcome.what.sampleLead")}</strong> })}
              </li>
            </ul>
          </>
        )}

        {screen === "assistant" && (
          <>
            <h1>{t("welcome.assistant.title")}</h1>
            <p>{t("welcome.assistant.intro")}</p>
            <AssistantStep value={assistant} onChange={setAssistant} />
          </>
        )}

        {screen === "privacy" && (
          <>
            <h1>{t("welcome.privacy.title")}</h1>
            <ul className="welcome-points" data-testid="welcome-privacy">
              <li>
                {tRich("welcome.privacy.media", { lead: <strong>{t("welcome.privacy.mediaLead")}</strong> })}
              </li>
              <li>
                {tRich("welcome.privacy.assistant", { lead: <strong>{t("welcome.privacy.assistantLead")}</strong> })}
              </li>
              <li>
                {tRich("welcome.privacy.nothing", {
                  lead: <strong>{t("welcome.privacy.nothingLead")}</strong>,
                  choice: (
                    <span data-testid="welcome-choice">
                      {assistant === null ? t("welcome.privacy.byHand") : t("welcome.privacy.chose")}
                    </span>
                  ),
                })}
              </li>
            </ul>
          </>
        )}

        <div className="welcome-actions">
          <button
            type="button"
            className="welcome-skip"
            onClick={onSkip}
            data-testid="welcome-skip"
          >
            {t("welcome.skip")}
          </button>
          <span className="grow" />
          {step > 0 && (
            <button
              type="button"
              className="btn"
              onClick={() => setStep(step - 1)}
              data-testid="welcome-back"
            >
              {t("welcome.back")}
            </button>
          )}
          {last ? (
            <>
              <button
                type="button"
                className="btn"
                onClick={() => onFinish(assistant, true)}
                data-testid="welcome-sample"
              >
                {t("welcome.sample")}
              </button>
              <button
                type="button"
                className="btn primary"
                ref={primary}
                onClick={() => onFinish(assistant, false)}
                data-testid="welcome-done"
              >
                {t("welcome.done")}
              </button>
            </>
          ) : (
            <button
              type="button"
              className="btn primary"
              ref={primary}
              onClick={() => setStep(step + 1)}
              data-testid="welcome-next"
            >
              {t("welcome.next")}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
