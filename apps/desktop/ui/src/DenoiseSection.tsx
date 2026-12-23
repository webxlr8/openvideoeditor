// The Inspector's speech clean-up control (add-audio-intelligence 4.3 and 4.4): the denoise amount slider and a chip
// that says whether the cleaned sound is ready. Until it is, the item plays its original sound. The chip asks the
// core again when the item changes and when background tasks change (no polling).
import { useEffect, useState } from "react";

import type { DenoiseStatus_Serialize as DenoiseStatus } from "./bindings";
import { commands, events } from "./bridge";
import { t, useT } from "./i18n";
import { runCommand, unlisten } from "./notify";

/** What the chip says for a status; `null` when there is nothing to show (no amount). */
export function denoiseChipText(s: DenoiseStatus): string | null {
  switch (s.state) {
    case "ready":
      return t("denoise.ready");
    case "cleaning":
      return s.progress != null
        ? t("denoise.cleaningProgress", { percent: String(Math.round(s.progress * 100)) })
        : t("denoise.cleaning");
    case "waiting":
      return t("denoise.waiting");
    case "failed":
      return s.error ? t("denoise.failedWith", { error: s.error }) : t("denoise.failedNoReason");
    case "unavailable":
      return t("denoise.unavailable");
    default:
      return null;
  }
}

export function DenoiseChip({ itemId, amount, rev }: { itemId: string; amount: number; rev: number }) {
  useT();
  const [status, setStatus] = useState<DenoiseStatus | null>(null);
  // Bumped by background task changes, so the chip follows the bake's progress.
  const [tick, setTick] = useState(0);

  useEffect(() => {
    if (amount <= 0) return;
    const off = events.tasksChanged.listen(() => setTick((n) => n + 1));
    return () => unlisten(off);
  }, [amount]);

  useEffect(() => {
    if (amount <= 0) return;
    let live = true;
    runCommand(commands.denoiseStatus(itemId), (s) => {
      if (live) setStatus(s);
    });
    return () => {
      live = false;
    };
  }, [itemId, amount, rev, tick]);

  // No amount: nothing to show (a status from before the amount was cleared is stale).
  const text = status && amount > 0 ? denoiseChipText(status) : null;
  if (!status || !text) return null;
  const busy = status.state === "cleaning" || status.state === "waiting";
  return (
    <div className={`tool-chip denoise-chip${status.state === "failed" ? " failed" : ""}`} data-testid="denoise-chip" title={text}>
      <span className={`dot${busy ? " busy" : ""}`} />
      <span>{text}</span>
      {status.state === "failed" && (
        <button
          type="button"
          className="link"
          data-testid="denoise-retry"
          onClick={() => runCommand(commands.retryDenoise(itemId), setStatus)}
        >
          {t("denoise.retry")}
        </button>
      )}
    </div>
  );
}
