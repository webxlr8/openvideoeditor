// Left-rail tool panels: Text, Transitions, Effects, Audio, Layout, Exports (Captions: CaptionsPanel.tsx). Each action is one
// revision.

import { useEffect, useState } from "react";
import type {
  AppError,
  ExportJobView,
  ItemView_Serialize,
  ProjectView_Serialize,
} from "./bindings";
import { commands } from "./bridge";
import {
  ASPECTS,
  type EditResult,
  type Fields,
  LOOK_PRESETS,
  TEXT_PRESETS,
  addItems,
  firstTrack,
  itemDetail,
  nextAdjacent,
  updateItem,
  updateItems,
  snapToFrame,
} from "./edit";
import {
  type EffectSpec,
  EASING_LABEL,
  GROUP_LABEL,
  type TransitionSpec,
  effectStack,
  newEffect,
  splitTransition,
  useCatalog,
  usePreview,
} from "./fx";
import { DuckPopover } from "./DuckPopover";
import { SpeakersSection } from "./SpeakersSection";
import { Icon } from "./icons";
import { fire, runCommand } from "./notify";
import { PanelHint, selectFirst } from "./onboarding/PanelHint";
import { TextAnimationPicker } from "./Motion";
import {
  fmtSeconds,
  jobActive,
  openExport,
  useExportJobs,
} from "./ExportDialog";
import "./export.css";
import { AskAssistant } from "./chat/AskAssistant";
import { type MessageKey, useT } from "./i18n";

export interface PanelProps {
  project: ProjectView_Serialize;
  /** Timeline time of the playhead, seconds. */
  playhead: number;
  /** Selected items, primary last. */
  selection: ItemView_Serialize[];
  onEdit: (p: EditResult) => void;
  onSelect: (item: ItemView_Serialize) => void;
  /** Shows an error toast. */
  onError?: (e: AppError) => void;
  /** Opens the import dialog (what an empty panel offers in a project without media). */
  onImport?: () => void;
  /** Selects an item and keeps this panel open (`onSelect` shows the item's properties in its place). */
  onPick?: (item: ItemView_Serialize) => void;
  /** Moves the playhead to a timeline time (seconds). */
  onSeek?: (seconds: number) => void;
}

const round = (t: number) => snapToFrame(t);
const visual = (i: ItemView_Serialize) =>
  i.kind === "video" || i.kind === "image";

function Empty({ children }: { children: React.ReactNode }) {
  return <p className="muted panel-note">{children}</p>;
}

export function TextPanel({
  project,
  playhead,
  selection,
  onEdit,
}: PanelProps) {
  const t = useT();
  const [q, setQ] = useState("");
  const track = firstTrack(project, "video", "t_text");
  const presets = TEXT_PRESETS.filter((p) =>
    p.label.toLowerCase().includes(q.toLowerCase()),
  );
  const texts = selection.filter((i) => i.kind === "text");
  const primaryId = texts[texts.length - 1]?.id;
  const [animation, setAnimation] = useState<unknown>(undefined);
  useEffect(() => {
    let live = true;
    if (primaryId)
      fire(
        itemDetail(primaryId).then((d) => {
          if (live) setAnimation(d?.textAnimation);
        }),
      );
    return () => {
      live = false;
    };
  }, [primaryId, project.rev]);
  const first = TEXT_PRESETS[0];
  return (
    <>
      {track && !project.items.some((i) => i.kind === "text") && (
        <PanelHint
          panel="text"
          action={t("panels.text.hintAction")}
          onAction={() =>
            onEdit(
              addItems(
                [
                  {
                    trackId: track,
                    type: "text",
                    startTime: round(playhead),
                    endTime: round(playhead + first.duration),
                    name: first.label,
                    ...first.fields,
                  },
                ],
                `add ${first.label.toLowerCase()}`,
              ),
            )
          }
        >
          {t("panels.text.hint")}
        </PanelHint>
      )}
      <h5 className="panel-sub">
        {t("panels.text.animation", { count: texts.length })}
      </h5>
      {texts.length === 0 ? (
        <Empty>{t("panels.text.selectTitle")}</Empty>
      ) : (
        <TextAnimationPicker
          targets={texts.map((x) => ({ id: x.id, textAnimation: animation }))}
          onEdit={onEdit}
        />
      )}
      <div className="panel-search">
        <label className="search">
          <Icon name="search" size={15} />
          <input
            placeholder={t("panels.text.findStyle")}
            value={q}
            onChange={(e) => setQ(e.target.value)}
          />
        </label>
      </div>
      <h5 className="panel-sub">{t("panels.text.titles")}</h5>
      <div className="preset-grid">
        {presets.map((p) => (
          <button
            key={p.id}
            className="preset-card text-preset"
            data-testid={`text-preset-${p.id}`}
            disabled={!track}
            onClick={() =>
              track &&
              onEdit(
                addItems(
                  [
                    {
                      trackId: track,
                      type: "text",
                      startTime: round(playhead),
                      endTime: round(playhead + p.duration),
                      name: p.label,
                      ...p.fields,
                    },
                  ],
                  `add ${p.label.toLowerCase()}`,
                ),
              )
            }
          >
            <span className="preset-preview" style={p.style}>
              {p.sample}
            </span>
            <span className="preset-label">{p.label}</span>
          </button>
        ))}
      </div>
    </>
  );
}

export function TransitionsPanel({
  project,
  selection,
  onEdit,
  onSelect,
  onPick = onSelect,
  onImport,
}: PanelProps) {
  const t = useT();
  const catalog = useCatalog();
  const [duration, setDuration] = useState(0.5);
  const [easing, setEasing] = useState("ease-in-out");
  const [direction, setDirection] = useState("left");
  const item = selection[selection.length - 1];
  const next = item ? nextAdjacent(project, item) : undefined;
  const apply = (spec: TransitionSpec | null, where: "in" | "out" | "between") => {
    if (!item) return;
    const value = spec
      ? {
          type: spec.id,
          duration,
          easing,
          ...(spec.directional ? { direction } : {}),
        }
      : null;
    const set = (id: string, key: string) =>
      value
        ? updateItem(id, { [key]: value }, [], "transition")
        : updateItem(id, {}, [key], "remove transition");
    if (where === "between" && next) {
      const edits = [
        { id: item.id, unset: ["transitionOut"] },
        value
          ? { id: next.id, set: { transitionIn: value } }
          : { id: next.id, unset: ["transitionIn"] },
      ];
      onEdit(
        updateItems(
          edits,
          value ? "transition between clips" : "remove transition",
        ),
      );
    } else
      onEdit(set(item.id, where === "in" ? "transitionIn" : "transitionOut"));
  };
  const actions = (spec: TransitionSpec | null) => (
    <div className="card-actions">
      <button
        className="chip-sm"
        disabled={!item}
        title={t("panels.transitions.inTitle")}
        onClick={() => apply(spec, "in")}
      >
        {t("panels.transitions.in")}
      </button>
      <button
        className="chip-sm"
        disabled={!item}
        title={t("panels.transitions.outTitle")}
        onClick={() => apply(spec, "out")}
      >
        {t("panels.transitions.out")}
      </button>
      <button
        className="chip-sm"
        disabled={!next}
        title={t("panels.transitions.joinTitle")}
        data-testid={`transition-${spec?.id ?? "none"}-between`}
        onClick={() => apply(spec, "between")}
      >
        {t("panels.transitions.join")}
      </button>
    </div>
  );
  return (
    <>
      {!item && (
        <PanelHint
          panel="transitions"
          {...selectFirst(project, visual, onPick, onImport)}
        >
          {t("panels.transitions.hint")}
        </PanelHint>
      )}
      <label className="slider panel-slider">
        <span className="slider-label">{t("panels.transitions.duration")}</span>
        <input
          type="range"
          min={0.1}
          max={3}
          step={0.1}
          value={duration}
          data-testid="transition-duration"
          onChange={(e) => setDuration(Number(e.target.value))}
        />
        <span className="slider-value">{duration.toFixed(1)}s</span>
      </label>
      <label className="select-row">
        <span>{t("panels.transitions.easing")}</span>
        <select
          value={easing}
          data-testid="transition-easing"
          onChange={(e) => setEasing(e.target.value)}
        >
          {(
            catalog?.easings ?? ["linear", "ease-in", "ease-out", "ease-in-out"]
          ).map((x) => (
            <option key={x} value={x}>
              {EASING_LABEL[x] ? t(EASING_LABEL[x]) : x}
            </option>
          ))}
        </select>
      </label>
      <div
        className="chips-row"
        role="group"
        aria-label={t("panels.transitions.directionLabel")}
      >
        <span className="muted small">{t("panels.transitions.direction")}</span>
        {(catalog?.directions ?? []).map((d) => (
          <button
            key={d}
            className={`chip-sm${direction === d ? " on" : ""}`}
            data-testid={`transition-dir-${d}`}
            onClick={() => setDirection(d)}
          >
            {t("panels.transitions.directionName", { arrow: DIR_ARROW[d] ?? "", direction: d })}
          </button>
        ))}
      </div>
      {!catalog && <Empty>{t("panels.transitions.loading")}</Empty>}
      <div className="preset-grid">
        <div
          className="preset-card transition-card"
          data-testid="transition-none"
        >
          <span className="preset-preview transition-swatch tr-none" />
          <span className="preset-label">{t("panels.transitions.none")}</span>
          {actions(null)}
        </div>
        {catalog?.transitions.map((spec) => (
          <div
            key={spec.id}
            className="preset-card transition-card"
            data-testid={`transition-${spec.id}`}
          >
            <span
              className={`preset-preview transition-swatch tr-${splitTransition(spec.id).base}${spec.directional || /-(left|right|up|down)$/.test(spec.id) ? ` dir-${splitTransition(spec.id, direction).direction}` : ""}`}
            />
            <span className="preset-label">
              {spec.label}
              {spec.audioOnly && <em className="muted small"> {t("panels.transitions.sound")}</em>}
            </span>
            {actions(spec)}
          </div>
        ))}
      </div>
    </>
  );
}

const DIR_ARROW: Record<string, string> = {
  left: "←",
  right: "→",
  up: "↑",
  down: "↓",
};

function FxCard({
  spec,
  onClip,
  onLayer,
  canClip,
  canLayer,
}: {
  spec: EffectSpec;
  onClip: () => void;
  onLayer: () => void;
  canClip: boolean;
  canLayer: boolean;
}) {
  const t = useT();
  const url = usePreview("effect", spec.id);
  return (
    <div className="preset-card fx-card" data-testid={`effect-${spec.id}`}>
      <button
        className="preset-preview fx-preview"
        title={
          spec.group === "background"
            ? t("panels.effects.addBackground")
            : t("panels.effects.addEffect")
        }
        disabled={!canLayer}
        data-testid={`effect-${spec.id}-layer`}
        onClick={onLayer}
      >
        {url ? <img src={url} alt="" /> : null}
      </button>
      <span className="preset-label">{spec.label}</span>
      <div className="card-actions">
        <button
          className="chip-sm"
          disabled={!canClip}
          data-testid={`effect-${spec.id}-clip`}
          onClick={onClip}
        >
          {t("panels.effects.onClip")}
        </button>
      </div>
    </div>
  );
}

function LutCard({
  id,
  label,
  onClip,
  onLayer,
  canClip,
  canLayer,
}: {
  id: string;
  label: string;
  onClip: () => void;
  onLayer: () => void;
  canClip: boolean;
  canLayer: boolean;
}) {
  const t = useT();
  const url = usePreview("lut", id);
  return (
    <div className="preset-card" data-testid={`lut-look-${id}`}>
      <button
        className="preset-preview fx-preview"
        title={t("panels.effects.addAdjustment")}
        disabled={!canLayer}
        data-testid={`lut-look-${id}-layer`}
        onClick={onLayer}
      >
        {url ? <img src={url} alt="" /> : null}
      </button>
      <span className="preset-label">{label}</span>
      <div className="card-actions">
        <button
          className="chip-sm"
          disabled={!canClip}
          data-testid={`lut-look-${id}-clip`}
          onClick={onClip}
        >
          {t("panels.effects.onClip")}
        </button>
      </div>
    </div>
  );
}

/** Edits each target's current fields (fetched fresh, so stacks and grades are extended, not replaced). */
async function mergeEach(
  ids: string[],
  f: (d: Fields) => Fields,
  summary: string,
) {
  const details = await Promise.all(ids.map((id) => itemDetail(id)));
  return updateItems(
    ids.map((id, i) => ({ id, set: f(details[i] ?? {}) })),
    summary,
  );
}

export function EffectsPanel({
  project,
  playhead,
  selection,
  onEdit,
  onSelect,
  onPick = onSelect,
  onImport,
}: PanelProps) {
  const t = useT();
  const catalog = useCatalog();
  const [query, setQuery] = useState("");
  const targets = selection.filter(visual);
  const track =
    project.tracks.find((k) => k.kind === "adjustment")?.id ??
    firstTrack(project, "video", "t_overlay");
  const span = selection.length
    ? {
        start: Math.min(...selection.map((s) => s.start ?? 0)),
        end: Math.max(...selection.map((s) => s.end ?? 0)),
      }
    : { start: playhead, end: playhead + 5 };
  const ids = targets.map((x) => x.id);
  const layer = (fields: Fields, summary: string) =>
    track &&
    onEdit(
      addItems(
        [
          {
            trackId: track,
            startTime: round(span.start),
            endTime: round(span.end),
            ...fields,
          },
        ],
        summary,
      ),
    );
  const q = query.trim().toLowerCase();
  const effects = (catalog?.effects ?? []).filter(
    (e) => !q || e.label.toLowerCase().includes(q) || e.id.includes(q),
  );
  return (
    <>
      {selection.length > 0 && <AskAssistant panel="effects" project={project} selection={selection} />}
      {selection.length === 0 && (
        <PanelHint
          panel="effects"
          {...selectFirst(project, visual, onPick, onImport)}
        >
          {t("panels.effects.hint")}
        </PanelHint>
      )}
      <p className="muted panel-note">
        {selection.length ? t("panels.effects.noteSelection") : t("panels.effects.notePlayhead")}
      </p>
      <input
        className="search-field"
        placeholder={t("panels.effects.search")}
        value={query}
        data-testid="effects-search"
        onChange={(e) => setQuery(e.target.value)}
        onKeyDown={(e) => e.stopPropagation()}
      />
      {!q && (
        <>
          <h5 className="panel-sub">{t("panels.effects.looks")}</h5>
          <div className="preset-grid">
            {LOOK_PRESETS.map((l) => (
              <div
                key={l.id}
                className="preset-card"
                data-testid={`look-${l.id}`}
              >
                <button
                  className="preset-preview look-swatch"
                  style={{ background: l.swatch }}
                  title={t("panels.effects.addAdjustment")}
                  disabled={!track}
                  data-testid={`look-${l.id}-layer`}
                  onClick={() =>
                    layer(
                      {
                        type: "adjustment",
                        name: l.label,
                        adjustmentKind: "grade",
                        colorGrading: l.grading,
                      },
                      `add ${l.label.toLowerCase()} look`,
                    )
                  }
                />
                <span className="preset-label">{l.label}</span>
                <div className="card-actions">
                  <button
                    className="chip-sm"
                    disabled={targets.length === 0}
                    data-testid={`look-${l.id}-clip`}
                    onClick={() =>
                      onEdit(
                        updateItems(
                          targets.map((x) => ({
                            id: x.id,
                            set: { colorGrading: l.grading },
                          })),
                          `${l.label.toLowerCase()} look`,
                        ),
                      )
                    }
                  >
                    {t("panels.effects.onClip")}
                  </button>
                </div>
              </div>
            ))}
            {catalog?.luts.map((l) => (
              <LutCard
                key={l.id}
                id={l.id}
                label={t("panels.effects.lutName", { name: l.label })}
                canClip={targets.length > 0}
                canLayer={!!track}
                onLayer={() =>
                  layer(
                    {
                      type: "adjustment",
                      name: `${l.label} look`,
                      adjustmentKind: "lut",
                      lutPresetId: l.id,
                      lutIntensity: 1,
                    },
                    `add ${l.label.toLowerCase()} LUT`,
                  )
                }
                onClip={() =>
                  onEdit(
                    mergeEach(
                      ids,
                      (d) => {
                        const g = (
                          d.colorGrade && typeof d.colorGrade === "object"
                            ? d.colorGrade
                            : {}
                        ) as Fields;
                        return {
                          colorGrade: {
                            ...g,
                            lut: { intensity: 1, stage: "look", preset: l.id },
                          },
                        };
                      },
                      `${l.label.toLowerCase()} LUT`,
                    ),
                  )
                }
              />
            ))}
          </div>
        </>
      )}
      {!catalog && <Empty>{t("panels.effects.loading")}</Empty>}
      {(["key", "stylize", "distort", "background"] as const).map((g) => {
        const list = effects.filter((e) => e.group === g);
        if (!list.length) return null;
        return (
          <div key={g}>
            <h5 className="panel-sub">{t(GROUP_LABEL[g])}</h5>
            <div className="preset-grid">
              {list.map((e) => (
                <FxCard
                  key={e.id}
                  spec={e}
                  canClip={targets.length > 0}
                  canLayer={!!track}
                  onLayer={() =>
                    layer(
                      {
                        type: "shader",
                        name: e.label,
                        shaderComposition: {
                          template: e.id,
                          params: {},
                          amount: 100,
                          region: "all",
                        },
                      },
                      `add ${e.label.toLowerCase()} layer`,
                    )
                  }
                  onClip={() =>
                    onEdit(
                      mergeEach(
                        ids,
                        (d) => ({ effects: [...effectStack(d), newEffect(e)] }),
                        `add ${e.label.toLowerCase()}`,
                      ),
                    )
                  }
                />
              ))}
            </div>
          </div>
        );
      })}
    </>
  );
}

export function AudioPanel({
  project,
  selection,
  onEdit,
  onSelect,
  onPick = onSelect,
  onImport,
  onError,
}: PanelProps) {
  const t = useT();
  const sound = selection.filter(
    (i) => i.kind === "video" || i.kind === "audio",
  );
  const all = project.items.filter(
    (i) => i.kind === "video" || i.kind === "audio",
  );
  const music = project.items.filter((i) => i.kind === "audio");
  const [ducking, setDucking] = useState(false);
  const fade = (key: "audioFadeIn" | "audioFadeOut", d: number) =>
    onEdit(
      updateItems(
        sound.map((s) => ({ id: s.id, set: { [key]: { duration: d } } })),
        key === "audioFadeIn" ? "fade in" : "fade out",
      ),
    );
  return (
    <>
      {all.length > 0 && <AskAssistant panel="audio" project={project} selection={sound} />}
      <h5 className="panel-sub">
        {t("panels.audio.selected", { count: sound.length })}
      </h5>
      {sound.length === 0 && (
        <PanelHint
          panel="audio"
          {...selectFirst(
            project,
            (i) => i.kind === "video" || i.kind === "audio",
            onPick,
            onImport,
          )}
        >
          {t("panels.audio.hint")}
        </PanelHint>
      )}
      <div className="chips-row">
        <button
          className="chip-sm"
          disabled={!sound.length}
          data-testid="audio-fade-in"
          onClick={() => fade("audioFadeIn", 1)}
        >
          {t("panels.audio.fadeIn")}
        </button>
        <button
          className="chip-sm"
          disabled={!sound.length}
          data-testid="audio-fade-out"
          onClick={() => fade("audioFadeOut", 1)}
        >
          {t("panels.audio.fadeOut")}
        </button>
        <button
          className="chip-sm"
          disabled={!sound.length}
          onClick={() =>
            onEdit(
              updateItems(
                sound.map((s) => ({
                  id: s.id,
                  unset: ["audioFadeIn", "audioFadeOut"],
                })),
                "no fades",
              ),
            )
          }
        >
          {t("panels.audio.noFades")}
        </button>
        <button
          className="chip-sm"
          disabled={!sound.length}
          onClick={() =>
            onEdit(
              updateItems(
                sound.map((s) => ({ id: s.id, set: { muted: !s.muted } })),
                "toggle mute",
              ),
            )
          }
        >
          {t("panels.audio.mute")}
        </button>
      </div>
      <h5 className="panel-sub">{t("panels.audio.mix")}</h5>
      <div className="chips-row">
        <button
          className="chip-sm"
          disabled={!all.length}
          data-testid="audio-normalize"
          title={t("panels.audio.resetTitle")}
          onClick={() =>
            onEdit(
              updateItems(
                all.map((s) => ({
                  id: s.id,
                  set: { volume: 100 },
                  unset: ["muted"],
                })),
                "reset volumes",
              ),
            )
          }
        >
          {t("panels.audio.reset")}
        </button>
        <button
          className="chip-sm"
          disabled={!music.length}
          data-testid="audio-duck"
          title={t("panels.audio.lowerTitle")}
          onClick={() =>
            onEdit(
              updateItems(
                music.map((s) => ({ id: s.id, set: { volume: 30 } })),
                "lower music to 30%",
              ),
            )
          }
        >
          {t("panels.audio.lower")}
        </button>
        <button
          className="chip-sm"
          disabled={!all.length}
          data-testid="audio-duck-open"
          aria-expanded={ducking}
          title={t("panels.audio.duckTitle")}
          onClick={() => setDucking((d) => !d)}
        >
          {t("panels.audio.duck")}
        </button>
      </div>
      {ducking && <DuckPopover project={project} onEdit={onEdit} onClose={() => setDucking(false)} />}
      <SpeakersSection project={project} onEdit={onEdit} onError={onError} />
      <h5 className="panel-sub">{t("panels.audio.clips")}</h5>
      {music.length === 0 && (
        <Empty>{t("panels.audio.noClips")}</Empty>
      )}
      {music.map((m) => (
        <button key={m.id} className="list-row" onClick={() => onSelect(m)}>
          <Icon name="audio" size={13} /> {m.name}
          <span className="muted small">
            {" "}
            {((m.end ?? 0) - (m.start ?? 0)).toFixed(1)}s
          </span>
        </button>
      ))}
    </>
  );
}

const PLACEMENTS: {
  id: string;
  /** English, for the revision summary. */
  label: string;
  key: MessageKey;
  set: Fields;
  unset: string[];
}[] = [
  {
    id: "fill",
    label: "Fill frame",
    key: "panels.layout.place.fill",
    set: { autoReframe: true },
    unset: ["transform"],
  },
  {
    id: "fit",
    label: "Fit inside",
    key: "panels.layout.place.fit",
    set: { autoReframe: false },
    unset: ["transform"],
  },
  {
    id: "pip-br",
    label: "Corner (bottom right)",
    key: "panels.layout.place.pipBr",
    set: { autoReframe: false, transform: { x: 560, y: 300, scale: 0.3 } },
    unset: [],
  },
  {
    id: "pip-tl",
    label: "Corner (top left)",
    key: "panels.layout.place.pipTl",
    set: { autoReframe: false, transform: { x: -560, y: -300, scale: 0.3 } },
    unset: [],
  },
  {
    id: "left-half",
    label: "Left half",
    key: "panels.layout.place.leftHalf",
    set: { autoReframe: false, transform: { x: -480, scale: 0.5 } },
    unset: [],
  },
  {
    id: "right-half",
    label: "Right half",
    key: "panels.layout.place.rightHalf",
    set: { autoReframe: false, transform: { x: 480, scale: 0.5 } },
    unset: [],
  },
];

export function LayoutPanel({
  project,
  selection,
  onEdit,
  onSelect,
  onPick = onSelect,
  onImport,
}: PanelProps) {
  const t = useT();
  const catalog = useCatalog();
  const targets = selection.filter((i) => visual(i) || i.kind === "text");
  return (
    <>
      {targets.length === 0 && (
        <PanelHint
          panel="layout"
          {...selectFirst(project, visual, onPick, onImport)}
        >
          {t("panels.layout.hint")}
        </PanelHint>
      )}
      <h5 className="panel-sub">{t("panels.layout.frame")}</h5>
      <div className="aspect-grid">
        {ASPECTS.map((a) => {
          const [w, h] = a.id.split(":").map(Number);
          return (
            <button
              key={a.id}
              className={`aspect-card${project.aspectRatio === a.id ? " on" : ""}`}
              data-testid={`aspect-${a.id.replace(":", "x")}`}
              onClick={() => onEdit(commands.setAspectRatio(a.id))}
            >
              <span
                className="aspect-shape"
                style={{ aspectRatio: `${w} / ${h}` }}
              />
              <strong>{a.id}</strong>
              <span className="muted small">{a.label}</span>
            </button>
          );
        })}
      </div>
      <h5 className="panel-sub">
        {t("panels.layout.layouts", { count: targets.length })}
      </h5>
      <p className="muted panel-note">
        {t("panels.layout.note")}
      </p>
      <div className="layout-grid">
        {(catalog?.layouts ?? []).map((l) => (
          <button
            key={l.id}
            className="layout-card"
            title={l.label}
            disabled={!targets.length}
            data-testid={`layout-${l.id}`}
            onClick={() => {
              const ordered = [...targets].sort(
                (a, b) =>
                  (a.start ?? 0) - (b.start ?? 0) ||
                  a.trackId.localeCompare(b.trackId),
              );
              onEdit(
                updateItems(
                  ordered.map((x, i) => ({
                    id: x.id,
                    set: { layout: { preset: l.id, slot: i % l.slots.length } },
                    unset: ["transform"],
                  })),
                  `${l.label.toLowerCase()} layout`,
                ),
              );
            }}
          >
            <svg viewBox="0 0 160 90" className="layout-shape">
              {l.slots.map((s, i) => (
                <rect
                  key={i}
                  x={s[0] * 160 + 2}
                  y={s[1] * 90 + 2}
                  width={Math.max(1, s[2] * 160 - 4)}
                  height={Math.max(1, s[3] * 90 - 4)}
                  rx={3}
                />
              ))}
            </svg>
            <span className="small">{l.label}</span>
          </button>
        ))}
      </div>
      <div className="chips-row">
        <button
          className="chip-sm"
          disabled={!targets.length}
          data-testid="layout-none"
          onClick={() =>
            onEdit(
              updateItems(
                targets.map((x) => ({ id: x.id, unset: ["layout"] })),
                "leave layout",
              ),
            )
          }
        >
          {t("panels.layout.remove")}
        </button>
      </div>
      <h5 className="panel-sub">
        {t("panels.layout.placement", { count: targets.length })}
      </h5>
      {targets.length === 0 && (
        <Empty>{t("panels.layout.selectClip")}</Empty>
      )}
      <div className="chips-row">
        {PLACEMENTS.map((p) => (
          <button
            key={p.id}
            className="chip-sm"
            disabled={!targets.length}
            data-testid={`place-${p.id}`}
            onClick={() =>
              onEdit(
                updateItems(
                  targets.map((x) => ({
                    id: x.id,
                    set: p.set,
                    unset: [...p.unset, "layout"],
                  })),
                  p.label.toLowerCase(),
                ),
              )
            }
          >
            {t(p.key)}
          </button>
        ))}
      </div>
    </>
  );
}

const STATUS_LABEL: Record<string, MessageKey> = {
  queued: "panels.exports.status.queued",
  running: "panels.exports.status.running",
  done: "panels.exports.status.done",
  failed: "panels.exports.status.failed",
  cancelled: "panels.exports.status.cancelled",
};

/** One job of the export queue. */
function ExportJobRow({
  job,
  onChanged,
  onError,
}: {
  job: ExportJobView;
  onChanged: () => void;
  onError?: (e: AppError) => void;
}) {
  const t = useT();
  const by =
    job.requestedBy === "person" ? null : job.requestedBy === "cli" ? t("panels.exports.commandLine") : job.requestedBy;
  const status = STATUS_LABEL[job.status];
  return (
    <div className="xq-job" data-testid="export-job" data-status={job.status} data-id={job.id}>
      <div className="xq-head">
        <strong title={job.out}>{job.fileName}</strong>
        <span className={`xq-status ${job.status}`} data-testid="export-job-status">
          {job.status === "running" ? `${Math.round((job.progress ?? 0) * 100)}%` : status && t(status)}
        </span>
      </div>
      <span className="muted">
        {job.projectName} · {job.summary}
        {job.range && ` · ${fmtSeconds(job.range[0] ?? 0)}–${fmtSeconds(job.range[1] ?? 0)}`}
        {by && ` · ${t("panels.exports.by", { who: by })}`}
      </span>
      {jobActive(job) && (
        <div className="xp-progress">
          <div className="xp-progress-bar" style={{ width: `${((job.progress ?? 0) * 100).toFixed(1)}%` }} />
        </div>
      )}
      {job.status === "running" && job.step && (
        <span className="muted" data-testid="export-job-step">
          {job.step}
        </span>
      )}
      {job.status === "done" && job.unprocessed.length > 0 && (
        <span className="xp-error" data-testid="export-job-unprocessed">
          {t("panels.exports.unprocessed", { files: job.unprocessed.join(", ") })}
        </span>
      )}
      {job.status === "done" && (
        <span className="muted">
          {job.encoder}
          {job.secondsTaken != null && ` · ${job.secondsTaken.toFixed(1)} s`}
          {job.loudness && ` · ${job.loudness}`}
        </span>
      )}
      {job.status === "failed" && <span className="xp-error">{job.error}</span>}
      <div className="xq-actions">
        {jobActive(job) && (
          <button
            className="btn"
            data-testid="export-job-cancel"
            onClick={() => runCommand(commands.cancelExportJob(job.id), onChanged, onError)}
          >
            {t("panels.exports.cancel")}
          </button>
        )}
        {job.status === "done" && (
          <button
            className="btn"
            data-testid="export-job-reveal"
            onClick={() => runCommand(commands.revealPath(job.out), undefined, onError)}
          >
            {t("panels.exports.reveal")}
          </button>
        )}
        {!jobActive(job) && job.thisProject && (
          <button
            className="btn"
            data-testid="export-job-again"
            onClick={() => runCommand(commands.exportAgain(job.id), onChanged, onError)}
          >
            {t("panels.exports.again")}
          </button>
        )}
      </div>
    </div>
  );
}

/** Exports: the export queue shared with `ove` and agents. Queued and running jobs first, then the ones finished in
 * the last day, newest first. */
export function ExportsPanel({ onError }: Pick<PanelProps, "onError">) {
  const t = useT();
  const { jobs, refresh } = useExportJobs(onError);
  const active = (jobs ?? []).filter(jobActive);
  const finished = (jobs ?? []).filter((j) => !jobActive(j)).reverse();
  return (
    <div data-testid="exports-panel">
      <div className="chips-row">
        {(jobs ?? []).length > 0 && (
          <button className="chip-sm" data-testid="exports-new" onClick={() => openExport()}>
            {t("panels.exports.new")}
          </button>
        )}
        {finished.length > 0 && (
          <button
            className="chip-sm"
            data-testid="exports-clear"
            onClick={() => runCommand(commands.clearFinishedExports(), refresh, onError)}
          >
            {t("panels.exports.clear")}
          </button>
        )}
      </div>
      {jobs === null ? (
        <Empty>{t("panels.exports.reading")}</Empty>
      ) : jobs.length === 0 ? (
        <PanelHint panel="exports" action={t("panels.exports.new")} onAction={() => openExport()}>
          {t("panels.exports.hint")}
        </PanelHint>
      ) : (
        <>
          {active.length > 0 && (
            <>
              <h5 className="panel-sub">{t("panels.exports.inProgress", { count: active.length })}</h5>
              <div className="xq-list">
                {active.map((j) => (
                  <ExportJobRow key={j.id} job={j} onChanged={refresh} onError={onError} />
                ))}
              </div>
            </>
          )}
          {finished.length > 0 && (
            <>
              <h5 className="panel-sub">{t("panels.exports.finished")}</h5>
              <div className="xq-list">
                {finished.map((j) => (
                  <ExportJobRow key={j.id} job={j} onChanged={refresh} onError={onError} />
                ))}
              </div>
            </>
          )}
        </>
      )}
    </div>
  );
}
