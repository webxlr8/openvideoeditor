// Generation spend of the open project (extend-ai-generation-actions D5), under Settings → Activity and usage: the
// ledger of estimates and outcomes (the project's generation jobs), the project's budget and the providers' usage
// pages. These are estimates, not the provider's bill.

import { useCallback, useEffect, useState } from "react";
import type { AppError } from "../bindings";
import { commands } from "../bridge";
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
      return setProblem("A budget is an amount in dollars, $0 or more.");
    setProblem(null);
    runCommand(commands.setProjectBudget(v), load, (e) => {
      setProblem(e.message);
      onError(e);
    });
  };
  return (
    <div data-testid="generation-spend">
      <h4>Generation spend</h4>
      <p className="muted small">
        Estimates from list prices, not the provider&apos;s bill. Spent{" "}
        {money(ledger.spentUsd)}; failed or cancelled{" "}
        {money(ledger.notBilledUsd)}. Your bill:{" "}
        {(ledger.usage ?? []).map((u, i) => (
          <span key={u.provider}>
            {i > 0 && ", "}
            <span className="mono">{u.url}</span>
          </span>
        ))}
      </p>
      {ledger.entries.length === 0 ? (
        <p className="muted small">No generation in this project yet.</p>
      ) : (
        <table className="set-table" data-testid="generation-ledger">
          <tbody>
            {ledger.entries.slice(0, 50).map((e) => (
              <tr key={e.jobId} data-testid={`ledger-${e.status}`}>
                <td>{e.action ?? e.kind}</td>
                <td className="muted small">{e.model}</td>
                <td className="muted small">{e.by}</td>
                <td>
                  {e.status === "needsConfirmation"
                    ? "waits for you"
                    : e.status}
                </td>
                <td>{money(e.estimateUsd)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <label htmlFor="project-budget">
        Budget for this project ($)
        <br />
        <span className="muted small">
          A request that would go over it, or over an agent session&apos;s limit
          ({money(ledger.sessionCapUsd)}), waits for you to confirm it in the Generate panel,
          whoever asked. Empty: no budget.
        </span>
      </label>
      <div className="gen-key-row">
        <input
          id="project-budget"
          inputMode="decimal"
          value={budget}
          onChange={(e) => setBudget(e.target.value)}
          data-testid="project-budget"
        />
        <button
          className="btn"
          onClick={save}
          data-testid="project-budget-save"
        >
          Save
        </button>
      </div>
      {problem && <p className="key-error small">{problem}</p>}
    </div>
  );
}
