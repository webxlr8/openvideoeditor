// Settings → Activity and usage (add-workspace-modes-and-background-access D10, task 6.4): the open project's
// revisions grouped by who made them, and provider spend per chat from the local cost ledger. Data on this computer
// only; nothing is written.

import { useEffect, useState } from "react";
import type { ActivityUsageView, AppError, SpendView } from "../bindings";
import { commands } from "../bridge";
import { useT } from "../i18n";
import { runCommand } from "../notify";
import { GenerationSpend } from "./GenerationSpend";

const usd = (n: number) => `$${n.toFixed(2)}`;
const tokens = (s: SpendView) => Math.round((s.inputTokens ?? 0) + (s.outputTokens ?? 0)).toLocaleString();

export function ActivitySettings({ onError }: { onError: (e: AppError) => void }) {
  const t = useT();
  const [view, setView] = useState<ActivityUsageView | null>(null);
  useEffect(() => runCommand(commands.activityUsage(), setView, onError), [onError]);
  if (!view) return <section data-testid="activity-settings" />;
  return (
    <section data-testid="activity-settings">
      <h3>{t("activity.title")}</h3>
      <p className="muted small">{t("activity.intro")}</p>
      {!view.project ? (
        <p className="muted" data-testid="activity-no-project">
          {t("activity.noProject")}
        </p>
      ) : (
        <>
          <h4>{t("activity.changes", { project: view.project })}</h4>
          <table className="set-table" data-testid="activity-groups">
            <tbody>
              {view.groups.map((g) => (
                <tr key={`${g.kind}:${g.name}`} data-testid={`activity-group-${g.kind}`}>
                  <td>{g.name}</td>
                  <td className="muted small">{t(`activity.kind.${g.kind}` as never)}</td>
                  <td>{t("activity.revisions", { count: g.revisions })}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <h4>{t("activity.spend")}</h4>
          {view.chats.length === 0 ? (
            <p className="muted small">{t("activity.noChats")}</p>
          ) : (
            <table className="set-table" data-testid="activity-chats">
              <tbody>
                {view.chats.map((c) => (
                  <tr key={c.id}>
                    <td>{c.title}</td>
                    <td className="muted small">{tokens(c.spend)}</td>
                    <td>{usd(c.spend.costUsd ?? 0)}</td>
                  </tr>
                ))}
                <tr data-testid="activity-total">
                  <td>
                    <strong>{t("activity.total")}</strong>
                  </td>
                  <td className="muted small">{tokens(view.total)}</td>
                  <td>
                    <strong>{usd(view.total.costUsd ?? 0)}</strong>
                  </td>
                </tr>
              </tbody>
            </table>
          )}
          <GenerationSpend onError={onError} />
        </>
      )}
    </section>
  );
}
