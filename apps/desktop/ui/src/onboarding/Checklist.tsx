// The guided first edit as one row along the bottom of the window: five steps and how to do the next one. A row of
// its own covers nothing (a floating card would sit on the timeline or the viewer). It can be closed; Help →
// Getting started brings it back with the same steps ticked (the native side keeps the ticks, see useOnboarding).

import type { ChecklistStep } from "../bindings";
import { useT } from "../i18n";
import { Icon } from "../icons";
import { STEPS } from "./checklistSteps";
import "./onboarding.css";

export function Checklist({
  done,
  onClose,
}: {
  done: ChecklistStep[];
  onClose: () => void;
}) {
  const t = useT();
  const count = STEPS.filter((s) => done.includes(s.id)).length;
  const next = STEPS.find((s) => !done.includes(s.id));
  return (
    <aside
      className="checklist"
      aria-label={t("checklist.title")}
      data-testid="checklist"
    >
      <strong>{t("checklist.title")}</strong>
      <ol>
        {STEPS.map((s, i) => {
          const ticked = done.includes(s.id);
          return (
            <li
              key={s.id}
              className={ticked ? "done" : s === next ? "next" : ""}
              title={t(s.how)}
              data-testid={`checklist-step-${s.id}`}
              data-done={ticked}
            >
              <span className="checklist-mark" aria-hidden>
                {ticked ? <Icon name="check" size={11} /> : i + 1}
              </span>
              {t(s.label)}
              {ticked && <span className="sr-only"> {t("checklist.done")}</span>}
            </li>
          );
        })}
      </ol>
      <span className="checklist-next muted" data-testid="checklist-next">
        {next ? t("checklist.next", { how: t(next.how) }) : t("checklist.allDone")}
      </span>
      <span className="muted small" data-testid="checklist-count">
        {t("checklist.count", { done: count, count: STEPS.length })}
      </span>
      <button
        className="icon-btn"
        title={t("checklist.closeTitle")}
        aria-label={t("checklist.close")}
        onClick={onClose}
        data-testid="checklist-close"
      >
        <Icon name="close" size={14} />
      </button>
    </aside>
  );
}
