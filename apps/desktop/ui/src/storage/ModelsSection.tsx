// Settings → Storage, Models: the local machine-learning models (speech recognition, the inference runtime), each
// with its purpose, size and folder, Install and Remove. Install names the host before anything downloads and shows
// progress with Cancel. Removing a model that a running job uses waits for the job, and says so.
import { useCallback, useEffect, useState } from "react";

import type {
  LocalModelInstallProgress_Serialize,
  LocalModelsChanged_Serialize,
  LocalModels_Serialize,
} from "../bindings";
import { commands, events } from "../bridge";
import { t, useT } from "../i18n";
import { tRich } from "../i18n/rich";
import { type ErrorSink, runCommand, unlisten } from "../notify";
import { Essentials } from "./Essentials";

/** Bytes as MB below 1 GB, else GB, with one decimal. */
export function sizeText(bytes: number | null | undefined): string {
  if (bytes == null) return "…";
  if (bytes >= 1e9) return t("storage.size.gb", { size: (bytes / 1e9).toFixed(1) });
  // From 500 MB up, gigabytes with two decimals (the visual search model reads "0.76 GB", as `ove models` shows it).
  if (bytes >= 5e8) return t("storage.size.gb", { size: (bytes / 1e9).toFixed(2) });
  return t("storage.size.mb", { size: (bytes / 1e6).toFixed(1) });
}

function outcome(r: LocalModelsChanged_Serialize): string {
  if (r.status === "waiting") return t("models.waiting", { id: r.id });
  if (r.status === "notInstalled") return t("models.notInstalled", { id: r.id });
  return r.freeBytes != null
    ? t("models.removedFree", { id: r.id, freed: sizeText(r.freedBytes), free: sizeText(r.freeBytes) })
    : t("models.removed", { id: r.id, freed: sizeText(r.freedBytes) });
}

function percent(p: LocalModelInstallProgress_Serialize): number {
  if (!p.totalBytes) return 0;
  return Math.floor(((p.doneBytes ?? 0) * 100) / p.totalBytes);
}

export function ModelsSection({ onError }: { onError: ErrorSink }) {
  const t = useT();
  const [list, setList] = useState<LocalModels_Serialize | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [waiting, setWaiting] = useState<string[]>([]);
  const [downloads, setDownloads] = useState<
    Record<string, LocalModelInstallProgress_Serialize>
  >({});

  const refresh = useCallback(
    () => runCommand(commands.localModels(), setList, onError),
    [onError],
  );
  useEffect(() => {
    refresh();
    const off = events.localModelsChanged.listen((e) => {
      setWaiting((w) => w.filter((id) => id !== e.payload.id));
      setMessage(outcome(e.payload));
      refresh();
    });
    const offInstall = events.localModelInstallProgress.listen((e) => {
      const p = e.payload;
      setDownloads((d) => {
        const next = { ...d };
        if (p.finished) delete next[p.id];
        else next[p.id] = p;
        return next;
      });
      if (p.finished) {
        setMessage(
          p.error
            ? p.error === "cancelled"
              ? t("models.downloadCancelled", { id: p.id })
              : t("models.installFailed", { id: p.id, error: p.error })
            : t("models.installed", { id: p.id }),
        );
        refresh();
      }
    });
    return () => {
      unlisten(off);
      unlisten(offInstall);
    };
  }, [refresh, t]);

  const install = (id: string) => {
    runCommand(commands.installLocalModel(id), () => {}, onError);
  };
  const cancel = (id: string) => {
    runCommand(commands.cancelLocalModelInstall(id), () => {}, onError);
  };

  const remove = (id: string) => {
    runCommand(
      commands.removeLocalModel(id),
      (r) => {
        if (r.status === "waiting") setWaiting((w) => [...w, id]);
        setMessage(outcome(r));
        refresh();
      },
      onError,
    );
  };

  const installed = (list?.models ?? []).filter((m) => m.installed);
  const used = installed.reduce((sum, m) => sum + (m.bytes ?? 0), 0);
  return (
    <div data-testid="models-section">
      <Essentials onError={onError} />
      <p className="muted small">
        {t("models.intro")}
        {list &&
          ` ${
            list.freeBytes != null
              ? t("models.usedFree", { used: sizeText(used), free: sizeText(list.freeBytes) })
              : t("models.used", { used: sizeText(used) })
          }`}
      </p>
      {list === null && <p className="muted small">{t("models.reading")}</p>}
      <ul className="gen-jobs" data-testid="models-list">
        {(list?.models ?? []).map((m) => (
          <li key={m.id} className="gen-job" data-testid={`model-${m.id}`}>
            <div className="gen-job-text">
              <span className="gen-job-prompt">{m.purpose}</span>
              <span className="muted small">
                {tRich("models.meta", {
                  id: <span className="mono">{m.id}</span>,
                  size: sizeText(m.bytes),
                  licence: m.licence,
                  state: (
                    <span data-testid={`model-state-${m.id}`}>
                      {m.installed
                        ? waiting.includes(m.id)
                          ? t("models.state.removing")
                          : m.inUse
                            ? t("models.state.inUse")
                            : t("models.state.installed")
                        : t("models.state.notInstalled")}
                    </span>
                  ),
                })}
              </span>
              {m.location && (
                <span className="muted small mono">{m.location}</span>
              )}
              {!m.installed && !downloads[m.id] && m.host && (
                <span
                  className="muted small"
                  data-testid={`model-source-${m.id}`}
                >
                  {tRich("models.source", {
                    size: sizeText(m.downloadBytes),
                    host: <span className="mono">{m.host}</span>,
                  })}
                </span>
              )}
              {downloads[m.id] && (
                <span className="small" data-testid={`model-progress-${m.id}`}>
                  {tRich("models.progress", {
                    host: <span className="mono">{downloads[m.id].host}</span>,
                    percent: percent(downloads[m.id]),
                    done: sizeText(downloads[m.id].doneBytes),
                    total: sizeText(downloads[m.id].totalBytes),
                  })}
                </span>
              )}
            </div>
            {!m.installed &&
              (downloads[m.id] ? (
                <button
                  className="btn"
                  onClick={() => cancel(m.id)}
                  data-testid={`model-cancel-${m.id}`}
                >
                  {t("models.cancel")}
                </button>
              ) : (
                <button
                  className="btn"
                  onClick={() => install(m.id)}
                  data-testid={`model-install-${m.id}`}
                >
                  {t("models.install")}
                </button>
              ))}
            {m.installed && (
              <button
                className="btn"
                disabled={waiting.includes(m.id)}
                onClick={() => remove(m.id)}
                data-testid={`model-remove-${m.id}`}
              >
                {waiting.includes(m.id) ? t("models.waitingButton") : t("settings.remove")}
              </button>
            )}
          </li>
        ))}
      </ul>
      {message && (
        <p className="small" role="status" data-testid="models-message">
          {message}
        </p>
      )}
      {list && <p className="muted small mono">{list.root}</p>}
    </div>
  );
}
