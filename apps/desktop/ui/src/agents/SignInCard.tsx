// Sign-in before the first message: when the chat uses Claude or Codex, the app asks the agent's own status command
// whether the person is signed in (off the main thread), when the chat opens or the agent changes, when the window
// comes back to the front, and every few seconds while the card is up. Signed out, the card says so up front with
// "Open Claude in Terminal"; it goes away by itself once the person has signed in there.
import { useCallback, useEffect, useRef, useState } from "react";

import type { ErrorSink } from "../notify";
import { commands } from "../bridge";
import { useT } from "../i18n";
import { tRich } from "../i18n/rich";
import { logError, runCommand } from "../notify";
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
  }, [eligible, check]);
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
    </div>
  );
}
