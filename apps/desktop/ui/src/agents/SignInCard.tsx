// Sign-in before the first message: when the chat uses Claude or Codex, the app asks the agent's own status command
// whether the person is signed in (off the main thread), when the chat opens or the agent changes, when the window
// comes back to the front, and every few seconds while the card is up. Signed out, the card says so up front with
// "Open Claude in Terminal"; it goes away by itself once the person has signed in there. When another app keeps a
// Claude sign-in (Orca gives its terminals their own), the card offers to use that one: one click, no signing in.
import { useCallback, useEffect, useRef, useState } from "react";

import type { ClaudeSignIn } from "../bindings";
import type { ErrorSink } from "../notify";
import { commands } from "../bridge";
import { useT } from "../i18n";
import { tRich } from "../i18n/rich";
import { logError, runCommand } from "../notify";
import { usePreferences } from "../prefs/store";
import "./connector.css";

/** The agents with a sign-in status command the app asks (crates/ove-agents/src/sign_in.rs). */
export const SIGN_IN_AGENTS = ["claude", "codex"];

/** How often the app asks again while the card is up. */
export const RECHECK_MS = 5000;

/** Whether the person is signed in to `agent`: `true`, `false`, or `null` (not asked yet, or it cannot tell).
 * `onAnswer` runs when the answer changes (the native side updates `needsSignIn` with it). */
export function useAgentSignIn(agent: string | null | undefined, onAnswer?: () => void): boolean | null {
  const [answer, setAnswer] = useState<{ agent: string; signedIn: boolean | null } | null>(null);
  const last = useRef<boolean | null>(null);
  const answered = useRef(onAnswer);
  useEffect(() => {
    answered.current = onAnswer;
  }, [onAnswer]);
  // Another Claude sign-in chosen: ask again.
  const { claudeProfile } = usePreferences();
  const eligible = !!agent && SIGN_IN_AGENTS.includes(agent);
  const check = useCallback(() => {
    if (!agent || !SIGN_IN_AGENTS.includes(agent)) return;
    runCommand(
      commands.agentSignIn(agent),
      (signedIn) => {
        setAnswer({ agent, signedIn });
        if (signedIn !== null && signedIn !== last.current) answered.current?.();
        last.current = signedIn;
      },
      logError,
    );
  }, [agent]);
  const signedIn = eligible && answer?.agent === agent ? answer.signedIn : null;
  useEffect(() => {
    if (!eligible) return;
    check();
    window.addEventListener("focus", check);
    return () => window.removeEventListener("focus", check);
  }, [eligible, check, claudeProfile]);
  useEffect(() => {
    if (signedIn !== false) return;
    const timer = setInterval(check, RECHECK_MS);
    return () => clearInterval(timer);
  }, [signedIn, check]);
  return signedIn;
}

/** The card shown up front while the chat's agent is signed out. */
export function SignInCard({ agent, name, onError }: { agent: string; name: string; onError: ErrorSink }) {
  const t = useT();
  const [others, setOthers] = useState<ClaudeSignIn[]>([]);
  useEffect(() => {
    if (agent !== "claude") return;
    let live = true;
    runCommand(
      commands.claudeSignIns(),
      (found) => {
        if (live) setOthers(found);
      },
      logError,
    );
    return () => {
      live = false;
    };
  }, [agent]);
  return (
    <div className="chat-footer key-error small sign-in-card" role="status" data-testid="chat-sign-in-first">
      <span>
        {tRich("chatPanel.signInFirst", {
          name,
          open: (
            <button
              className="link"
              data-testid="chat-sign-in-first-terminal"
              onClick={() => runCommand(commands.openAgentTerminal(agent), undefined, onError)}
            >
              {t("chatPanel.signIn.open", { name })}
            </button>
          ),
        })}
      </span>
      {agent === "claude" &&
        others.map((o) => (
          <button
            key={o.dir}
            className="btn sign-in-other"
            data-testid="chat-sign-in-other"
            onClick={() => runCommand(commands.preferencesUpdate({ claudeProfile: o.dir }), undefined, onError)}
          >
            {t("chatPanel.signIn.useOther", { app: o.app })}
          </button>
        ))}
    </div>
  );
}
