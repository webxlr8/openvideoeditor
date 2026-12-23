// The Inspector's AI section (extend-ai-generation-actions D8): the AI actions for the selected clip, each with the
// reason when it is not available, and whether the lanes that hold AI takes are shown in the timeline.

import { useEffect, useState } from "react";
import { useT } from "../i18n";
import { asAppError } from "../notify";
import {
  type ClipAction,
  askAiAction,
  loadClipActions,
  onTakesShown,
  setTakesShown,
  takesShown,
} from "./aiActions";

export function AiSection({
  itemId,
  itemName,
  rev,
  audio,
}: {
  itemId: string;
  itemName: string;
  rev: number;
  audio: { id: string; name: string }[];
}) {
  const t = useT();
  const [actions, setActions] = useState<ClipAction[] | null>(null);
  // Why the actions could not be listed: said here, not left as an empty section.
  const [problem, setProblem] = useState<string | null>(null);
  const [shown, setShown] = useState(takesShown);
  useEffect(() => onTakesShown(setShown), []);
  useEffect(() => {
    let live = true;
    loadClipActions(itemId)
      .then((a) => {
        if (!live) return;
        setActions(a);
        setProblem(null);
      })
      .catch((e: unknown) => {
        if (!live) return;
        setActions([]);
        setProblem(e instanceof Error ? e.message : asAppError(e).message);
      });
    return () => {
      live = false;
    };
  }, [itemId, rev]);
  return (
    <div className="ai-section" data-testid="ai-section">
      {problem && (
        <p className="xp-error small" data-testid="ai-actions-problem">
          {problem}
        </p>
      )}
      {actions === null ? (
        <p className="muted small">{t("inspector.loading")}</p>
      ) : (
        <ul className="ai-actions">
          {actions.map((a) => (
            <li key={a.kind}>
              <button
                className="btn"
                disabled={!a.available}
                title={a.reason}
                onClick={() =>
                  askAiAction({ itemId, itemName, action: a, audio })
                }
                data-testid={`ai-action-${a.kind}`}
              >
                {a.label}
              </button>
              {!a.available && (
                <span
                  className="muted small"
                  data-testid={`ai-reason-${a.kind}`}
                >
                  {a.reason}
                </span>
              )}
            </li>
          ))}
        </ul>
      )}
      <label className="gen-check">
        <input
          type="checkbox"
          checked={shown}
          onChange={(e) => setTakesShown(e.target.checked)}
          data-testid="ai-show-takes"
        />
        <span>{t("inspector.ai.showTakes")}</span>
      </label>
    </div>
  );
}
