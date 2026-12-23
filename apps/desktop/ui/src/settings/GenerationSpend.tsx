// Generation spend of the open project (extend-ai-generation-actions D5), under Settings → Activity and usage: the
// ledger of estimates and outcomes (the project's generation jobs), the project's budget and the providers' usage
// pages. These are estimates, not the provider's bill.

import { useCallback, useEffect, useState } from "react";
import type { AppError } from "../bindings";
import { commands } from "../bridge";
import { useT } from "../i18n";
import { tRich } from "../i18n/rich";
import { runCommand } from "../notify";

interface Ledger {
  project: string | null;
  entries: {
    jobId: string;
    kind: string;
    model: string;
    status: string;
    estimateUsd: number | null;
    by: string;
    action?: string;
  }[];
  spentUsd?: number;
  notBilledUsd?: number;
  budgetUsd?: number | null;
  sessionCapUsd?: number;
  usage?: { provider: string; url: string }[];
}

const money = (n: number | null | undefined) =>
  n == null ? "?" : `$${n.toFixed(n < 0.1 ? 3 : 2)}`;

export function GenerationSpend({
  onError,
}: {
  onError: (e: AppError) => void;
}) {
  const t = useT();
  const [ledger, setLedger] = useState<Ledger | null>(null);
  const [budget, setBudget] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const load = useCallback(
    () =>
      runCommand(
        commands.generationLedger(),
        (json) => {
          const l = JSON.parse(json) as Ledger;
          setLedger(l);
          setBudget(l.budgetUsd == null ? "" : l.budgetUsd.toFixed(2));
        },
        onError,
      ),
    [onError],
  );
  useEffect(load, [load]);
  if (!ledger?.project) return null;
  const save = () => {
    const text = budget.trim().replace(/^\$/, "");
    const v = text === "" ? null : Number(text);
    if (v != null && (!Number.isFinite(v) || v < 0))
      return setProblem(t("settings.spend.budget.invalid"));
    setProblem(null);
    runCommand(commands.setProjectBudget(v), load, (e) => {
      setProblem(e.message);
      onError(e);
    });
  };
  return (
    <div data-testid="generation-spend">
      <h4>{t("settings.spend.title")}</h4>
      <p className="muted small">
        {tRich("settings.spend.intro", {
          spent: money(ledger.spentUsd),
          notBilled: money(ledger.notBilledUsd),
          bills: (
            <>
              {(ledger.usage ?? []).map((u, i) => (
                <span key={u.provider}>
                  {i > 0 && ", "}
                  <span className="mono">{u.url}</span>
                </span>
              ))}
            </>
          ),
        })}
      </p>
      {ledger.entries.length === 0 ? (
        <p className="muted small">{t("settings.spend.none")}</p>
      ) : (
        <table className="set-table" data-testid="generation-ledger">
          <tbody>
            {ledger.entries.slice(0, 50).map((e) => (
              <tr key={e.jobId} data-testid={`ledger-${e.status}`}>
                <td>{e.action ?? e.kind}</td>
                <td className="muted small">{e.model}</td>
                <td className="muted small">{e.by}</td>
                <td>
                  {t("settings.spend.status", { status: e.status })}
                </td>
                <td>{money(e.estimateUsd)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <label htmlFor="project-budget">
        {t("settings.spend.budget")}
        <br />
        <span className="muted small">
          {t("settings.spend.budget.hint", { limit: money(ledger.sessionCapUsd) })}
        </span>
      </label>
      <div className="gen-key-row">
        <input
          id="project-budget"
          inputMode="decimal"
          value={budget}
          onChange={(e) => setBudget(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") save();
          }}
          data-testid="project-budget"
        />
        <button
          className="btn"
          onClick={save}
          data-testid="project-budget-save"
        >
          {t("settings.save")}
        </button>
      </div>
      {problem && (
        <p className="key-error small" role="alert">
          {problem}
        </p>
      )}
    </div>
  );
}
