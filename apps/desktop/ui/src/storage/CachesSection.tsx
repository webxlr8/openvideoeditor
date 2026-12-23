// Settings → Storage, derived data (add-background-tasks-and-media-derivatives 6.3): one row per kind (thumbnails,
// skim sheets, proxies, transcripts, the audio peak cache) with its size in the open project and across the library,
// and Clear. Clearing cancels that kind's background tasks first, then removes only those cache files: never media
// and never the project. The open project's "Use proxies" setting sits with the proxies row.
import { useCallback, useEffect, useState } from "react";

import type { StorageView_Serialize } from "../bindings";
import { commands } from "../bridge";
import { useT } from "../i18n";
import { tRich } from "../i18n/rich";
import { type ErrorSink, runCommand } from "../notify";
import { sizeText } from "./ModelsSection";

export function CachesSection({ onError }: { onError: ErrorSink }) {
  const t = useT();
  const [view, setView] = useState<StorageView_Serialize | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [clearing, setClearing] = useState<string | null>(null);

  const refresh = useCallback(
    () => runCommand(commands.storageUsage(), setView, onError),
    [onError],
  );
  useEffect(() => {
    refresh();
  }, [refresh]);

  const clear = (kind: string, label: string) => {
    setClearing(kind);
    runCommand(
      commands.clearCache(kind),
      (r) => {
        setClearing(null);
        setView(r.view);
        const sentences = [t("caches.cleared", { label, size: sizeText(r.freedBytes) })];
        if (r.cancelledTasks > 0) sentences.push(t("caches.cancelled", { count: r.cancelledTasks }));
        if (r.left > 0) sentences.push(t("caches.inUse", { count: r.left }));
        setMessage(sentences.join(" "));
      },
      (e) => {
        setClearing(null);
        onError(e);
      },
    );
  };

  const setProxies = (on: boolean) => {
    runCommand(commands.setUseProxies(on), () => refresh(), onError);
  };

  const project = view?.project ?? null;
  return (
    <div data-testid="caches-section">
      <p className="muted small">{t("caches.intro")}</p>
      {view === null && <p className="muted small">{t("caches.measuring")}</p>}
      <ul className="gen-jobs" data-testid="caches-list">
        {(view?.rows ?? []).map((r) => (
          <li key={r.kind} className="gen-job" data-testid={`cache-${r.kind}`}>
            <div className="gen-job-text">
              <span className="gen-job-prompt">{r.label}</span>
              <span className="muted small">
                {project !== null
                  ? tRich("caches.sizes", {
                      project: <span data-testid={`cache-size-${r.kind}`}>{sizeText(r.projectBytes)}</span>,
                      total: <span data-testid={`cache-total-${r.kind}`}>{sizeText(r.totalBytes)}</span>,
                    })
                  : tRich("caches.sizes.total", {
                      total: <span data-testid={`cache-total-${r.kind}`}>{sizeText(r.totalBytes)}</span>,
                    })}
              </span>
              {r.kind === "proxies" && project !== null && (
                <label className="gen-check small">
                  <input
                    type="checkbox"
                    checked={view?.useProxies ?? false}
                    onChange={(e) => setProxies(e.target.checked)}
                    data-testid="use-proxies"
                  />{" "}
                  {t("caches.useProxies", { project })}
                </label>
              )}
            </div>
            {project !== null && (
              <button
                className="btn"
                disabled={clearing !== null || r.projectBytes === 0}
                onClick={() => clear(r.kind, r.label)}
                data-testid={`cache-clear-${r.kind}`}
              >
                {clearing === r.kind ? t("caches.clearing") : t("caches.clear")}
              </button>
            )}
          </li>
        ))}
      </ul>
      {view !== null && project === null && (
        <p className="muted small">{t("caches.noProject")}</p>
      )}
      {message && (
        <p className="small" role="status" data-testid="caches-message">
          {message}
        </p>
      )}
    </div>
  );
}
