// Choosing the assistant: the supported agents found on this computer, each with its icon and whether it is ready,
// plus an API key and editing by hand. Never asks for a key.
import { useEffect, useState } from "react";

import type { AgentInfo } from "../bindings";
import { commands } from "../bridge";
import { t, useT } from "../i18n";
import { logError, runCommand } from "../notify";
import { AgentIcon } from "./AgentIcon";

/** `null` is "I'll edit by hand"; `"api-key"` is the built-in assistant on the person's own key. */
export type AssistantChoice = string | null;

/** The assistants the chat uses when nobody chose (`assistant::DEFAULT_AGENTS`), shown first when installed. */
const FIRST = ["claude", "codex"];

/** The version number out of what the program printed ("2.1.325 (Claude Code)" → "2.1.325"). */
function versionNumber(printed: string): string {
  return /\d+(?:\.\d+)+/.exec(printed)?.[0] ?? printed;
}

export function stateText(a: AgentInfo): string {
  // Installed, but its chat needs Node.js (npx), which is not on this computer.
  if (a.needsNode) return t("agents.state.needsNode");
  if (a.state === "ready")
    return a.version ? t("agents.state.readyVersion", { version: versionNumber(a.version) }) : t("agents.state.ready");
  if (a.state === "found") return t("agents.state.installed");
  return t("agents.state.notInstalled");
}

export function AssistantPicker({
  value,
  onChange,
  agents: given,
  allowKey = true,
  allowByHand = true,
}: {
  value: AssistantChoice;
  onChange: (v: AssistantChoice) => void;
  /** For tests and callers that already asked; otherwise the picker asks the app. */
  agents?: AgentInfo[];
  allowKey?: boolean;
  allowByHand?: boolean;
}) {
  useT();
  const [found, setFound] = useState<AgentInfo[] | null>(given ?? null);
  useEffect(() => {
    if (given) return;
    let live = true;
    runCommand(
      commands.detectAgents(),
      (data) => {
        if (live) setFound(data);
      },
      (e) => {
        // Not being able to look is not the person's problem: the key and by-hand choices remain.
        logError(e);
        if (live) setFound([]);
      },
    );
    return () => {
      live = false;
    };
  }, [given]);

  // Installed assistants first, each group in the list's own order. The ones not installed come last, after the key
  // and by-hand choices: they cannot be picked, and with none installed they would push every choice that can be out
  // of sight (the welcome's list scrolls).
  const all = given ?? found;
  // Claude and Codex, the chat's defaults, lead the installed ones.
  const rank = (a: AgentInfo) => {
    const i = FIRST.indexOf(a.id);
    return i < 0 ? FIRST.length : i;
  };
  const installed = all?.filter((a) => a.state !== "notInstalled").sort((a, b) => rank(a) - rank(b)) ?? null;
  const missing = all?.filter((a) => a.state === "notInstalled") ?? [];
  const row = (a: AgentInfo) => (
    <button
      key={a.id}
      type="button"
      role="radio"
      className="assistant-row"
      data-testid={`assistant-${a.id}`}
      aria-checked={value === a.id}
      disabled={a.state === "notInstalled"}
      onClick={() => onChange(a.id)}
    >
      <AgentIcon id={a.id} name={a.name} />
      <span className="names">
        <span>{a.name}</span>
        <small>{a.vendor}</small>
      </span>
      <span className={`state${a.state === "ready" ? " ready" : ""}`}>{stateText(a)}</span>
    </button>
  );
  return (
    <div className="assistant-picker" role="radiogroup" aria-label={t("picker.label")} data-testid="assistant-picker">
      {installed === null && <p className="muted small">{t("picker.looking")}</p>}
      {(installed ?? []).map(row)}
      {allowKey && (
        <button
          type="button"
          role="radio"
          className="assistant-row"
          data-testid="assistant-api-key"
          aria-checked={value === "api-key"}
          onClick={() => onChange("api-key")}
        >
          <AgentIcon id="api-key" name="API key" />
          <span className="names">
            <span>{t("picker.builtIn")}</span>
            <small>{t("picker.builtInNote")}</small>
          </span>
        </button>
      )}
      {allowByHand && (
        <button
          type="button"
          role="radio"
          className="assistant-row"
          data-testid="assistant-none"
          aria-checked={value === null}
          onClick={() => onChange(null)}
        >
          <span className="names">
            <span>{t("picker.byHand")}</span>
            <small>{t("picker.byHandNote")}</small>
          </span>
        </button>
      )}
      {missing.map(row)}
    </div>
  );
}
