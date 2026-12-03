// Pause agent access from the editor (add-workspace-modes-and-background-access D4, task 3.3). The tray menu does the
// same; both go through `set_agent_access`, and the control link refuses changes while paused.

import { useEffect, useState } from "react";
import type { AgentAccess_Serialize as AgentAccess } from "../bindings";
import { commands, events } from "../bridge";
import { useT } from "../i18n";
import { Icon } from "../icons";
import { logError, runCommand, unlisten } from "../notify";

export function AgentAccessToggle() {
  const t = useT();
  const [access, setAccess] = useState<AgentAccess>({ paused: false, agentProject: null });
  useEffect(() => {
    runCommand(commands.agentAccess(), setAccess, logError);
    const un = events.agentAccessChanged.listen((e) => setAccess(e.payload));
    return () => unlisten(un);
  }, []);
  const set = (paused: boolean) => runCommand(commands.setAgentAccess(paused), setAccess, logError);
  return access.paused ? (
    <button
      className="pill agent-paused"
      data-testid="agent-access"
      data-paused="true"
      title={t("agents.pausedHint")}
      onClick={() => set(false)}
    >
      <Icon name="pause" size={13} />
      {t("agents.paused")} · {t("agents.resume")}
    </button>
  ) : (
    <button
      className="icon-btn"
      data-testid="agent-access"
      data-paused="false"
      title={t("agents.pause")}
      aria-label={t("agents.pause")}
      onClick={() => set(true)}
    >
      <Icon name="pause" size={14} />
    </button>
  );
}
