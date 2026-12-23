// The welcome's assistant choice, starting on the assistant the chat would use: when nobody has chosen yet, Claude
// (else Codex) if installed, as the native side decides it (`assistant::effective_assistant`). A choice the person
// made earlier, "I'll edit by hand" included, is kept, and so is anything they pick before the app answers.
import { useEffect, useRef, useState } from "react";

import { commands } from "../bridge";
import { logError, runCommand } from "../notify";

export function useDefaultAssistant(initial: string | null | undefined): [string | null, (v: string | null) => void] {
  const [value, setValue] = useState<string | null>(initial ?? null);
  const touched = useRef(false);
  useEffect(() => {
    if (initial) return;
    let live = true;
    runCommand(
      commands.agentStatus(),
      (s) => {
        if (live && !touched.current && s.assistantChosen === false && s.assistant && s.agentName) setValue(s.assistant);
      },
      logError,
    );
    return () => {
      live = false;
    };
  }, [initial]);
  const choose = (v: string | null) => {
    touched.current = true;
    setValue(v);
  };
  return [value, choose];
}
