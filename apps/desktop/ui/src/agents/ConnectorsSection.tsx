// Settings → Agents: desktop clients connected in one step. Claude Desktop installs the editor as an extension;
// Cursor opens an install link. Each row says whether the client is installed and connected, and always offers the
// manual configuration to copy, which is also the way in when the client refuses or nothing handles the link.
import { useCallback, useEffect, useState } from "react";

import type { ConnectorInfo_Serialize as ConnectorInfo } from "../bindings";
import { commands } from "../bridge";
import { copyText } from "../clipboard";
import { t, useT } from "../i18n";
import { tRich } from "../i18n/rich";
import { type ErrorSink, fire, runCommand } from "../notify";

function stateText(c: ConnectorInfo): string {
  if (!c.installed) return t("connectors.state.notInstalled");
  return c.connected ? t("connectors.state.connected") : t("connectors.state.notConnected");
}

export function ConnectorsSection({ onError }: { onError: ErrorSink }) {
  const t = useT();
  const [list, setList] = useState<ConnectorInfo[] | null>(null);
  /** Clients Connect was clicked for: the row then shows what happened and offers Check again. */
  const [tried, setTried] = useState<Record<string, string>>({});
  /** Clients still not connected after Check again: the manual steps open. */
  const [manual, setManual] = useState<string[]>([]);
  const [message, setMessage] = useState<Record<string, string>>({});
  const [copied, setCopied] = useState<string | null>(null);

  const look = useCallback(
    (after?: (l: ConnectorInfo[]) => void) =>
      runCommand(
        commands.connectors(),
        (l) => {
          setList(l);
          after?.(l);
        },
        onError,
      ),
    [onError],
  );
  useEffect(() => look(), [look]);

  const connect = (c: ConnectorInfo) =>
    runCommand(
      commands.connectorConnect(c.id),
      (r) => setTried((t) => ({ ...t, [c.id]: r.detail })),
      (e) => {
        setManual((m) => [...m, c.id]);
        setMessage((m) => ({ ...m, [c.id]: e.message }));
      },
    );
  const checkAgain = (c: ConnectorInfo) =>
    look((l) => {
      const now = l.find((x) => x.id === c.id);
      if (now && !now.connected) {
        setManual((m) => (m.includes(c.id) ? m : [...m, c.id]));
        setMessage((m) => ({
          ...m,
          [c.id]: now.configFile
            ? t("connectors.notTaken", { name: c.name, file: now.configFile })
            : t("connectors.notTaken.noFile", { name: c.name }),
        }));
      } else {
        setMessage((m) => ({ ...m, [c.id]: t("connectors.connected", { name: c.name }) }));
      }
    });
  const disconnect = (c: ConnectorInfo) =>
    runCommand(
      commands.connectorDisconnect(c.id),
      (removed) => {
        setMessage((m) => ({
          ...m,
          [c.id]: removed
            ? c.configFile
              ? t("connectors.removed", { file: c.configFile })
              : t("connectors.removed.noFile")
            : c.kind === "extension"
              ? t("connectors.removeExtension")
              : t("connectors.noEntry"),
        }));
        look();
      },
      onError,
    );
  const copy = (c: ConnectorInfo) =>
    fire(
      copyText(c.snippet).then(() => {
        setCopied(c.id);
        setTimeout(() => setCopied((now) => (now === c.id ? null : now)), 1500);
      }),
      onError,
    );

  return (
    <div data-testid="connectors-section">
      {list === null && <p className="muted small">{t("connectors.looking")}</p>}
      <div className="agent-lines">
        {(list ?? []).map((c) => (
          <div className="agent-line" key={c.id} data-testid={`connector-${c.id}`}>
            <div className="head">
              <span className="names">
                <strong>{c.name}</strong>{" "}
                <span className="muted small" data-testid={`connector-state-${c.id}`}>
                  {stateText(c)}
                </span>
              </span>
              {!c.installed && (
                <button
                  className="btn"
                  data-testid={`connector-get-${c.id}`}
                  onClick={() => runCommand(commands.openUrl(c.getIt), () => {}, onError)}
                >
                  {t("connectors.get", { name: c.name })}
                </button>
              )}
              {c.installed && !c.connected && (
                <button className="btn primary" data-testid={`connector-connect-${c.id}`} onClick={() => connect(c)}>
                  {t("agents.connect")}
                </button>
              )}
              {c.connected && (
                <button className="btn" data-testid={`connector-disconnect-${c.id}`} onClick={() => disconnect(c)}>
                  {t("connectors.disconnect")}
                </button>
              )}
            </div>
            {tried[c.id] && !c.connected && (
              <p className="small" data-testid={`connector-tried-${c.id}`}>
                {tRich("connectors.tried", {
                  detail: tried[c.id],
                  button: (
                    <button className="btn" data-testid={`connector-check-${c.id}`} onClick={() => checkAgain(c)}>
                      {t("connectors.checkAgain")}
                    </button>
                  ),
                })}
              </p>
            )}
            {message[c.id] && (
              <p className="small" role="status" data-testid={`connector-message-${c.id}`}>
                {message[c.id]}
              </p>
            )}
            <details open={!c.installed || manual.includes(c.id)} data-testid={`connector-manual-${c.id}`}>
              <summary className="small">{t("connectors.manual")}</summary>
              <p className="muted small">
                {tRich(c.kind === "extension" ? "connectors.manual.addExtension" : "connectors.manual.add", {
                  file: <span className="mono">{c.configFile ?? t("connectors.manual.configFile")}</span>,
                  name: c.name,
                })}
              </p>
              <pre className="set-code mono" data-testid={`connector-snippet-${c.id}`}>
                {c.snippet}
              </pre>
              <button
                className="btn"
                aria-label={copied === c.id ? t("settings.copied") : t("connectors.copy.label", { name: c.name })}
                data-testid={`connector-copy-${c.id}`}
                onClick={() => copy(c)}
              >
                {copied === c.id ? t("settings.copied") : t("settings.copy")}
              </button>
            </details>
          </div>
        ))}
      </div>
    </div>
  );
}
