// The chat's card for an installed agent asking to use an integration's tool (add-integrations-marketplace D8 and
// "Security review" 3): who asks for what, the hosts it can reach, the call's arguments, and the person's answer.
// "Don't ask again" is offered only for a reviewed integration's tool that does not ask every time.

import { useState } from "react";
import { useT } from "../i18n";

export interface IntegrationAskView {
  id: string;
  integration: string;
  name: string;
  tool: string;
  arguments: string;
  hosts: string[];
  everyCall: boolean;
  reviewed: boolean;
}

export function IntegrationAskCard({
  ask,
  answer,
  onAnswer,
}: {
  ask: IntegrationAskView;
  /** Set once answered. */
  answer?: "allowed" | "refused";
  onAnswer: (allow: boolean, dontAsk: boolean) => void;
}) {
  const t = useT();
  const [dontAsk, setDontAsk] = useState(false);
  const offerDontAsk = ask.reviewed && !ask.everyCall;
  return (
    <div className="question-card integration-ask" data-testid="integration-ask">
      <div className="question-text">{t("integrations.ask.title", { name: ask.name, tool: ask.tool })}</div>
      {ask.hosts.length > 0 && (
        <div className="muted small">{t("integrations.ask.hosts", { hosts: ask.hosts.join(", ") })}</div>
      )}
      {ask.arguments && ask.arguments !== "null" && (
        <details className="integration-ask-args" open>
          <summary className="small">{t("integrations.ask.arguments")}</summary>
          <pre className="mono small" data-testid="integration-ask-arguments">
            {ask.arguments}
          </pre>
        </details>
      )}
      <div className="muted small">{t(ask.everyCall ? "integrations.ask.everyCall" : "integrations.ask.forChat")}</div>
      {!ask.reviewed && (
        <div className="key-error small" data-testid="integration-ask-unreviewed">
          {t("integrations.ask.unreviewed")}
        </div>
      )}
      {answer ? (
        <div className="muted small" data-testid="integration-ask-answer">
          {t(answer === "allowed" ? "integrations.ask.allowed" : "integrations.ask.refused")}
        </div>
      ) : (
        <>
          {offerDontAsk && (
            <label className="check-row small">
              <input type="checkbox" checked={dontAsk} onChange={(e) => setDontAsk(e.target.checked)} />
              {t("integrations.ask.dontAsk", { name: ask.name })}
            </label>
          )}
          <div className="question-options">
            <button className="btn primary" onClick={() => onAnswer(true, offerDontAsk && dontAsk)}>
              {t("integrations.ask.allow")}
            </button>
            <button className="btn" onClick={() => onAnswer(false, false)}>
              {t("integrations.ask.refuse")}
            </button>
          </div>
        </>
      )}
    </div>
  );
}
