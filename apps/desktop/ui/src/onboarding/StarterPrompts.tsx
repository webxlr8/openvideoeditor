// What an empty chat offers: three example requests and an answer to "What can you do?". Tapping an example puts
// its words in the message box for the person to finish or send; nothing is sent by the tap.

import { useState } from "react";
import { useT } from "../i18n";
import "./onboarding.css";

/** Example requests. One ends open, for the person's own words. They go to the assistant as written, so they stay
 * English (like the prepared requests of chat/prompts.ts). */
export const STARTERS: string[] = [
  "Cut the pauses out of the main track",
  "Make captions for everything that is said",
  "Add a title at the start that says ",
];

export function StarterPrompts({ onPick }: { onPick: (text: string) => void }) {
  const t = useT();
  const [answer, setAnswer] = useState(false);
  return (
    <div className="starters" data-testid="starters">
      {STARTERS.map((s, i) => (
        <button
          key={s}
          className="chip starter"
          title={t("starters.title")}
          data-testid={`starter-${i + 1}`}
          onClick={() => onPick(s)}
        >
          {s.trim()}
          {s.endsWith(" ") ? " …" : ""}
        </button>
      ))}
      <button
        className="starter-what"
        aria-expanded={answer}
        data-testid="starter-what"
        onClick={() => setAnswer((a) => !a)}
      >
        {t("starters.what")}
      </button>
      {answer && (
        <p className="starter-answer small" data-testid="starter-answer">
          {t("starters.answer")}
        </p>
      )}
    </div>
  );
}
