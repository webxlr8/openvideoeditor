// Captions panel: auto-captions from clip sound (offline speech recognition, model downloaded on first use), the
// caption style gallery (apply to the selected captions or all of them), and the transcript editor. Every change is
// one revision.

import { useCallback, useEffect, useMemo, useState } from "react";
import type { CaptionJobProgress, CaptionModel, ItemView_Serialize } from "./bindings";
import { commands, events } from "./bridge";
import {
  CAPTION_LANGUAGES,
  CaptionSample,
  type CaptionSegment,
  DEFAULT_CAPTION_PRESET,
  animationLabel,
  behindSubject,
  behindSubjectNote,
  presetLabel,
  retimeSegment,
  useCaptionPresets,
} from "./CaptionsPanelStyles";
import { addItems, firstTrack, itemDetail, snapToFrame, updateItem } from "./edit";
import type { PanelProps } from "./Panels";
import { Icon } from "./icons";
import { fire, runCommand, unlisten } from "./notify";
import { PanelHint } from "./onboarding/PanelHint";
import "./CaptionsPanel.css";
import { AskAssistant } from "./chat/AskAssistant";
import { useT } from "./i18n";

type Job = { stage: string; fraction: number; message: string } | null;

const fmt = (time: number) => {
  const m = Math.floor(time / 60);
  const s = time - m * 60;
  return `${m}:${s.toFixed(1).padStart(4, "0")}`;
};

export function CaptionsPanel({ project, playhead, selection, onEdit, onSelect, onError, onImport }: PanelProps) {
  const t = useT();
  const presets = useCaptionPresets();
  const [models, setModels] = useState<CaptionModel[]>([]);
  const [model, setModel] = useState("base");
  const [language, setLanguage] = useState("auto");
  const [style, setStyle] = useState(DEFAULT_CAPTION_PRESET);
  const [replace, setReplace] = useState(true);
  const [useSelection, setUseSelection] = useState(false);
  const [job, setJob] = useState<Job>(null);
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null);
  const [styleScope, setStyleScope] = useState<"auto" | "all">("auto");
  // Caption building limits (add-speakers-and-caption-tools D4); empty means no limit (characters: 42).
  const [limits, setLimits] = useState<{ words: string; chars: string; lines: string; gap: string; case: string }>({
    words: "",
    chars: "42",
    lines: "2",
    gap: "0.5",
    case: "asWritten",
  });
  // What a limit field asks for: word, character and line counts are whole numbers of at least 1 (anything else is
  // no limit, as the native side reads 0), and the gap is 0–2 s. A negative or fractional count would fail to load
  // as the native side's unsigned number and stop the whole request.
  const num = (k: "words" | "chars" | "lines" | "gap", s: string) => {
    const n = Number(s);
    if (s.trim() === "" || !Number.isFinite(n)) return null;
    if (k === "gap") return Math.min(2, Math.max(0, n));
    return Math.round(n) >= 1 ? Math.round(n) : null;
  };

  const refreshModels = useCallback(() => runCommand(commands.captionModels(), setModels, onError), [onError]);
  useEffect(refreshModels, [refreshModels]);

  useEffect(() => {
    const off = events.captionJobProgress.listen((e) => {
      const p = e.payload as CaptionJobProgress;
      if (!p.done) {
        setJob({ stage: p.stage, fraction: p.fraction ?? 0, message: p.message });
        return;
      }
      setJob(null);
      refreshModels();
      if (p.cancelled) setResult({ ok: false, text: t("captions.stopped") });
      else if (p.error) setResult({ ok: false, text: p.error });
      else if (p.captions != null)
        setResult({
          ok: p.captions > 0,
          text:
            p.captions > 0
              ? t("captions.added", { count: p.captions, language: p.language || "none" })
              : p.message || t("captions.noSpeech"),
        });
      else setResult({ ok: true, text: t("captions.modelReady") });
    });
    return () => unlisten(off);
  }, [refreshModels, t]);

  const captions = useMemo(
    () => project.items.filter((i) => i.kind === "caption").sort((a, b) => (a.start ?? 0) - (b.start ?? 0)),
    [project.items],
  );
  const selectedCaptions = selection.filter((i) => i.kind === "caption");
  const selectedClips = selection.filter((i) => (i.kind === "video" || i.kind === "audio") && i.mediaId);
  const sourceIds = useSelection ? selectedClips.map((i) => i.id) : [];
  const current = models.find((m) => m.id === model);
  const busy = job !== null;
  const hasClips = project.items.some((i) => (i.kind === "video" || i.kind === "audio") && i.mediaId);
  const styleTargets = styleScope === "all" || selectedCaptions.length === 0 ? [] : selectedCaptions.map((i) => i.id);

  const generate = async () => {
    setResult(null);
    const r = await commands.autoCaption({
      itemIds: sourceIds,
      language: language === "auto" ? null : language,
      model,
      presetId: style,
      replace,
      limits: {
        maxWords: num("words", limits.words),
        maxChars: num("chars", limits.chars),
        maxLines: num("lines", limits.lines),
        maxGap: num("gap", limits.gap),
        case: limits.case,
      },
    });
    if (r.status === "error") setResult({ ok: false, text: r.error.message });
    else setJob({ stage: "start", fraction: 0, message: t("captions.starting") });
  };

  const download = async () => {
    setResult(null);
    const r = await commands.downloadCaptionModel(model);
    if (r.status === "error") setResult({ ok: false, text: r.error.message });
    else setJob({ stage: "download", fraction: 0, message: t("captions.startingDownload") });
  };

  const track = firstTrack(project, "caption", "t_captions");
  return (
    <div className="captions-panel">
      {captions.length > 0 && <AskAssistant panel="captions" project={project} selection={selection} />}
      {captions.length === 0 && !busy && (
        <PanelHint
          panel="captions"
          action={hasClips ? t("captions.hintAction") : t("panels.hint.import")}
          onAction={hasClips ? () => fire(generate(), onError) : onImport}
        >
          {t("captions.hint")}
        </PanelHint>
      )}
      <section className="cap-auto" data-testid="caption-auto">
        <h5 className="panel-sub">{t("captions.auto")}</h5>
        <p className="muted panel-note">{t("captions.autoNote")}</p>
        <label className="select-row">
          {t("captions.clips")}
          <select data-testid="caption-source" value={useSelection && selectedClips.length ? "selected" : "main"} onChange={(e) => setUseSelection(e.target.value === "selected")} disabled={busy}>
            <option value="main">{t("captions.mainTrack")}</option>
            <option value="selected" disabled={selectedClips.length === 0}>
              {t("captions.selectedClips", { count: selectedClips.length })}
            </option>
          </select>
        </label>
        <label className="select-row">
          {t("captions.language")}
          <select data-testid="caption-language" value={language} onChange={(e) => setLanguage(e.target.value)} disabled={busy}>
            {CAPTION_LANGUAGES.map(([id, label]) => (
              <option key={id} value={id}>
                {t(label)}
              </option>
            ))}
          </select>
        </label>
        <label className="select-row stacked">
          {t("captions.accuracy")}
          <select data-testid="caption-model" value={model} onChange={(e) => setModel(e.target.value)} disabled={busy}>
            {models.map((m) => (
              <option key={m.id} value={m.id}>
                {t("captions.modelOption", { label: m.label, size: String(m.sizeMb), installed: m.installed ? "yes" : "no" })}
              </option>
            ))}
          </select>
        </label>
        <label className="select-row">
          {t("captions.style")}
          <select data-testid="caption-new-style" value={style} onChange={(e) => setStyle(e.target.value)} disabled={busy}>
            {presets.map((p) => (
              <option key={p.id} value={p.id}>
                {presetLabel(p)}
              </option>
            ))}
          </select>
        </label>
        <div className="cap-limits" data-testid="caption-limits">
          {(
            [
              ["words", "captions.limit.words", "1"],
              ["chars", "captions.limit.chars", "1"],
              ["lines", "captions.limit.lines", "1"],
              ["gap", "captions.limit.gap", "0.1"],
            ] as const
          ).map(([k, label, step]) => (
            <label key={k} className="cap-limit">
              {t(label)}
              <input
                type="number"
                min={k === "gap" ? 0 : 1}
                max={k === "gap" ? 2 : undefined}
                step={step}
                value={limits[k]}
                placeholder={t("captions.limit.none")}
                disabled={busy}
                data-testid={`caption-limit-${k}`}
                onChange={(e) => setLimits((l) => ({ ...l, [k]: e.target.value }))}
                // The field shows the limit that will be used once the person leaves it.
                onBlur={() => setLimits((l) => ({ ...l, [k]: String(num(k, l[k]) ?? "") }))}
              />
            </label>
          ))}
          <label className="cap-limit">
            {t("captions.case")}
            <select data-testid="caption-case" value={limits.case} disabled={busy} onChange={(e) => setLimits((l) => ({ ...l, case: e.target.value }))}>
              <option value="asWritten">{t("captions.case.asWritten")}</option>
              <option value="sentence">{t("captions.case.sentence")}</option>
              <option value="upper">{t("captions.case.upper")}</option>
              <option value="lower">{t("captions.case.lower")}</option>
            </select>
          </label>
        </div>
        <button className={`toggle-row${replace ? " on" : ""}`} role="switch" aria-checked={replace} onClick={() => setReplace(!replace)} disabled={busy} data-testid="caption-replace">
          {t("captions.replace")} <span className="switch" />
        </button>
        {current && !current.installed && !busy && (
          <p className="muted panel-note cap-model-note" data-testid="caption-model-note">
            {t("captions.modelNote", { model: current.label.toLowerCase(), size: String(current.sizeMb) })}{" "}
            <button className="link-btn" onClick={() => fire(download(), onError)} data-testid="caption-download">
              {t("captions.download")}
            </button>
          </p>
        )}
        {busy ? (
          <div className="cap-job" data-testid="caption-progress">
            <div className="cap-progress">
              <div className="cap-progress-bar" style={{ width: `${Math.round(job.fraction * 100)}%` }} />
            </div>
            <div className="cap-job-row">
              <span className="small">{job.message}</span>
              <button className="chip-sm" onClick={() => runCommand(commands.cancelCaptions(), undefined, onError)} data-testid="caption-cancel">
                {t("captions.cancel")}
              </button>
            </div>
          </div>
        ) : (
          <button className="btn wide primary" data-testid="caption-generate" disabled={!hasClips} onClick={() => fire(generate(), onError)}>
            <Icon name="captions" size={15} /> {t("captions.generate")}
          </button>
        )}
        {!hasClips && !busy && <p className="muted panel-note">{t("captions.needClip")}</p>}
        {result && (
          <p className={`panel-note cap-result ${result.ok ? "ok" : "err"}`} data-testid="caption-result">
            {result.text}
          </p>
        )}
      </section>

      <section>
        <div className="cap-head">
          <h5 className="panel-sub">{t("captions.styles")}</h5>
          <div className="chips-row">
            <button className={`chip-sm${styleScope === "auto" && selectedCaptions.length ? " on" : ""}`} aria-pressed={styleScope === "auto" && selectedCaptions.length > 0} disabled={selectedCaptions.length === 0} onClick={() => setStyleScope("auto")}>
              {t("captions.selected", { count: selectedCaptions.length })}
            </button>
            <button className={`chip-sm${styleScope === "all" || selectedCaptions.length === 0 ? " on" : ""}`} aria-pressed={styleScope === "all" || selectedCaptions.length === 0} onClick={() => setStyleScope("all")} data-testid="caption-style-all">
              {t("captions.all")}
            </button>
          </div>
        </div>
        <div className="preset-grid cap-styles">
          {presets.map((p) => (
            <button
              key={p.id}
              className="preset-card"
              data-testid={`caption-style-${p.id}`}
              disabled={captions.length === 0}
              title={t("captions.styleTitle", {
                name: p.label,
                animation: animationLabel(p.animation),
                position: p.position,
                behind: behindSubject(p) ? "yes" : "no",
              })}
              onClick={() => {
                setStyle(p.id);
                onEdit(commands.applyCaptionStyle(p.id, styleTargets));
              }}
            >
              <span className="preset-preview cap-preview" data-pos={p.position}>
                <CaptionSample preset={p} aspect={project.aspectRatio} />
              </span>
              <span className="preset-label">
                {p.label}
                <em>{animationLabel(p.animation)}</em>
                {behindSubject(p) && (
                  <em className="cap-style-caveat" data-testid="cap-style-caveat">
                    {behindSubjectNote()}
                  </em>
                )}
              </span>
            </button>
          ))}
        </div>
      </section>

      <section>
        <div className="cap-head">
          <h5 className="panel-sub">{t("captions.files")}</h5>
          <div className="chips-row">
            <button
              className="chip-sm"
              data-testid="caption-import"
              onClick={() => {
                commands
                  .importSubtitlesFile(null)
                  .then((r) => {
                    if (r.status === "error") onError?.(r.error);
                    else if (r.data) onEdit(Promise.resolve({ status: "ok", data: r.data }));
                  })
                  .catch(() => undefined);
              }}
            >
              {t("captions.import")}
            </button>
            {(["srt", "vtt"] as const).map((f) => (
              <button
                key={f}
                className="chip-sm"
                data-testid={`caption-export-${f}`}
                disabled={captions.length === 0}
                onClick={() => {
                  commands
                    .exportSubtitlesFile(f, null, f === "vtt")
                    .then((r) => {
                      if (r.status === "error") onError?.(r.error);
                      else if (r.data) setResult({ ok: true, text: t("captions.saved", { path: r.data }) });
                    })
                    .catch(() => undefined);
                }}
              >
                {t("captions.export", { format: f.toUpperCase() })}
              </button>
            ))}
          </div>
        </div>
        <div className="cap-head">
          <h5 className="panel-sub">{t("captions.transcript")}</h5>
          <button
            className="chip-sm"
            data-testid="caption-add"
            disabled={!track}
            onClick={() =>
              track &&
              onEdit(
                addItems(
                  [
                    {
                      trackId: track,
                      type: "caption",
                      startTime: snapToFrame(playhead),
                      endTime: snapToFrame(playhead + 3),
                      name: t("clipKind.caption"),
                      captionText: t("captions.newText"),
                      captionSegments: [{ id: "s1", text: t("captions.newText"), startTime: 0, endTime: 3 }],
                      captionPresetId: style,
                    },
                  ],
                  "add caption",
                ),
              )
            }
          >
            <Icon name="plus" size={13} /> {t("captions.addAtPlayhead")}
          </button>
        </div>
        {captions.length === 0 && <p className="muted panel-note">{t("captions.empty")}</p>}
        <div className="cap-transcript" data-testid="caption-transcript">
          {captions.map((c) => (
            <TranscriptRow key={c.id} item={c} selected={selection.some((s) => s.id === c.id)} onSelect={() => onSelect(c)} onEdit={onEdit} />
          ))}
        </div>
      </section>
    </div>
  );
}

function TranscriptRow({ item, selected, onSelect, onEdit }: { item: ItemView_Serialize; selected: boolean; onSelect: () => void; onEdit: PanelProps["onEdit"] }) {
  const t = useT();
  // The text being typed; null shows the caption's own text.
  const [draft, setDraft] = useState<string | null>(null);
  const text = draft ?? item.text ?? "";
  const commit = async (typed: string | null) => {
    setDraft(null);
    const next = (typed ?? "").replace(/\s+/g, " ").trim();
    if (typed === null || next === (item.text ?? "").trim() || !next) return;
    const d = await itemDetail(item.id);
    const segs = (Array.isArray(d?.captionSegments) ? d.captionSegments : []) as CaptionSegment[];
    // One segment per auto caption: the whole text goes into it, re-timed. Several typed lines: replace the text only.
    const segments = segs.length === 1 ? [retimeSegment(segs[0], next)] : segs.length === 0 ? [{ id: "s1", text: next, startTime: 0, endTime: (item.end ?? 0) - (item.start ?? 0) }] : null;
    onEdit(updateItem(item.id, segments ? { captionText: next, captionSegments: segments } : { captionText: next }, [], "edit caption text"));
  };
  return (
    <div className={`cap-line${selected ? " on" : ""}`} data-testid="caption-line">
      <button className="cap-time" onClick={onSelect} title={t("captions.openInInspector")}>
        {fmt(item.start ?? 0)}
      </button>
      <textarea
        rows={1}
        aria-label={t("captions.lineAt", { time: fmt(item.start ?? 0) })}
        value={text}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => fire(commit(draft))}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            (e.target as HTMLTextAreaElement).blur();
          }
          if (e.key === "Escape") fire(commit(null));
          e.stopPropagation();
        }}
      />
    </div>
  );
}
