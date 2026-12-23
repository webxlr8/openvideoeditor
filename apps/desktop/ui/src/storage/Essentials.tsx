// The essentials: the local models the everyday features need (captions and editing by text; removing pauses and
// fillers, cleaning up voices and finding speakers), downloaded together in one step instead of one prompt per
// feature. Shown on Home until they are there (or the person says "Not now"), and always in Settings → Storage.

import { useCallback, useEffect, useState } from "react";
import type { LocalModelInstallProgress_Serialize, LocalModels_Serialize } from "../bindings";
import { commands, events } from "../bridge";
import { type ErrorSink, runCommand, unlisten } from "../notify";
import { type MessageKey, t as translate, useT } from "../i18n";
import { ConnectorBar, usePrepareProgress, useProgressText } from "../agents/ConnectorProgress";

export interface EssentialGroup {
  key: string;
  title: MessageKey;
  detail: MessageKey;
  models: string[];
  /** Ticked unless the person unticks it. */
  recommended: boolean;
}

export const ESSENTIALS: EssentialGroup[] = [
  {
    key: "speech",
    title: "essentials.speech",
    detail: "essentials.speech.detail",
    models: ["whisper-base"],
    recommended: true,
  },
  {
    key: "voice",
    title: "essentials.voice",
    detail: "essentials.voice.detail",
    models: ["onnxruntime", "silero-vad", "deepfilternet3", "campplus-voxceleb"],
    recommended: true,
  },
  {
    key: "accurate",
    title: "essentials.accurate",
    detail: "essentials.accurate.detail",
    models: ["whisper-small"],
    recommended: false,
  },
];

const DISMISSED = "ove.essentials.notNow";

/** The agents whose chat starts through an npm connector (`npx`), and the connector's version (the pins in
 * crates/ove-agents/src/lib.rs): prepared once, and again after a version change. */
const CONNECTORS: Record<string, string> = { claude: "0.112.0", codex: "2.12.1" };
const connectorKey = (id: string) => `ove.connector.${id}`;

function connectorReady(id: string): boolean {
  try {
    return localStorage.getItem(connectorKey(id)) === CONNECTORS[id];
  } catch {
    return false;
  }
}

/** The installed agents that need their connector prepared. */
function useConnectors() {
  const [agents, setAgents] = useState<{ id: string; name: string }[]>([]);
  useEffect(() => {
    // Without the list the card simply offers no connector: nothing to report.
    runCommand(
      commands.detectAgents(),
      (all) => setAgents(all.filter((a) => a.state !== "notInstalled" && a.id in CONNECTORS)),
      () => {},
    );
  }, []);
  return agents;
}

function mb(bytes: number): string {
  return translate("essentials.size", { mb: Math.max(1, Math.round(bytes / 1e6)) });
}

/** The model list, the downloads in progress, and the last finished download's error, kept up to date. */
export function useModels(onError: ErrorSink) {
  const [list, setList] = useState<LocalModels_Serialize | null>(null);
  const [downloads, setDownloads] = useState<Record<string, LocalModelInstallProgress_Serialize>>({});
  const [failed, setFailed] = useState<string | null>(null);
  const refresh = useCallback(() => runCommand(commands.localModels(), setList, onError), [onError]);
  useEffect(() => {
    refresh();
    const off = events.localModelInstallProgress.listen((e) => {
      const p = e.payload;
      setDownloads((d) => {
        const next = { ...d };
        if (p.finished) delete next[p.id];
        else next[p.id] = p;
        return next;
      });
      if (p.finished) {
        if (p.error && p.error !== "cancelled") setFailed(translate("essentials.failed", { id: p.id, error: p.error }));
        refresh();
      }
    });
    return () => unlisten(off);
  }, [refresh]);
  return { list, downloads, failed, setFailed };
}

export function Essentials({ onError, home = false }: { onError: ErrorSink; home?: boolean }) {
  const t = useT();
  const { list, downloads, failed, setFailed } = useModels(onError);
  const agents = useConnectors();
  // How far each connector download is (about once a second while it runs).
  const prepared = usePrepareProgress();
  const progressText = useProgressText();
  const [preparing, setPreparing] = useState<string[]>([]);
  const [ready, setReady] = useState<string[]>([]);
  const [agentsPicked, setAgentsPicked] = useState<Record<string, boolean>>({});
  const [picked, setPicked] = useState<Record<string, boolean>>(() =>
    Object.fromEntries(ESSENTIALS.map((g) => [g.key, g.recommended])),
  );
  const [notNow, setNotNow] = useState(() => {
    try {
      return home && localStorage.getItem(DISMISSED) === "1";
    } catch {
      return false;
    }
  });
  if (!list) return null;
  const byId = new Map(list.models.map((m) => [m.id, m]));
  const groups = ESSENTIALS.map((g) => {
    const models = g.models.map((id) => byId.get(id)).filter((m) => m !== undefined);
    const missing = models.filter((m) => !m.installed);
    return {
      ...g,
      installed: missing.length === 0,
      busy: g.models.some((id) => downloads[id]),
      bytes: missing.reduce((sum, m) => sum + (m.downloadBytes ?? m.bytes ?? 0), 0),
      missing: missing.map((m) => m.id),
    };
  });
  const connectors = agents.map((a) => ({
    ...a,
    ready: ready.includes(a.id) || connectorReady(a.id),
    busy: preparing.includes(a.id),
    picked: agentsPicked[a.id] ?? true,
  }));
  const recommendedMissing =
    groups.some((g) => g.recommended && !g.installed) || connectors.some((c) => !c.ready);
  if (home && (notNow || !recommendedMissing)) return null;
  const wantedAgents = connectors.filter((c) => c.picked && !c.ready && !c.busy);

  const wanted = groups.filter((g) => picked[g.key] && !g.installed && !g.busy);
  const total = wanted.reduce((sum, g) => sum + g.bytes, 0);
  const done = Object.values(downloads).reduce((sum, p) => sum + (p.doneBytes ?? 0), 0);
  const all = Object.values(downloads).reduce((sum, p) => sum + (p.totalBytes ?? 0), 0);
  const downloading = Object.keys(downloads).length > 0 || preparing.length > 0;
  const enoughSpace = list.freeBytes == null || total <= list.freeBytes;

  const start = () => {
    setFailed(null);
    for (const id of wanted.flatMap((g) => g.missing)) {
      if (!downloads[id]) runCommand(commands.installLocalModel(id), () => {}, onError);
    }
    for (const a of wantedAgents) {
      setPreparing((p) => [...p, a.id]);
      runCommand(
        commands.prepareAgent(a.id),
        () => {
          setPreparing((p) => p.filter((x) => x !== a.id));
          try {
            localStorage.setItem(connectorKey(a.id), CONNECTORS[a.id]);
          } catch {
            // Not remembered: the next chat downloads nothing anyway, npm keeps it.
          }
          setReady((x) => [...x, a.id]);
        },
        (e) => {
          setPreparing((p) => p.filter((x) => x !== a.id));
          setFailed(e.message);
        },
      );
    }
  };
  const label =
    wanted.length === 0 && wantedAgents.length === 0
      ? t("essentials.download.nothing")
      : wantedAgents.length === 0
        ? t("essentials.download.models", { size: mb(total) })
        : wanted.length === 0
          ? t("essentials.download.agents")
          : t("essentials.download.both", { size: mb(total) });

  return (
    <section className="essentials" data-testid="essentials">
      <h3>{t("essentials.title")}</h3>
      <p className="muted small">{t("essentials.intro")}</p>
      <ul>
        {groups.map((g) => (
          <li key={g.key} data-testid={`essentials-${g.key}`}>
            <label>
              <input
                type="checkbox"
                checked={g.installed || picked[g.key]}
                disabled={g.installed || g.busy}
                onChange={(e) => setPicked((p) => ({ ...p, [g.key]: e.target.checked }))}
              />{" "}
              <strong>{t(g.title)}</strong>{" "}
              <span className="muted small">
                {g.installed ? t("essentials.ready") : g.busy ? t("essentials.downloading") : mb(g.bytes)}
              </span>
            </label>
            <div className="muted small">{t(g.detail)}</div>
          </li>
        ))}
        {connectors.map((c) => (
          <li key={c.id} data-testid={`essentials-agent-${c.id}`}>
            <label>
              <input
                type="checkbox"
                checked={c.ready || c.picked}
                disabled={c.ready || c.busy}
                onChange={(e) => setAgentsPicked((p) => ({ ...p, [c.id]: e.target.checked }))}
              />{" "}
              <strong>{t("essentials.agent", { name: c.name })}</strong>{" "}
              <span className="muted small">
                {c.ready
                  ? t("essentials.ready")
                  : c.busy && prepared[c.id]
                    ? progressText(prepared[c.id].doneBytes, prepared[c.id].totalBytes)
                    : c.busy
                      ? t("essentials.downloading")
                      : t("essentials.agent.size")}
              </span>
            </label>
            {c.busy && prepared[c.id] && (
              <ConnectorBar done={prepared[c.id].doneBytes} total={prepared[c.id].totalBytes} />
            )}
            <div className="muted small">{t("essentials.agent.detail")}</div>
          </li>
        ))}
      </ul>
      {downloading && (
        <progress
          data-testid="essentials-progress"
          value={all > 0 ? done / all : undefined}
          max={1}
          aria-label={t("essentials.progress")}
        />
      )}
      {failed && (
        <p className="error small" role="alert" data-testid="essentials-error">
          {failed}
        </p>
      )}
      {!enoughSpace && (
        <p className="error small" role="alert">
          {t("essentials.noSpace", { need: mb(total), free: mb(list.freeBytes ?? 0) })}
        </p>
      )}
      <div className="set-row">
        <button
          className="btn primary"
          data-testid="essentials-download"
          disabled={(wanted.length === 0 && wantedAgents.length === 0) || !enoughSpace}
          onClick={start}
        >
          {label}
        </button>
        {home && (
          <button
            className="btn"
            data-testid="essentials-not-now"
            onClick={() => {
              try {
                localStorage.setItem(DISMISSED, "1");
              } catch {
                // Not remembered: the card comes back next time.
              }
              setNotNow(true);
            }}
          >
            {t("essentials.notNow")}
          </button>
        )}
      </div>
    </section>
  );
}
