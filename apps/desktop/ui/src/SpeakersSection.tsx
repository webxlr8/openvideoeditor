// The Audio panel's Speakers section (add-speakers-and-caption-tools 1.6): find who speaks in the project's media on
// this computer, then rename, recolour, merge and split speakers, and tint waveforms by speaker. Every action runs
// the registry tool agents use and is one revision. The speaker model downloads only when the person agrees here
// (or in Settings > Storage); the prompt shows its size, host and licence.

import { useState } from "react";
import "./audio.css";
import type { AppError, ProjectView_Serialize } from "./bindings";
import { commands } from "./bridge";
import type { EditResult } from "./edit";
import { useT } from "./i18n";
import { tRich } from "./i18n/rich";
import { refreshSpeakers, setSpeakerTint, speakerTint, useSpeakers } from "./speakers";
import { sizeText } from "./storage/ModelsSection";

export interface SpeakersSectionProps {
  project: ProjectView_Serialize;
  onEdit: (p: EditResult) => void;
  onError?: (e: AppError) => void;
}

export function SpeakersSection({ project, onEdit, onError }: SpeakersSectionProps) {
  const t = useT();
  const view = useSpeakers(project.rev ?? 0);
  const [threshold, setThreshold] = useState(0.45);
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [names, setNames] = useState<Record<string, string>>({});
  const [mergeFrom, setMergeFrom] = useState<string | null>(null);
  const [splitOf, setSplitOf] = useState<string | null>(null);
  const tint = speakerTint();
  const speakers = view?.speakers ?? [];
  const media = project.media.filter((m) => m.kind === "audio" || m.kind === "video");
  const nameOf = (id: string) => project.media.find((m) => m.id === id)?.name ?? id;
  const run = (tool: string, args: Record<string, unknown>) => {
    const p = commands.speakersEdit(tool, JSON.stringify(args));
    onEdit(p);
    return p;
  };
  /** An action whose result the editor shows (errors as a toast through `onEdit`). */
  const act = (tool: string, args: Record<string, unknown>) => {
    run(tool, args).catch(() => undefined);
  };
  // A failure is shown once, by the editor through `onEdit`.
  const identify = (redo = false) => {
    setBusy(true);
    // `run` hands the result to `onEdit`, which shows an error as a toast (once).
    run("identify_speakers", { threshold, redo })
      .catch(() => undefined)
      .finally(() => setBusy(false));
  };
  const install = () => {
    setConfirm(false);
    const need = view?.model.runtimeInstalled ? Promise.resolve(null) : commands.installLocalModel("onnxruntime");
    need
      .then(() => commands.installLocalModel(view?.model.id ?? "campplus-voxceleb"))
      .then((r) => {
        if (r.status === "error") onError?.(r.error);
        refreshSpeakers();
      })
      .catch(() => undefined);
  };
  const rename = (id: string, current: string) => {
    const next = (names[id] ?? current).trim();
    if (next && next !== current) act("update_speaker", { id, name: next });
    setNames(({ [id]: _, ...rest }) => rest);
  };
  const filesOf = (id: string) =>
    Object.entries(view?.media ?? {})
      .filter(([, m]) => m.ranges.some((r) => r[2] === id))
      .map(([k]) => k);

  // Escape closes an open download prompt or merge/split choice and puts the focus back on the button that opened it.
  const onKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== "Escape" || !(confirm || mergeFrom || splitOf)) return;
    e.stopPropagation();
    const back = confirm ? "speakers-download" : mergeFrom ? `speaker-merge-${mergeFrom}` : `speaker-split-${splitOf}`;
    setConfirm(false);
    setMergeFrom(null);
    setSplitOf(null);
    e.currentTarget.querySelector<HTMLElement>(`[data-testid="${CSS.escape(back)}"]`)?.focus();
  };

  return (
    <div className="speakers" data-testid="speakers" onKeyDown={onKeyDown}>
      <h5 className="panel-sub">{t("speakers.title")}</h5>
      {view && !view.model.installed && (
        <p className="muted small" data-testid="speakers-model">
          {t("speakers.modelNote", { size: sizeText(view.model.downloadBytes) })}{" "}
          <button className="chip-sm" data-testid="speakers-download" onClick={() => setConfirm(true)}>
            {t("speakers.downloadModel")}
          </button>
        </p>
      )}
      {confirm && view && (
        <div className="speakers-confirm" role="dialog" aria-label={t("speakers.confirmLabel")} data-testid="speakers-confirm">
          <p>
            {tRich("speakers.confirm", {
              id: <strong>{view.model.id}</strong>,
              licence: view.model.licence,
              size: sizeText(view.model.downloadBytes),
              host: <span className="mono">{view.model.host}</span>,
              runtime: view.model.runtimeInstalled ? "yes" : "no",
            })}
          </p>
          <button className="btn primary" data-testid="speakers-download-confirm" onClick={install}>
            {t("speakers.download", { size: sizeText(view.model.downloadBytes) })}
          </button>{" "}
          <button className="btn" onClick={() => setConfirm(false)}>
            {t("speakers.notNow")}
          </button>
        </div>
      )}
      <div className="chips-row">
        <button
          className="chip-sm"
          disabled={busy || !media.length || !view?.model.installed}
          data-testid="speakers-identify"
          onClick={() => identify(false)}
          title={t("speakers.findTitle")}
        >
          {busy ? t("speakers.finding") : t("speakers.find")}
        </button>
        <button className="chip-sm" disabled={busy || !speakers.length} data-testid="speakers-redo" onClick={() => identify(true)}>
          {t("speakers.findAgain")}
        </button>
        <label className="small" title={t("speakers.separationTitle")}>
          {tRich("speakers.separation", {
            input: (
              <input
                type="range"
                min={0.2}
                max={0.9}
                step={0.05}
                value={threshold}
                data-testid="speakers-threshold"
                onChange={(e) => setThreshold(Number(e.target.value))}
              />
            ),
            value: threshold.toFixed(2),
          })}
        </label>
        <label className="small">
          {tRich("speakers.tint", {
            input: <input type="checkbox" checked={tint} data-testid="speakers-tint" onChange={(e) => setSpeakerTint(e.target.checked)} />,
          })}
        </label>
      </div>
      {speakers.length === 0 && view?.model.installed && (
        <p className="muted panel-note">{t("speakers.none")}</p>
      )}
      {speakers.map((s) => (
        <div key={s.id} className="speaker-row" data-testid={`speaker-${s.id}`}>
          <input
            type="color"
            value={s.color}
            aria-label={t("speakers.colourOf", { name: s.name })}
            data-testid={`speaker-color-${s.id}`}
            onChange={(e) => act("update_speaker", { id: s.id, color: e.target.value })}
          />
          <input
            className="speaker-name"
            value={names[s.id] ?? s.name}
            aria-label={t("speakers.nameOf", { id: s.id })}
            data-testid={`speaker-name-${s.id}`}
            onChange={(e) => setNames((n) => ({ ...n, [s.id]: e.target.value }))}
            onBlur={() => rename(s.id, s.name)}
            onKeyDown={(e) => {
              if (e.key === "Enter") (e.target as HTMLInputElement).blur();
              if (e.key === "Escape") setNames(({ [s.id]: _, ...rest }) => rest);
            }}
          />
          <span className="muted small">{s.id}</span>
          <button
            className="chip-sm"
            aria-label={t("speakers.mergeOf", { name: s.name })}
            aria-expanded={mergeFrom === s.id}
            data-testid={`speaker-merge-${s.id}`}
            onClick={() => setMergeFrom(mergeFrom === s.id ? null : s.id)}
          >
            {t("speakers.merge")}
          </button>
          <button
            className="chip-sm"
            aria-label={t("speakers.splitOf", { name: s.name })}
            aria-expanded={splitOf === s.id}
            data-testid={`speaker-split-${s.id}`}
            onClick={() => setSplitOf(splitOf === s.id ? null : s.id)}
          >
            {t("speakers.split")}
          </button>
          {mergeFrom === s.id && (
            <div className="speaker-pick" data-testid="speaker-merge-pick">
              {tRich("speakers.mergeInto", {
                name: s.name,
                choices: (
                  <>
                    {speakers
                      .filter((o) => o.id !== s.id)
                      .map((o) => (
                        <button
                          key={o.id}
                          className="chip-sm"
                          data-testid={`speaker-merge-into-${o.id}`}
                          onClick={() => {
                            setMergeFrom(null);
                            act("merge_speakers", { from: s.id, into: o.id });
                          }}
                        >
                          {o.name}
                        </button>
                      ))}
                  </>
                ),
              })}
            </div>
          )}
          {splitOf === s.id && (
            <div className="speaker-pick" data-testid="speaker-split-pick">
              {tRich("speakers.splitIn", {
                name: s.name,
                choices: (
                  <>
                    {filesOf(s.id).map((m) => (
                      <button
                        key={m}
                        className="chip-sm"
                        data-testid={`speaker-split-in-${m}`}
                        onClick={() => {
                          setSplitOf(null);
                          act("split_speaker", { id: s.id, media: m });
                        }}
                      >
                        {nameOf(m)}
                      </button>
                    ))}
                    {filesOf(s.id).length === 0 && <span className="muted small">{t("speakers.noFile")}</span>}
                  </>
                ),
              })}
            </div>
          )}
        </div>
      ))}
    </div>
  );
}
