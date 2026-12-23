// The Audio panel's Duck popover: lower the music under the dialogue. The result is volume keyframes on the music
// clips (visible on their gain lines, editable, one undo step). Preview says what would change first.

import { useState } from "react";
import "./audio.css";
import type { DuckPreview, DuckRequest, ProjectView_Serialize } from "./bindings";
import { commands } from "./bridge";
import type { EditResult } from "./edit";
import { useT } from "./i18n";
import { tRich } from "./i18n/rich";

export interface DuckPopoverProps {
  project: ProjectView_Serialize;
  onEdit: (p: EditResult) => void;
  onClose: () => void;
}

/** Tracks that hold clips with sound, for the two pickers. */
function soundTracks(p: ProjectView_Serialize) {
  return p.tracks.filter((t) => p.items.some((i) => i.trackId === t.id && (i.kind === "audio" || i.kind === "video") && i.mediaId));
}

export function DuckPopover({ project, onEdit, onClose }: DuckPopoverProps) {
  const t = useT();
  const tracks = soundTracks(project);
  const firstAudio = tracks.find((t) => t.kind === "audio")?.id ?? tracks[0]?.id ?? "";
  const firstOther = tracks.find((t) => t.id !== firstAudio)?.id ?? "";
  const [music, setMusic] = useState(firstAudio);
  const [under, setUnder] = useState(firstOther);
  const [depth, setDepth] = useState(-12);
  const [attack, setAttack] = useState(0.2);
  const [release, setRelease] = useState(0.4);
  const [hold, setHold] = useState(0.5);
  const [source, setSource] = useState("auto");
  // The preview is of the settings it was made with: once they change it no longer says what Duck would do.
  const [previewed, setPreviewed] = useState<{ of: string; preview: DuckPreview } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const request = (): DuckRequest => ({ music: [music], under: [under], depth, attack, release, hold, source, mode: "replace" });
  const asked = JSON.stringify(request());
  const preview = previewed?.of === asked ? previewed.preview : null;
  const ready = !!music && !!under && music !== under;
  // Where the focus was when the popover opened (its button): Escape closes the popover and puts the focus back.
  const [before] = useState(() => (document.activeElement instanceof HTMLElement ? document.activeElement : null));

  const runPreview = async () => {
    setError(null);
    setPreviewed(null);
    const r = await commands.duckPreview(request());
    if (r.status === "ok") setPreviewed({ of: asked, preview: r.data });
    else setError(r.error.message);
  };

  const duck = async () => {
    setError(null);
    const p = commands.duckAudio(request());
    onEdit(p);
    const r = await p;
    if (r.status === "ok") onClose();
    else setError(r.error.message);
  };

  const num = (v: string, d: number) => {
    const n = Number(v);
    return Number.isFinite(n) ? Math.min(10, Math.max(0, n)) : d;
  };

  return (
    <div
      className="duck-popover"
      data-testid="duck-popover"
      role="dialog"
      aria-label={t("duck.label")}
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        // Escape here closes the popover only, not the editor's selection behind it.
        e.stopPropagation();
        onClose();
        before?.focus({ preventScroll: true });
      }}
    >
      <label className="duck-row">
        <span>{t("duck.lower")}</span>
        <select value={music} onChange={(e) => setMusic(e.target.value)} data-testid="duck-music">
          {tracks.map((k) => (
            <option key={k.id} value={k.id}>
              {k.name}
            </option>
          ))}
        </select>
      </label>
      <label className="duck-row">
        <span>{t("duck.under")}</span>
        <select value={under} onChange={(e) => setUnder(e.target.value)} data-testid="duck-under">
          <option value="">{t("duck.chooseDialogue")}</option>
          {tracks.map((k) => (
            <option key={k.id} value={k.id}>
              {k.name}
            </option>
          ))}
        </select>
      </label>
      <label className="duck-row">
        <span>{t("duck.by")}</span>
        <input type="range" min={-30} max={-3} step={1} value={depth} onChange={(e) => setDepth(Number(e.target.value))} data-testid="duck-depth" />
        <output data-testid="duck-depth-value">{t("duck.depth", { depth: String(depth) })}</output>
      </label>
      <div className="duck-row duck-times">
        <label>
          {tRich("duck.attack", {
            input: <input type="number" min={0} max={10} step={0.05} value={attack} onChange={(e) => setAttack(num(e.target.value, 0.2))} data-testid="duck-attack" />,
          })}
        </label>
        <label>
          {tRich("duck.release", {
            input: <input type="number" min={0} max={10} step={0.05} value={release} onChange={(e) => setRelease(num(e.target.value, 0.4))} data-testid="duck-release" />,
          })}
        </label>
        <label>
          {tRich("duck.hold", {
            input: <input type="number" min={0} max={10} step={0.1} value={hold} onChange={(e) => setHold(num(e.target.value, 0.5))} data-testid="duck-hold" />,
          })}
        </label>
      </div>
      <label className="duck-row">
        <span>{t("duck.speech")}</span>
        <select value={source} onChange={(e) => setSource(e.target.value)} data-testid="duck-source">
          <option value="auto">{t("duck.source.auto")}</option>
          <option value="transcript">{t("duck.source.transcript")}</option>
          <option value="level">{t("duck.source.level")}</option>
        </select>
      </label>
      {preview && (
        <p className="small" data-testid="duck-preview">
          {t("duck.preview", {
            lines: preview.lines,
            source: preview.source,
            keyframes: String(preview.keyframes),
            clips: preview.musicItems,
          })}
        </p>
      )}
      {error && (
        <p className="small error-text" role="alert" data-testid="duck-error">
          {error}
        </p>
      )}
      <div className="duck-actions">
        <button className="chip-sm" onClick={onClose}>
          {t("duck.cancel")}
        </button>
        <button className="chip-sm" disabled={!ready} onClick={() => {
            runPreview().catch(() => undefined);
          }} data-testid="duck-preview-run">
          {t("duck.previewRun")}
        </button>
        <button className="chip-sm primary" disabled={!ready} onClick={() => {
            duck().catch(() => undefined);
          }} data-testid="duck-apply">
          {t("duck.apply")}
        </button>
      </div>
    </div>
  );
}
