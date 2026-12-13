// The essentials: the local models the everyday features need (captions and editing by text; removing pauses and
// fillers, cleaning up voices and finding speakers), downloaded together in one step instead of one prompt per
// feature. Shown on Home until they are there (or the person says "Not now"), and always in Settings → Storage.

import { useCallback, useEffect, useState } from "react";
import type { LocalModelInstallProgress_Serialize, LocalModels_Serialize } from "../bindings";
import { commands, events } from "../bridge";
import { type ErrorSink, runCommand, unlisten } from "../notify";

export interface EssentialGroup {
  key: string;
  title: string;
  detail: string;
  models: string[];
  /** Ticked unless the person unticks it. */
  recommended: boolean;
}

export const ESSENTIALS: EssentialGroup[] = [
  {
    key: "speech",
    title: "Speech to text",
    detail: "Captions, transcripts and editing by text.",
    models: ["whisper-base"],
    recommended: true,
  },
  {
    key: "voice",
    title: "Voice tools",
    detail: "Remove pauses and filler words, clean up voices, find who speaks.",
    models: ["onnxruntime", "silero-vad", "deepfilternet3", "campplus-voxceleb"],
    recommended: true,
  },
  {
    key: "accurate",
    title: "More accurate speech",
    detail: "A larger speech model: better on hard audio, slower.",
    models: ["whisper-small"],
    recommended: false,
  },
];

const DISMISSED = "ove.essentials.notNow";

function mb(bytes: number): string {
  return `${Math.max(1, Math.round(bytes / 1e6))} MB`;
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
        if (p.error && p.error !== "cancelled") setFailed(`Could not download ${p.id}: ${p.error}`);
        refresh();
      }
    });
    return () => unlisten(off);
  }, [refresh]);
  return { list, downloads, failed, setFailed };
}

export function Essentials({ onError, home = false }: { onError: ErrorSink; home?: boolean }) {
  const { list, downloads, failed, setFailed } = useModels(onError);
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
  const recommendedMissing = groups.some((g) => g.recommended && !g.installed);
  if (home && (notNow || !recommendedMissing)) return null;

  const wanted = groups.filter((g) => picked[g.key] && !g.installed && !g.busy);
  const total = wanted.reduce((sum, g) => sum + g.bytes, 0);
  const done = Object.values(downloads).reduce((sum, p) => sum + (p.doneBytes ?? 0), 0);
  const all = Object.values(downloads).reduce((sum, p) => sum + (p.totalBytes ?? 0), 0);
  const downloading = Object.keys(downloads).length > 0;
  const enoughSpace = list.freeBytes == null || total <= list.freeBytes;

  const start = () => {
    setFailed(null);
    for (const id of wanted.flatMap((g) => g.missing)) {
      if (!downloads[id]) runCommand(commands.installLocalModel(id), () => {}, onError);
    }
  };

  return (
    <section className="essentials" data-testid="essentials">
      <h3>Get the essentials</h3>
      <p className="muted small">
        Download these once and the features work without asking again, also offline. They stay on this computer.
      </p>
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
              <strong>{g.title}</strong>{" "}
              <span className="muted small">
                {g.installed ? "ready" : g.busy ? "downloading…" : mb(g.bytes)}
              </span>
            </label>
            <div className="muted small">{g.detail}</div>
          </li>
        ))}
      </ul>
      {downloading && (
        <progress
          data-testid="essentials-progress"
          value={all > 0 ? done / all : undefined}
          max={1}
          aria-label="Downloading the essentials"
        />
      )}
      {failed && (
        <p className="error small" role="alert" data-testid="essentials-error">
          {failed}
        </p>
      )}
      {!enoughSpace && (
        <p className="error small" role="alert">
          Not enough free space: these need {mb(total)} and {mb(list.freeBytes ?? 0)} are free on the disk that holds
          them.
        </p>
      )}
      <div className="set-row">
        <button
          className="btn primary"
          data-testid="essentials-download"
          disabled={wanted.length === 0 || !enoughSpace}
          onClick={start}
        >
          {wanted.length === 0 ? "Nothing to download" : `Download ${mb(total)}`}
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
            Not now
          </button>
        )}
      </div>
    </section>
  );
}
