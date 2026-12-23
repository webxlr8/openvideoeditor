// The one-time download of the npm connector Claude's and Codex's chats start through (hundreds of MB): how far it is,
// in the chat while the first turn waits for it, and in Settings → Storage when it is prepared ahead.
import { useEffect, useState } from "react";

import type { AgentPrepareProgress, DownloadProgress } from "../bindings";
import { events } from "../bridge";
import { useT } from "../i18n";
import { unlisten } from "../notify";
import "./connector.css";

const mb = (bytes: number | null) => Math.max(0, Math.round((bytes ?? 0) / 1e6));

/** "42 of about 440 MB", or "42 MB so far" when the total is not known. */
export function useProgressText() {
  const t = useT();
  return (doneBytes: number | null, totalBytes: number | null | undefined) =>
    totalBytes
      ? t("connector.progress", { done: mb(doneBytes), total: mb(totalBytes) })
      : t("connector.progressSoFar", { done: mb(doneBytes) });
}

/** A thin bar; without a total it shows nothing filled. */
export function ConnectorBar({ done, total }: { done: number | null; total: number | null | undefined }) {
  const t = useT();
  const percent = total ? Math.min(100, Math.round(((done ?? 0) / total) * 100)) : null;
  return (
    <span
      className="connector-bar"
      role="progressbar"
      aria-label={t("connector.bar")}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={percent ?? undefined}
    >
      <span style={{ width: `${percent ?? 0}%` }} />
    </span>
  );
}

/** The chat's line while the connector downloads before the agent starts. */
export function ConnectorProgress({ progress }: { progress: DownloadProgress }) {
  const t = useT();
  const text = useProgressText();
  return (
    <div className="chat-thinking muted small connector-download" role="status" data-testid="chat-connector-download">
      <span>
        {t("connector.downloading", { name: progress.agent })} — {text(progress.doneBytes, progress.totalBytes)}
      </span>
      <ConnectorBar done={progress.doneBytes} total={progress.totalBytes} />
    </div>
  );
}

/** The latest `agentPrepareProgress` of each agent being prepared (Settings → Storage), by agent id. */
export function usePrepareProgress(): Record<string, AgentPrepareProgress> {
  const [byId, setById] = useState<Record<string, AgentPrepareProgress>>({});
  useEffect(() => {
    const off = events.agentPrepareProgress.listen((e) => setById((m) => ({ ...m, [e.payload.id]: e.payload })));
    return () => unlisten(off);
  }, []);
  return byId;
}
