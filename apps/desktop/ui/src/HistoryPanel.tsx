// The project's history: every revision, newest first, with who made it (you, the assistant, the command line, an
// MCP agent, a template or a generation) and when. "Restore to before this" puts the project back as it was before
// a change, as one new revision, so it can itself be undone. Consecutive changes by the same agent are grouped, and
// a group offers "Undo this agent's changes" (change add-agent-chat-context-and-activity, design D6).

import { Fragment, useEffect, useState } from "react";
import type { AppError, HistoryRow, UndoConflictRow } from "./bindings";
import { commands } from "./bridge";
import type { EditResult } from "./edit";
import { t, useT } from "./i18n";
import { tRich } from "./i18n/rich";
import { Icon } from "./icons";
import { runCommand } from "./notify";
import { formatWhen } from "./timecode";
import { useModalKeys } from "./useModalKeys";
import { VersionsSection } from "./VersionsSection";
import "./history.css";

/** Kinds of actor whose changes "Undo this agent's changes" can take back. */
const AGENTS = new Set(["mcp", "cli", "assistant"]);

/** Consecutive rows by one actor (newest first, like the rows). */
export interface HistoryGroup {
  key: string;
  name: string;
  rows: HistoryRow[];
  /** The agent's kind and session, when its changes can be undone as a whole. */
  agent: { kind: string; session: string; turn: string | null } | null;
}

/** Groups consecutive rows by who made them (an agent session, or the source when no actor was recorded). */
export function groupHistory(rows: HistoryRow[]): HistoryGroup[] {
  const groups: HistoryGroup[] = [];
  for (const r of rows) {
    const key = r.actorKind && r.session ? `${r.actorKind}:${r.session}` : `who:${r.who}`;
    const last = groups[groups.length - 1];
    if (last && last.key === key) {
      last.rows.push(r);
      continue;
    }
    const agent = r.actorKind && r.session && AGENTS.has(r.actorKind) ? { kind: r.actorKind, session: r.session, turn: r.turn ?? null } : null;
    groups.push({ key, name: r.actorName ?? r.who, rows: [r], agent });
  }
  // An assistant group made in one turn undoes that turn; otherwise the whole session.
  for (const g of groups)
    if (g.agent) g.agent.turn = g.agent.kind === "assistant" && g.rows.every((r) => r.turn && r.turn === g.rows[0].turn) ? (g.rows[0].turn ?? null) : null;
  return groups;
}

/** Revision summaries the assistant writes start with this; the "who" column already says so. */
function shortSummary(row: HistoryRow): string {
  const s = row.summary.replace(/^assistant: /, "");
  return s ? s[0].toUpperCase() + s.slice(1) : t("history.change");
}

export function HistoryPanel({
  rev,
  onClose,
  onEdit,
  onError,
}: {
  /** The project's current revision: the list reloads when it changes. */
  rev: number | null | undefined;
  onClose: () => void;
  onEdit: (p: EditResult) => void;
  onError: (e: AppError) => void;
}) {
  useT();
  const box = useModalKeys<HTMLDivElement>(onClose);
  const [rows, setRows] = useState<HistoryRow[] | null>(null);
  const [picked, setPicked] = useState<number | null>(null);
  // Show only one actor's changes (view state).
  const [actor, setActor] = useState("all");
  // The group whose undo was refused, and why.
  const [refused, setRefused] = useState<{ key: string; conflicts: UndoConflictRow[] } | null>(null);

  const undoAgent = (g: HistoryGroup, at: string) => {
    if (!g.agent) return;
    const { kind, session, turn } = g.agent;
    setRefused(null);
    runCommand(
      commands.undoAgentChanges(kind, session, turn),
      (r) => {
        if (r.view) onEdit(Promise.resolve({ status: "ok", data: r.view }));
        else setRefused({ key: at, conflicts: r.conflicts });
      },
      onError,
    );
  };

  useEffect(() => {
    runCommand(commands.projectHistory(), setRows, onError);
  }, [rev, onError]);

  const chosen = rows?.find((r) => r.rev === picked) ?? null;
  const actors = [...new Set((rows ?? []).map((r) => r.who))];
  const shown = (rows ?? []).filter((r) => actor === "all" || r.who === actor);

  return (
    <div
      className="modal-backdrop"
      onMouseDown={onClose}
      data-testid="history-panel"
    >
      <div
        className="modal history"
        ref={box}
        role="dialog"
        aria-modal="true"
        aria-label={t("history.label")}
        onMouseDown={(e) => e.stopPropagation()}
      >
        <header>
          <h3>{t("history.title")}</h3>
          <button className="icon-btn" onClick={onClose} aria-label={t("history.close")}>
            <Icon name="close" size={16} />
          </button>
        </header>
        <VersionsSection rev={rev} onEdit={onEdit} onError={onError} />
        {actors.length > 1 && (
          <label className="history-filter small">
            {tRich("history.showBy", {
              select: (
                <select value={actor} onChange={(e) => setActor(e.target.value)} data-testid="history-actor">
                  <option value="all">{t("history.everyone")}</option>
                  {actors.map((a) => (
                    <option key={a} value={a}>
                      {a}
                    </option>
                  ))}
                </select>
              ),
            })}
          </label>
        )}
        <p className="muted small">
          {t("history.note")}
        </p>
        {rows === null ? (
          <p className="muted">{t("history.loading")}</p>
        ) : rows.length === 0 ? (
          <p className="muted">{t("history.empty")}</p>
        ) : (
          <ul className="history-list" data-testid="history-list">
            {groupHistory(shown).map((g, gi) => (
              <Fragment key={`${g.key}-${gi}`}>
                <li className="history-group" data-testid="history-group" data-actor={g.key}>
                  <span className="history-group-name">{g.name}</span>
                  <span className="muted small">
                    {t("history.changes", { count: g.rows.length })}
                  </span>
                  {g.agent && (
                    <button
                      className="btn small"
                      title={t("history.undoAgentTitle")}
                      onClick={() => undoAgent(g, `${g.key}-${gi}`)}
                      data-testid="history-undo-agent"
                    >
                      {t("history.undoAgent")}
                    </button>
                  )}
                </li>
                {refused?.key === `${g.key}-${gi}` && (
                  <li className="history-conflicts" role="alert" data-testid="history-conflicts">
                    {t("history.notUndone", { count: refused.conflicts.length })}
                    <ul>
                      {refused.conflicts.map((c, i) => (
                        <li key={i}>
                          {t("history.conflict", { item: c.item, field: c.field, summary: c.summary })}
                        </li>
                      ))}
                    </ul>
                  </li>
                )}
                {g.rows.map((r) => (
              <li key={r.rev ?? 0}>
                <button
                  className={`history-row${r.rev === picked ? " on" : ""}`}
                  onClick={() => setPicked(r.rev === picked ? null : r.rev)}
                  data-testid="history-row"
                >
                  <span className={`who who-${r.source}`}>{r.who}</span>
                  {r.client ? (
                    <span className="muted small" data-testid="history-client">
                      {r.client}
                    </span>
                  ) : null}
                  <span className="history-summary">{shortSummary(r)}</span>
                  <span className="muted small">
                    {formatWhen(r.time ?? 0)}
                  </span>
                </button>
                {r.rev === picked && chosen && (
                  <div className="history-actions">
                    <button
                      className="btn"
                      disabled={!chosen.canRestore}
                      title={
                        chosen.canRestore
                          ? undefined
                          : t("history.pruned")
                      }
                      onClick={() => {
                        onEdit(commands.restoreBefore(chosen.rev));
                        setPicked(null);
                      }}
                      data-testid="history-restore"
                    >
                      {t("history.restore")}
                    </button>
                    <span className="muted small">
                      {new Date(chosen.time ?? 0).toLocaleString()}
                    </span>
                  </div>
                )}
              </li>
                ))}
              </Fragment>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}
