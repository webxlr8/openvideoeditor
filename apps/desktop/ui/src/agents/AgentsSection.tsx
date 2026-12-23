// Settings → Agents: the supported agents on this computer and Connect, which gives an agent used from its own
// window the app's editing tools. Connect runs the agent's own command where we have checked it; for the others it
// shows what to do.
import { useCallback, useEffect, useState } from "react";

import type { AgentConnect, AgentInfo } from "../bindings";
import { commands } from "../bridge";
import { copyText } from "../clipboard";
import { t, useT } from "../i18n";
import { type ErrorSink, fire, runCommand } from "../notify";
import { AgentIcon } from "./AgentIcon";
import { stateText } from "./AssistantPicker";

function outcomeText(name: string, r: AgentConnect): string {
  if (r.status === "connected") return t("agents.connect.done", { name });
  if (r.status === "alreadyConnected") return t("agents.connect.already", { name });
  if (r.status === "manual") return "";
  return r.detail
    ? t("agents.connect.failed", { name, detail: r.detail })
    : t("agents.connect.failedNoReason", { name });
}

/** Agents the app can start in a terminal with its editing tools for that session (checked against real installs). */
export const TERMINAL_AGENTS = ["claude", "codex"];

export function AgentsSection({
  onError,
  agents: given,
}: {
  onError: ErrorSink;
  /** Show exactly these (the caller already looked); otherwise the section looks itself and offers to look again. */
  agents?: AgentInfo[];
}) {
  const t = useT();
  const [found, setAgents] = useState<AgentInfo[] | null>(given ?? null);
  const agents = given ?? found;
  const [busy, setBusy] = useState<string | null>(null);
  const [results, setResults] = useState<Record<string, AgentConnect>>({});
  const [copied, setCopied] = useState<string | null>(null);

  const look = useCallback(() => {
    setAgents(null);
    runCommand(commands.detectAgents(), setAgents, onError);
  }, [onError]);
  useEffect(() => {
    if (!given) runCommand(commands.detectAgents(), setAgents, onError);
  }, [given, onError]);

  const connect = (a: AgentInfo) => {
    setBusy(a.id);
    fire(
      commands
        .connectAgent(a.id)
        .then((r) => {
          if (r.status === "ok") setResults((prev) => ({ ...prev, [a.id]: r.data }));
          else onError(r.error);
        })
        .finally(() => setBusy(null)),
      onError,
    );
  };

  return (
    <div data-testid="agents-section">
      {agents === null && <p className="muted small">{t("agents.looking")}</p>}
      <div className="agent-lines">
        {(agents ?? []).map((a) => {
          const result = results[a.id];
          const installed = a.state !== "notInstalled";
          return (
            <div className="agent-line" key={a.id} data-testid={`agent-${a.id}`}>
              <div className="head">
                <AgentIcon id={a.id} name={a.name} />
                <span className="names">
                  <span>{a.name}</span>
                  <small>{a.vendor}</small>
                </span>
                <span className={`state${a.state === "ready" ? " ready" : ""}`}>{stateText(a)}</span>
                <span className="agent-actions">
                  {installed && TERMINAL_AGENTS.includes(a.id) && (
                    <button
                      className="btn"
                      data-testid={`agent-terminal-${a.id}`}
                      title={t("agents.terminal.title", { name: a.name })}
                      onClick={() => runCommand(commands.openAgentTerminal(a.id), undefined, onError)}
                    >
                      {t("agents.terminal")}
                    </button>
                  )}
                  {installed && a.connectRuns && (
                    <button
                      className="btn"
                      data-testid={`agent-connect-${a.id}`}
                      disabled={busy !== null}
                      onClick={() => connect(a)}
                    >
                      {busy === a.id ? t("agents.connecting") : t("agents.connect")}
                    </button>
                  )}
                  {!installed && (
                    <button
                      className="btn"
                      data-testid={`agent-get-${a.id}`}
                      onClick={() => runCommand(commands.openUrl(a.getIt), undefined, onError)}
                    >
                      {t("agents.getIt")}
                    </button>
                  )}
                </span>
              </div>
              {installed && !a.connectRuns && (
                <div className="set-code">
                  <code data-testid={`agent-instructions-${a.id}`}>{a.connectInstructions}</code>
                  <button
                    className="btn"
                    aria-label={copied === a.id ? t("settings.copied") : t("agents.copy.label", { name: a.name })}
                    onClick={() =>
                      fire(
                        copyText(a.connectInstructions).then(() => {
                          setCopied(a.id);
                          setTimeout(() => setCopied(null), 1500);
                        }),
                        onError,
                      )
                    }
                  >
                    {copied === a.id ? t("settings.copied") : t("settings.copy")}
                  </button>
                </div>
              )}
              {result && result.status !== "manual" && (
                <p className={`note${result.status === "failed" ? " bad" : ""}`} data-testid={`agent-result-${a.id}`}>
                  {outcomeText(a.name, result)}
                  {result.status === "failed"
                    ? `\n${t("agents.connect.runYourself", { instructions: result.instructions })}`
                    : ""}
                </p>
              )}
            </div>
          );
        })}
      </div>
      {!given && (
        <button className="btn" data-testid="agents-look-again" onClick={look} disabled={agents === null}>
          {t("agents.lookAgain")}
        </button>
      )}
    </div>
  );
}
