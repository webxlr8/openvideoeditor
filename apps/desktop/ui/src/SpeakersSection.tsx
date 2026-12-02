// The Audio panel's Speakers section (add-speakers-and-caption-tools 1.6): find who speaks in the project's media on
// this computer, then rename, recolour, merge and split speakers, and tint waveforms by speaker. Every action runs
// the registry tool agents use and is one revision. The speaker model downloads only when the person agrees here
// (or in Settings > Storage); the prompt shows its size, host and licence.

import { useState } from "react";
import "./audio.css";
import type { AppError, ProjectView_Serialize } from "./bindings";
import { commands } from "./bridge";
import type { EditResult } from "./edit";
import { refreshSpeakers, setSpeakerTint, speakerTint, useSpeakers } from "./speakers";
import { sizeText } from "./storage/ModelsSection";

export interface SpeakersSectionProps {
  project: ProjectView_Serialize;
  onEdit: (p: EditResult) => void;
  onError?: (e: AppError) => void;
}

export function SpeakersSection({ project, onEdit, onError }: SpeakersSectionProps) {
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
  const identify = (redo = false) => {
    setBusy(true);
    run("identify_speakers", { threshold, redo })
      .then((r) => {
        if (r.status === "error") onError?.(r.error);
      })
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

  return (
    <div className="speakers" data-testid="speakers">
      <h5 className="panel-sub">Speakers</h5>
      {view && !view.model.installed && (
        <p className="muted small" data-testid="speakers-model">
          Speaker detection runs on this computer with a {sizeText(view.model.downloadBytes)} model.{" "}
          <button className="chip-sm" data-testid="speakers-download" onClick={() => setConfirm(true)}>
            Download model…
          </button>
        </p>
      )}
      {confirm && view && (
        <div className="speakers-confirm" role="dialog" aria-label="Download the speaker model" data-testid="speakers-confirm">
          <p>
            Download the speaker model <strong>{view.model.id}</strong> (licence {view.model.licence}), {sizeText(view.model.downloadBytes)} from{" "}
            <span className="mono">{view.model.host}</span>
            {view.model.runtimeInstalled ? "" : ", and the inference runtime"}? Audio never leaves this computer.
          </p>
          <button className="btn primary" data-testid="speakers-download-confirm" onClick={install}>
            Download {sizeText(view.model.downloadBytes)}
          </button>{" "}
          <button className="btn" onClick={() => setConfirm(false)}>
            Not now
          </button>
        </div>
      )}
      <div className="chips-row">
        <button
          className="chip-sm"
          disabled={busy || !media.length || !view?.model.installed}
          data-testid="speakers-identify"
          onClick={() => identify(false)}
          title="Find who speaks when in every media file with sound and match the same person across files."
        >
          {busy ? "Finding speakers…" : "Find speakers"}
        </button>
        <button className="chip-sm" disabled={busy || !speakers.length} data-testid="speakers-redo" onClick={() => identify(true)}>
          Find again
        </button>
        <label className="small" title="Higher finds more speakers in each file.">
          Separation{" "}
          <input
            type="range"
            min={0.2}
            max={0.9}
            step={0.05}
            value={threshold}
            data-testid="speakers-threshold"
            onChange={(e) => setThreshold(Number(e.target.value))}
          />{" "}
          {threshold.toFixed(2)}
        </label>
        <label className="small">
          <input type="checkbox" checked={tint} data-testid="speakers-tint" onChange={(e) => setSpeakerTint(e.target.checked)} /> Tint
          waveforms
        </label>
      </div>
      {speakers.length === 0 && view?.model.installed && (
        <p className="muted panel-note">No speakers yet. Find speakers to label who talks in each file.</p>
      )}
      {speakers.map((s) => (
        <div key={s.id} className="speaker-row" data-testid={`speaker-${s.id}`}>
          <input
            type="color"
            value={s.color}
            aria-label={`Colour of ${s.name}`}
            data-testid={`speaker-color-${s.id}`}
            onChange={(e) => act("update_speaker", { id: s.id, color: e.target.value })}
          />
          <input
            className="speaker-name"
            value={names[s.id] ?? s.name}
            aria-label={`Name of ${s.id}`}
            data-testid={`speaker-name-${s.id}`}
            onChange={(e) => setNames((n) => ({ ...n, [s.id]: e.target.value }))}
            onBlur={() => rename(s.id, s.name)}
            onKeyDown={(e) => {
              if (e.key === "Enter") (e.target as HTMLInputElement).blur();
              if (e.key === "Escape") setNames(({ [s.id]: _, ...rest }) => rest);
            }}
          />
          <span className="muted small">{s.id}</span>
          <button className="chip-sm" data-testid={`speaker-merge-${s.id}`} onClick={() => setMergeFrom(mergeFrom === s.id ? null : s.id)}>
            Merge…
          </button>
          <button className="chip-sm" data-testid={`speaker-split-${s.id}`} onClick={() => setSplitOf(splitOf === s.id ? null : s.id)}>
            Split…
          </button>
          {mergeFrom === s.id && (
            <div className="speaker-pick" data-testid="speaker-merge-pick">
              Merge {s.name} into{" "}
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
            </div>
          )}
          {splitOf === s.id && (
            <div className="speaker-pick" data-testid="speaker-split-pick">
              Split {s.name} in{" "}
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
              {filesOf(s.id).length === 0 && <span className="muted small">no file with this speaker</span>}
            </div>
          )}
        </div>
      ))}
    </div>
  );
}
