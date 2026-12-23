// What the chat shows when no assistant is ready. An assistant already installed on this computer comes first, and no
// key is asked for: chat with it here, or connect it and use it in its own window. The key form (the children) is one
// click away, and is shown at once when nothing is installed.
import { type ReactNode, useEffect, useState } from "react";

import type { AgentInfo } from "../bindings";
import { commands } from "../bridge";
import { useT } from "../i18n";
import { tRich } from "../i18n/rich";
import { type ErrorSink, logError, runCommand } from "../notify";
import { AgentsSection } from "./AgentsSection";

/** Where to get Node.js, which Claude's and Codex's chats need (their connector runs with npx). */
export const NODE_URL = "https://nodejs.org";

export function NoKeyCard({
  children,
  onError,
  onChoose,
}: {
  children: ReactNode;
  onError: ErrorSink;
  /** Chat here with this installed agent. */
  onChoose?: (id: string) => void;
}) {
  const t = useT();
  const [agents, setAgents] = useState<AgentInfo[] | null>(null);
  const [useKey, setUseKey] = useState(false);
  useEffect(() => {
    let live = true;
    runCommand(
      commands.detectAgents(),
      (data) => {
        if (live) setAgents(data);
      },
      (e) => {
        // Not being able to look leaves the key form, as before.
        logError(e);
        if (live) setAgents([]);
      },
    );
    return () => {
      live = false;
    };
  }, []);

  if (agents === null) return <p className="muted small chat-looking">{t("noKey.looking")}</p>;
  const installed = agents.filter((a) => a.state !== "notInstalled");
  if (useKey || installed.length === 0) return <>{children}</>;
  return (
    <div className="key-card" data-testid="agents-card">
      <h3>{t("noKey.title")}</h3>
      {onChoose && (
        <div className="chat-here" data-testid="chat-here">
          <p className="muted">{t("noKey.chatHere.intro")}</p>
          {installed.map((a) => (
            <button key={a.id} className="btn" data-testid={`chat-here-${a.id}`} onClick={() => onChoose(a.id)}>
              {t("noKey.chatHere", { name: a.name })}
            </button>
          ))}
          {installed.some((a) => a.needsNode) && (
            <p className="muted small" data-testid="chat-here-needs-node">
              {tRich("noKey.needsNode", {
                names: installed
                  .filter((a) => a.needsNode)
                  .map((a) => a.name)
                  .join(", "),
                link: (
                  <button
                    className="link"
                    data-testid="get-node"
                    onClick={() => runCommand(commands.openUrl(NODE_URL), undefined, onError)}
                  >
                    nodejs.org
                  </button>
                ),
              })}
            </p>
          )}
        </div>
      )}
      <p className="muted">{t("noKey.connect", { chatHere: onChoose ? "yes" : "no" })}</p>
      <AgentsSection onError={onError} agents={installed} />
      <button className="btn" data-testid="use-api-key" onClick={() => setUseKey(true)}>
        {t("noKey.useKey")}
      </button>
    </div>
  );
}
