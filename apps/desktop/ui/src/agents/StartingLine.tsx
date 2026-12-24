// "Starting Codex…" in the chat. An assistant that cannot start yet is often waiting for the computer: macOS holds a
// program that reads an external drive until the person answers its question, and that window can be behind others.
// After a while the line says where to look.
import { useEffect, useState } from "react";

import { useT } from "../i18n";

/** How long a start may take before the line says more (a normal one takes 2 to 6 seconds). */
export const SLOW_START_MS = 15_000;

export function StartingLine({ message }: { message: string }) {
  const t = useT();
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setSlow(true), SLOW_START_MS);
    return () => clearTimeout(timer);
  }, []);
  return (
    <div className="chat-thinking muted small" role="status" data-testid="chat-starting">
      {message}
      {slow && <p data-testid="chat-starting-slow">{t("chatPanel.startingSlow")}</p>}
    </div>
  );
}
