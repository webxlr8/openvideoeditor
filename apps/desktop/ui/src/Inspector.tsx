// Properties of the selected item. Every control commits one revision when the gesture ends (slider released,
// field confirmed); while dragging, the value is shown locally.

import { AiSection } from "./ai/AiSection";
import { WordStyles } from "./WordStyles";
import { useEffect, useRef, useState } from "react";
import type { ItemView_Serialize, ProjectView_Serialize } from "./bindings";
import { commands } from "./bridge";
import {
  CaptionSample,
  type CaptionSegment,
  DEFAULT_CAPTION_PRESET,
  animationLabel,
  behindSubject,
  presetLabel,
  retimeSegment,
  useCaptionPresets,
} from "./CaptionsPanelStyles";
import {
  type EditResult,
  type Fields,
  TRANSITIONS,
  itemDetail,
  updateItem,
} from "./edit";
import { DenoiseChip } from "./DenoiseSection";
import { useCatalog } from "./fx";
import {
  ColorGradeEditor,
  EffectStackEditor,
  ShaderEditor,
  TransitionEditor,
} from "./FxControls";
import { type MessageKey, useT } from "./i18n";
import { Icon } from "./icons";
import { fire } from "./notify";
import { shortcutOf } from "./keymap/live";
import { CodeTab, FontPicker } from "./Motion";

type Tab =
  | "general"
  | "color"
  | "effects"
  | "shader"
  | "audio"
  | "text"
  | "caption"
  | "code";

const TABS: Record<string, Tab[]> = {
  video: ["general", "color", "effects", "audio"],
  image: ["general", "color", "effects"],
  audio: ["audio", "general"],
  text: ["text", "general"],
  caption: ["caption", "general"],
  adjustment: ["color", "effects", "general"],
  code: ["code", "general"],
  shader: ["shader", "general"],
};
const TAB_LABEL: Record<Tab, MessageKey> = {
  general: "inspector.tab.general",
  color: "inspector.tab.color",
  effects: "inspector.tab.effects",
  shader: "inspector.tab.shader",
  audio: "inspector.tab.audio",
  text: "inspector.tab.text",
  caption: "inspector.tab.caption",
  code: "inspector.tab.code",
};

const CROP_LABEL: Record<"top" | "right" | "bottom" | "left", MessageKey> = {
  top: "inspector.crop.top",
  right: "inspector.crop.right",
  bottom: "inspector.crop.bottom",
  left: "inspector.crop.left",
};

const GRADING_LABEL: Record<
  | "brightness"
  | "contrast"
  | "highlights"
  | "shadows"
  | "saturation"
  | "vibrance"
  | "temperature"
  | "tint",
  MessageKey
> = {
  brightness: "inspector.adjust.brightness",
  contrast: "inspector.adjust.contrast",
  highlights: "inspector.adjust.highlights",
  shadows: "inspector.adjust.shadows",
  saturation: "inspector.adjust.saturation",
  vibrance: "inspector.adjust.vibrance",
  temperature: "inspector.adjust.temperature",
  tint: "inspector.adjust.tint",
};

const ALIGN_LABEL: Record<"left" | "center" | "right", MessageKey> = {
  left: "inspector.font.alignLeft",
  center: "inspector.font.alignCenter",
  right: "inspector.font.alignRight",
};

const num = (v: unknown, d: number) =>
  typeof v === "number" && Number.isFinite(v) ? v : d;
const str = (v: unknown, d: string) => (typeof v === "string" ? v : d);
const obj = (v: unknown): Fields =>
  v && typeof v === "object" && !Array.isArray(v) ? (v as Fields) : {};

/** A slider that previews locally and commits once on release. */
export function Slider({
  label,
  value,
  min,
  max,
  step = 1,
  format = (v) => String(Math.round(v * 100) / 100),
  onCommit,
  testId,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  format?: (v: number) => string;
  onCommit: (v: number) => void;
  testId?: string;
}) {
  const [live, setLive] = useState<number | null>(null);
  const shown = live ?? value;
  const commit = () => {
    if (live !== null && live !== value) onCommit(live);
    setLive(null);
  };
  return (
    <label className="slider">
      <span className="slider-label">{label}</span>
      <input
        type="range"
        min={min}
        max={max}
        step={step}
        value={shown}
        data-testid={testId}
        onChange={(e) => setLive(Number(e.target.value))}
        onPointerUp={commit}
        onKeyUp={commit}
        onBlur={commit}
      />
      <span className="slider-value">{format(shown)}</span>
    </label>
  );
}

/** The number typed in a field: its unit may follow it ("72px"); nothing, or anything else, is not a number. */
export function parseNumber(text: string, unit?: string): number | null {
  let s = text.trim();
  if (unit && s.endsWith(unit)) s = s.slice(0, -unit.length).trim();
  if (s === "") return null;
  const v = Number(s);
  return Number.isFinite(v) ? v : null;
}

/** A number field that commits on Enter or blur; the arrow keys step it (Shift: ten steps), one revision a press. */
export function NumberField({
  label,
  value,
  unit,
  step = 1,
  onCommit,
  testId,
  name,
}: {
  label: string;
  value: number;
  unit?: string;
  step?: number;
  onCommit: (v: number) => void;
  testId?: string;
  /** The field's name when `label` is empty (a field whose label is around it). */
  name?: string;
}) {
  const [text, setText] = useState<string | null>(null);
  const commit = () => {
    if (text !== null) {
      const v = parseNumber(text, unit);
      if (v !== null && v !== value) onCommit(v);
    }
    setText(null);
  };
  const stepBy = (dir: 1 | -1, big: boolean) => {
    const from = parseNumber(text ?? String(value), unit) ?? value;
    setText(String(Math.round((from + dir * step * (big ? 10 : 1)) * 1e6) / 1e6));
  };
  return (
    <label className="num-field">
      <span>{label}</span>
      <input
        inputMode="decimal"
        aria-label={name}
        value={text ?? String(Math.round(value * 1000) / 1000)}
        step={step}
        data-testid={testId}
        onChange={(e) => setText(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") (e.target as HTMLInputElement).blur();
          if (e.key === "Escape") {
            setText(null);
            (e.target as HTMLInputElement).blur();
          }
          if (e.key === "ArrowUp" || e.key === "ArrowDown") {
            e.preventDefault();
            stepBy(e.key === "ArrowUp" ? 1 : -1, e.shiftKey);
          }
          e.stopPropagation();
        }}
        onKeyUp={(e) => {
          if (e.key === "ArrowUp" || e.key === "ArrowDown") commit();
        }}
      />
      {unit && <em>{unit}</em>}
    </label>
  );
}

function TextArea({
  value,
  onCommit,
  testId,
  rows = 3,
  label,
}: {
  value: string;
  onCommit: (v: string) => void;
  testId?: string;
  rows?: number;
  /** The box's name (its heading is not a label). */
  label: string;
}) {
  const [text, setText] = useState<string | null>(null);
  return (
    <textarea
      className="field-text"
      rows={rows}
      aria-label={label}
      value={text ?? value}
      data-testid={testId}
      onChange={(e) => setText(e.target.value)}
      onBlur={() => {
        if (text !== null && text !== value) onCommit(text);
        setText(null);
      }}
      onKeyDown={(e) => e.stopPropagation()}
    />
  );
}

function Toggle({
  label,
  on,
  onChange,
  testId,
}: {
  label: string;
  on: boolean;
  onChange: (v: boolean) => void;
  testId?: string;
}) {
  return (
    <button
      className={`toggle-row${on ? " on" : ""}`}
      role="switch"
      aria-checked={on}
      data-testid={testId}
      onClick={() => onChange(!on)}
    >
      <span>{label}</span>
      <span className="switch" />
    </button>
  );
}

function Section({
  title,
  children,
  aside,
}: {
  title: string;
  children: React.ReactNode;
  aside?: React.ReactNode;
}) {
  return (
    <section className="insp-section">
      <header>
        <h4>{title}</h4>
        {aside}
      </header>
      {children}
    </section>
  );
}

/** A colour well that follows the picker while it is dragged and commits once, when the picker closes (or the well is
 * left): React's onChange is the DOM's input event, sent for every move in the picker; the DOM's change event ends it. */
export function ColorInput({
  value,
  onCommit,
  testId,
  children,
}: {
  value: string;
  onCommit: (v: string) => void;
  testId?: string;
  /** Shown after the well, given the colour on screen (the hex code). */
  children?: (shown: string) => React.ReactNode;
}) {
  const [live, setLive] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const el = input.current;
    if (!el) return;
    const done = () => {
      setLive(null);
      if (el.value !== value) onCommit(el.value);
    };
    el.addEventListener("change", done);
    return () => el.removeEventListener("change", done);
  }, [value, onCommit]);
  const shown = live ?? value;
  return (
    <>
      <input
        ref={input}
        type="color"
        value={shown}
        data-testid={testId}
        onChange={(e) => setLive(e.target.value)}
        onBlur={() => {
          if (live !== null && live !== value) onCommit(live);
          setLive(null);
        }}
      />
      {children?.(shown)}
    </>
  );
}

function ColorField({
  label,
  value,
  onCommit,
}: {
  label: string;
  value: string;
  onCommit: (v: string) => void;
}) {
  const hex = /^#[0-9a-f]{6}/i.test(value) ? value.slice(0, 7) : "#ffffff";
  return (
    <label className="color-field">
      <span>{label}</span>
      <ColorInput value={hex} onCommit={onCommit}>
        {(shown) => <code>{shown}</code>}
      </ColorInput>
    </label>
  );
}

const SPEEDS = [0.5, 1, 1.25, 1.5, 2, 4];
const BLENDS = [
  "normal",
  "multiply",
  "screen",
  "overlay",
  "darken",
  "lighten",
  "soft-light",
  "hard-light",
  "difference",
] as const;
const BLEND_LABEL: Record<(typeof BLENDS)[number], MessageKey> = {
  normal: "inspector.blend.normal",
  multiply: "inspector.blend.multiply",
  screen: "inspector.blend.screen",
  overlay: "inspector.blend.overlay",
  darken: "inspector.blend.darken",
  lighten: "inspector.blend.lighten",
  "soft-light": "inspector.blend.softLight",
  "hard-light": "inspector.blend.hardLight",
  difference: "inspector.blend.difference",
};

export function Inspector({
  project,
  item,
  onEdit,
  onClose,
  onCollapse,
  playhead = 0,
}: {
  project: ProjectView_Serialize;
  item: ItemView_Serialize;
  onEdit: (p: EditResult) => void;
  onClose: () => void;
  onCollapse: () => void;
  /** Timeline time of the playhead, seconds (colour match reference, scopes). */
  playhead?: number;
}) {
  const t = useT();
  const [detail, setDetail] = useState<Fields | null>(null);
  const catalog = useCatalog();
  const tabs = TABS[item.kind] ?? ["general"];
  const [tabPick, setTab] = useState<Tab | null>(null);
  const tab = tabPick && tabs.includes(tabPick) ? tabPick : tabs[0];

  useEffect(() => {
    let live = true;
    fire(
      itemDetail(item.id).then((d) => {
        if (live) setDetail(d);
      }),
    );
    return () => {
      live = false;
    };
  }, [item.id, project.rev]);

  const d = detail ?? {};
  const set = (fields: Fields, summary?: string) =>
    onEdit(updateItem(item.id, fields, [], summary ?? null));
  const unset = (keys: string[], summary?: string) =>
    onEdit(updateItem(item.id, {}, keys, summary ?? null));
  const setIn = (key: string, sub: string, v: unknown, summary?: string) =>
    set({ [key]: { ...obj(d[key]), [sub]: v } }, summary);
  const track = project.tracks.find((t) => t.id === item.trackId);
  const duration = (item.end ?? 0) - (item.start ?? 0);
  const transform = obj(d.transform);
  const crop = obj(d.crop);
  const grading = obj(d.colorGrading);

  // `label` is shown; `name` names the transition in the revision summary, which stays English (agents read it).
  const transitionRow = (
    key: "transitionIn" | "transitionOut",
    label: string,
    name: string,
  ) => {
    const tr = obj(d[key]);
    const type = str(tr.type, "none");
    return (
      <div className="transition-row">
        <span>{label}</span>
        <select
          aria-label={label}
          value={TRANSITIONS.some((x) => x.type === type) ? type : "none"}
          data-testid={`insp-${key}`}
          onChange={(e) =>
            e.target.value === "none"
              ? unset([key], `remove ${name} transition`)
              : set(
                  {
                    [key]: {
                      ...tr,
                      type: e.target.value,
                      duration: num(tr.duration, 0.5),
                    },
                  },
                  `${name} transition`,
                )
          }
        >
          {TRANSITIONS.map((x) => (
            <option key={x.id} value={x.type ?? "none"}>
              {x.label}
            </option>
          ))}
        </select>
        {d[key] !== undefined && (
          <NumberField
            label=""
            name={t("fx.transition.duration")}
            unit="s"
            value={num(tr.duration, 0.5)}
            onCommit={(v) =>
              set({ [key]: { ...tr, duration: Math.max(0.05, v) } })
            }
          />
        )}
      </div>
    );
  };

  return (
    <aside className="side-panel inspector" data-testid="inspector">
      <header className="insp-head">
        <div>
          <div className="crumbs">
            <span className="muted">{track?.name ?? t("inspector.track")}</span> /{" "}
            <strong>{item.name}</strong>
          </div>
          <div className="muted small">
            {t("inspector.kindDuration", {
              kind: item.kind,
              name: item.kind[0].toUpperCase() + item.kind.slice(1),
              seconds: duration.toFixed(1),
            })}
          </div>
        </div>
        <span className="insp-head-tools">
          <button
            className="icon-btn"
            title={t("inspector.collapse")}
            onClick={onCollapse}
            data-testid="collapse-panel"
          >
            <Icon name="panel" />
          </button>
          <button
            className="icon-btn"
            title={t("inspector.close")}
            onClick={onClose}
            data-testid="close-inspector"
          >
            <Icon name="close" size={16} />
          </button>
        </span>
      </header>
      {tabs.length > 1 && (
        <div className="tabs insp-tabs" role="tablist">
          {tabs.map((k) => (
            <button
              key={k}
              role="tab"
              className={k === tab ? "on" : ""}
              aria-selected={k === tab}
              data-testid={`insp-tab-${k}`}
              onClick={() => setTab(k)}
            >
              {t(TAB_LABEL[k])}
            </button>
          ))}
        </div>
      )}
      <div className="quick-actions">
        <button
          className={`icon-btn${item.hidden ? " on" : ""}`}
          title={item.hidden ? t("inspector.show") : t("inspector.hide")}
          data-testid="insp-hide"
          onClick={() =>
            set({ hidden: !item.hidden }, item.hidden ? "show" : "hide")
          }
        >
          <Icon name="eye" size={16} />
        </button>
        <button
          className="icon-btn"
          title={t("inspector.duplicate", { shortcut: shortcutOf("duplicate") })}
          data-testid="insp-duplicate"
          onClick={() => onEdit(commands.duplicateItems([item.id]))}
        >
          <Icon name="copy" size={16} />
        </button>
        {(item.kind === "video" || item.kind === "audio") && (
          <button
            className={`icon-btn${item.muted ? " on" : ""}`}
            title={item.muted ? t("inspector.unmute") : t("inspector.mute")}
            data-testid="insp-mute"
            onClick={() =>
              set({ muted: !item.muted }, item.muted ? "unmute" : "mute")
            }
          >
            <Icon name={item.muted ? "mute" : "volume"} size={16} />
          </button>
        )}
        <button
          className="icon-btn danger"
          title={t("inspector.delete")}
          data-testid="insp-delete"
          onClick={() => onEdit(commands.removeItems([item.id]))}
        >
          <Icon name="close" size={16} />
        </button>
      </div>
      <div className="insp-body">
        {detail === null && <p className="muted">{t("inspector.loading")}</p>}
        {detail !== null && tab === "general" && (
          <>
            {(item.kind === "video" || item.kind === "image" || item.kind === "audio") && (
              <Section title={t("inspector.ai")}>
                <AiSection
                  itemId={item.id}
                  itemName={item.name || item.id}
                  rev={project.rev ?? 0}
                  audio={project.media.filter((m) => m.kind === "audio").map((m) => ({ id: m.id, name: m.name }))}
                />
              </Section>
            )}
            {(item.kind === "video" || item.kind === "audio") && (
              <Section title={t("inspector.playback")}>
                {item.kind === "video" && (
                  <Toggle
                    label={t("inspector.reverse")}
                    on={d.playbackDirection === "reverse"}
                    testId="insp-reverse"
                    onChange={(v) =>
                      v
                        ? set({ playbackDirection: "reverse" }, "reverse")
                        : unset(["playbackDirection"], "forward")
                    }
                  />
                )}
                <Slider
                  label={t("inspector.speed")}
                  value={num(d.playbackSpeed, 1)}
                  min={0.25}
                  max={4}
                  step={0.05}
                  format={(v) => `${v}×`}
                  testId="insp-speed"
                  onCommit={(v) => set({ playbackSpeed: v }, "speed")}
                />
                <div className="chips-row">
                  {SPEEDS.map((s) => (
                    <button
                      key={s}
                      className={`chip-sm${num(d.playbackSpeed, 1) === s ? " on" : ""}`}
                      onClick={() => set({ playbackSpeed: s }, "speed")}
                    >
                      {s}×
                    </button>
                  ))}
                </div>
              </Section>
            )}
            {item.kind !== "audio" && (
              <>
                <Section
                  title={t("inspector.transform")}
                  aside={
                    <button
                      className="link"
                      onClick={() => unset(["transform"], "reset transform")}
                    >
                      {t("inspector.reset")}
                    </button>
                  }
                >
                  <div className="grid2">
                    <NumberField
                      label={t("inspector.x")}
                      unit="px"
                      value={num(transform.x, 0)}
                      testId="insp-x"
                      onCommit={(v) => setIn("transform", "x", v, "move")}
                    />
                    <NumberField
                      label={t("inspector.y")}
                      unit="px"
                      value={num(transform.y, 0)}
                      testId="insp-y"
                      onCommit={(v) => setIn("transform", "y", v, "move")}
                    />
                    <NumberField
                      label={t("inspector.scale")}
                      value={num(transform.scale, 1)}
                      step={0.05}
                      testId="insp-scale"
                      onCommit={(v) =>
                        setIn("transform", "scale", Math.max(0, v), "scale")
                      }
                    />
                    <NumberField
                      label={t("inspector.rotation")}
                      unit="°"
                      value={num(transform.rotation, 0)}
                      testId="insp-rotation"
                      onCommit={(v) =>
                        setIn("transform", "rotation", v, "rotate")
                      }
                    />
                  </div>
                  <Toggle
                    label={t("inspector.flipX")}
                    on={transform.flipX === true}
                    onChange={(v) => setIn("transform", "flipX", v, "flip")}
                  />
                </Section>
                <Section title={t("inspector.look")}>
                  <Slider
                    label={t("inspector.opacity")}
                    value={num(d.opacity, 1)}
                    min={0}
                    max={1}
                    step={0.01}
                    format={(v) => `${Math.round(v * 100)}%`}
                    testId="insp-opacity"
                    onCommit={(v) => set({ opacity: v }, "opacity")}
                  />
                  <label className="select-row">
                    <span>{t("inspector.blend")}</span>
                    <select
                      value={str(d.blendMode, "normal")}
                      data-testid="insp-blend"
                      onChange={(e) =>
                        set({ blendMode: e.target.value }, "blend mode")
                      }
                    >
                      {BLENDS.map((b) => (
                        <option key={b} value={b}>
                          {t(BLEND_LABEL[b])}
                        </option>
                      ))}
                    </select>
                  </label>
                  <Slider
                    label={t("inspector.cornerRadius")}
                    value={num(d.borderRadius, 0)}
                    min={0}
                    max={200}
                    onCommit={(v) => set({ borderRadius: v }, "corner radius")}
                  />
                  <Slider
                    label={t("inspector.blur")}
                    value={num(d.gaussianBlur, 0)}
                    min={0}
                    max={50}
                    onCommit={(v) => set({ gaussianBlur: v }, "blur")}
                  />
                </Section>
                {(item.kind === "video" || item.kind === "image") && (
                  <Section
                    title={t("inspector.crop")}
                    aside={
                      <button
                        className="link"
                        onClick={() => unset(["crop"], "reset crop")}
                      >
                        {t("inspector.reset")}
                      </button>
                    }
                  >
                    <div className="grid2">
                      {(["top", "right", "bottom", "left"] as const).map(
                        (k) => (
                          <NumberField
                            key={k}
                            label={t(CROP_LABEL[k])}
                            unit="%"
                            value={num(crop[k], 0)}
                            onCommit={(v) =>
                              setIn(
                                "crop",
                                k,
                                Math.min(100, Math.max(0, v)),
                                "crop",
                              )
                            }
                          />
                        ),
                      )}
                    </div>
                  </Section>
                )}
              </>
            )}
            <Section title={t("inspector.transitions")}>
              {catalog ? (
                <>
                  <TransitionEditor
                    catalog={catalog}
                    fields={d}
                    field="transitionIn"
                    title={t("inspector.transitionIn")}
                    set={set}
                    unset={unset}
                  />
                  <TransitionEditor
                    catalog={catalog}
                    fields={d}
                    field="transitionOut"
                    title={t("inspector.transitionOut")}
                    set={set}
                    unset={unset}
                  />
                </>
              ) : (
                <>
                  {transitionRow("transitionIn", t("inspector.transitionIn"), "in")}
                  {transitionRow("transitionOut", t("inspector.transitionOut"), "out")}
                </>
              )}
            </Section>
            {catalog &&
              (item.kind === "video" ||
                item.kind === "image" ||
                item.kind === "text") && (
                <Section
                  title={t("inspector.layout")}
                  aside={
                    d.layout !== undefined ? (
                      <button
                        className="link"
                        onClick={() => unset(["layout"], "leave layout")}
                      >
                        {t("inspector.remove")}
                      </button>
                    ) : undefined
                  }
                >
                  <label className="select-row">
                    <span>{t("inspector.preset")}</span>
                    <select
                      value={str(obj(d.layout).preset, "")}
                      data-testid="insp-layout"
                      onChange={(e) =>
                        e.target.value
                          ? set(
                              {
                                layout: {
                                  slot: 0,
                                  ...obj(d.layout),
                                  preset: e.target.value,
                                },
                              },
                              "layout",
                            )
                          : unset(["layout"], "leave layout")
                      }
                    >
                      <option value="">{t("inspector.layoutNone")}</option>
                      {catalog.layouts.map((l) => (
                        <option key={l.id} value={l.id}>
                          {l.label}
                        </option>
                      ))}
                    </select>
                  </label>
                  {d.layout !== undefined && (
                    <div className="chips-row">
                      {(
                        catalog.layouts.find(
                          (l) => l.id === obj(d.layout).preset,
                        )?.slots ?? []
                      ).map((_, i) => (
                        <button
                          key={i}
                          className={`chip-sm${num(obj(d.layout).slot, 0) === i ? " on" : ""}`}
                          data-testid={`insp-layout-slot-${i}`}
                          onClick={() =>
                            setIn("layout", "slot", i, "layout slot")
                          }
                        >
                          {t("inspector.slot", { n: i + 1 })}
                        </button>
                      ))}
                    </div>
                  )}
                </Section>
              )}
          </>
        )}
        {detail !== null && tab === "effects" && catalog && (
          <Section title={t("inspector.effects")}>
            <EffectStackEditor catalog={catalog} fields={d} set={set} sampling={{ itemId: item.id, time: playhead ?? 0 }} />
          </Section>
        )}
        {detail !== null && tab === "shader" && catalog && (
          <Section title={t("inspector.shader")}>
            <ShaderEditor catalog={catalog} fields={d} set={set} />
          </Section>
        )}
        {detail !== null && tab === "color" && catalog && (
          <Section
            title={t("inspector.grade")}
            aside={
              <button
                className="link"
                onClick={() => unset(["colorGrade"], "reset grade")}
              >
                {t("inspector.reset")}
              </button>
            }
          >
            <ColorGradeEditor
              catalog={catalog}
              itemId={item.id}
              fields={d}
              playhead={playhead}
              set={set}
              onEdit={onEdit}
            />
          </Section>
        )}
        {detail !== null && tab === "color" && (
          <Section
            title={t("inspector.adjust")}
            aside={
              <button
                className="link"
                onClick={() => unset(["colorGrading"], "reset color")}
              >
                {t("inspector.reset")}
              </button>
            }
          >
            <Slider
              label={t("inspector.adjust.exposure")}
              value={num(grading.exposure, 0)}
              min={-3}
              max={3}
              step={0.05}
              testId="insp-exposure"
              onCommit={(v) => setIn("colorGrading", "exposure", v, "exposure")}
            />
            {(
              [
                "brightness",
                "contrast",
                "highlights",
                "shadows",
                "saturation",
                "vibrance",
                "temperature",
                "tint",
              ] as const
            ).map((k) => (
              <Slider
                key={k}
                label={t(GRADING_LABEL[k])}
                value={num(grading[k], 0)}
                min={-100}
                max={100}
                testId={`insp-${k}`}
                onCommit={(v) => setIn("colorGrading", k, v, k)}
              />
            ))}
            {item.kind === "adjustment" && (
              <Slider
                label={t("inspector.strength")}
                value={num(d.lutIntensity, 1)}
                min={0}
                max={1}
                step={0.01}
                format={(v) => `${Math.round(v * 100)}%`}
                onCommit={(v) => set({ lutIntensity: v }, "strength")}
              />
            )}
          </Section>
        )}
        {detail !== null && tab === "audio" && (
          <>
            <Section title={t("inspector.volume")}>
              <Slider
                label={t("inspector.volume")}
                value={num(d.volume, 100)}
                min={0}
                max={200}
                format={(v) => `${Math.round(v)}%`}
                testId="insp-volume"
                onCommit={(v) => set({ volume: v }, "volume")}
              />
              <Toggle
                label={t("inspector.mute")}
                on={d.muted === true}
                testId="insp-mute-toggle"
                onChange={(v) => set({ muted: v }, v ? "mute" : "unmute")}
              />
            </Section>
            {(item.kind === "video" || item.kind === "audio") && (
              <Section title={t("inspector.speechCleanup")}>
                <Slider
                  label={t("inspector.denoise")}
                  value={num(d.denoise, 0)}
                  min={0}
                  max={100}
                  format={(v) => (v > 0 ? `${Math.round(v)}` : t("inspector.off"))}
                  testId="insp-denoise"
                  onCommit={(v) =>
                    v > 0
                      ? set({ denoise: Math.round(v) }, "denoise")
                      : unset(["denoise"], "denoise off")
                  }
                />
                <DenoiseChip itemId={item.id} amount={num(d.denoise, 0)} rev={project.rev ?? 0} />
              </Section>
            )}
            <Section title={t("inspector.fades")}>
              <Slider
                label={t("inspector.fadeIn")}
                value={num(obj(d.audioFadeIn).duration, 0)}
                min={0}
                max={5}
                step={0.1}
                format={(v) => `${v.toFixed(1)}s`}
                testId="insp-fade-in"
                onCommit={(v) =>
                  v > 0
                    ? set({ audioFadeIn: { duration: v } }, "fade in")
                    : unset(["audioFadeIn"], "no fade in")
                }
              />
              <Slider
                label={t("inspector.fadeOut")}
                value={num(obj(d.audioFadeOut).duration, 0)}
                min={0}
                max={5}
                step={0.1}
                format={(v) => `${v.toFixed(1)}s`}
                testId="insp-fade-out"
                onCommit={(v) =>
                  v > 0
                    ? set({ audioFadeOut: { duration: v } }, "fade out")
                    : unset(["audioFadeOut"], "no fade out")
                }
              />
            </Section>
            {item.kind === "audio" && (
              <Section title={t("inspector.speed")}>
                <div className="chips-row">
                  {SPEEDS.map((s) => (
                    <button
                      key={s}
                      className={`chip-sm${num(d.playbackSpeed, 1) === s ? " on" : ""}`}
                      onClick={() => set({ playbackSpeed: s }, "speed")}
                    >
                      {s}×
                    </button>
                  ))}
                </div>
              </Section>
            )}
          </>
        )}
        {detail !== null && tab === "text" && (
          <>
            <Section title={t("inspector.content")}>
              <TextArea
                label={t("inspector.content")}
                value={str(d.textContent, "")}
                testId="insp-text"
                onCommit={(v) =>
                  set(
                    { textContent: v, name: v.split("\n")[0].slice(0, 40) },
                    "edit text",
                  )
                }
              />
            </Section>
            <Section title={t("inspector.font")}>
              <FontPicker
                value={str(d.fontFamily, "Inter")}
                onChange={(f) => set({ fontFamily: f }, "font")}
              />
              <div className="grid2">
                <NumberField
                  label={t("inspector.size")}
                  unit="px"
                  value={num(d.fontSize, 64)}
                  testId="insp-font-size"
                  onCommit={(v) =>
                    set({ fontSize: Math.max(1, v) }, "font size")
                  }
                />
                <label className="select-row compact">
                  <span>{t("inspector.weight")}</span>
                  <select
                    value={
                      typeof d.fontWeight === "number" ||
                      typeof d.fontWeight === "string"
                        ? String(d.fontWeight)
                        : "400"
                    }
                    onChange={(e) =>
                      set({ fontWeight: Number(e.target.value) }, "font weight")
                    }
                  >
                    {[100, 200, 300, 400, 500, 600, 700, 800, 900].map((w) => (
                      <option key={w} value={w}>
                        {w}
                      </option>
                    ))}
                  </select>
                </label>
              </div>
              <div className="chips-row">
                {(["left", "center", "right"] as const).map((a) => (
                  <button
                    key={a}
                    className={`chip-sm${str(d.textAlign, "center") === a ? " on" : ""}`}
                    aria-pressed={str(d.textAlign, "center") === a}
                    data-testid={`insp-align-${a}`}
                    onClick={() => set({ textAlign: a }, "align")}
                  >
                    {t(ALIGN_LABEL[a])}
                  </button>
                ))}
                <button
                  className={`chip-sm${d.fontStyle === "italic" ? " on" : ""}`}
                  aria-pressed={d.fontStyle === "italic"}
                  onClick={() =>
                    d.fontStyle === "italic"
                      ? unset(["fontStyle"], "upright")
                      : set({ fontStyle: "italic" }, "italic")
                  }
                >
                  <em>{t("inspector.italic")}</em>
                </button>
              </div>
              <ColorField
                label={t("inspector.color")}
                value={str(d.color, "#ffffff")}
                onCommit={(v) => set({ color: v }, "text color")}
              />
              <Slider
                label={t("inspector.lineHeight")}
                value={num(d.lineHeight, 1.2)}
                min={0.6}
                max={3}
                step={0.05}
                onCommit={(v) => set({ lineHeight: v }, "line height")}
              />
              <Slider
                label={t("inspector.letterSpacing")}
                value={num(d.letterSpacing, 0)}
                min={-10}
                max={40}
                step={0.5}
                onCommit={(v) => set({ letterSpacing: v }, "letter spacing")}
              />
            </Section>
            <Section
              title={t("inspector.background")}
              aside={
                <button
                  className="link"
                  onClick={() =>
                    unset(
                      [
                        "backgroundColor",
                        "backgroundOpacity",
                        "backgroundPadding",
                      ],
                      "no background",
                    )
                  }
                >
                  {t("inspector.none")}
                </button>
              }
            >
              <ColorField
                label={t("inspector.color")}
                value={str(d.backgroundColor, "#000000")}
                onCommit={(v) =>
                  set(
                    {
                      backgroundColor: v,
                      backgroundOpacity: num(d.backgroundOpacity, 0.6),
                    },
                    "background",
                  )
                }
              />
              <Slider
                label={t("inspector.opacity")}
                value={num(d.backgroundOpacity, 0)}
                min={0}
                max={1}
                step={0.01}
                format={(v) => `${Math.round(v * 100)}%`}
                onCommit={(v) =>
                  set(
                    {
                      backgroundOpacity: v,
                      backgroundColor: str(d.backgroundColor, "#000000"),
                    },
                    "background opacity",
                  )
                }
              />
              <Slider
                label={t("inspector.padding")}
                value={num(d.backgroundPadding, 0)}
                min={0}
                max={80}
                onCommit={(v) =>
                  set({ backgroundPadding: v }, "background padding")
                }
              />
            </Section>
            <Section title={t("inspector.outlineShadow")}>
              <ColorField
                label={t("inspector.outline")}
                value={str(d.strokeColor, "#000000")}
                onCommit={(v) =>
                  set(
                    { strokeColor: v, strokeWidth: num(d.strokeWidth, 2) },
                    "outline",
                  )
                }
              />
              <Slider
                label={t("inspector.outlineWidth")}
                value={num(d.strokeWidth, 0)}
                min={0}
                max={20}
                step={0.5}
                onCommit={(v) => set({ strokeWidth: v }, "outline width")}
              />
              <ColorField
                label={t("inspector.shadow")}
                value={str(d.shadowColor, "#000000")}
                onCommit={(v) =>
                  set(
                    { shadowColor: v, shadowBlur: num(d.shadowBlur, 8) },
                    "shadow",
                  )
                }
              />
              <Slider
                label={t("inspector.shadowBlur")}
                value={num(d.shadowBlur, 0)}
                min={0}
                max={40}
                onCommit={(v) => set({ shadowBlur: v }, "shadow blur")}
              />
            </Section>
          </>
        )}
        {detail !== null && tab === "caption" && (
          <CaptionEditor
            detail={d}
            set={set}
            onStyle={(id) => onEdit(commands.applyCaptionStyle(id, [item.id]))}
          />
        )}
        {detail !== null && tab === "code" && (
          <CodeTab project={project} item={item} detail={d} set={set} />
        )}
      </div>
    </aside>
  );
}

type Segment = CaptionSegment;

function CaptionEditor({
  detail,
  set,
  onStyle,
}: {
  detail: Fields;
  set: (f: Fields, summary?: string) => void;
  onStyle: (presetId: string) => void;
}) {
  const t = useT();
  const segments: Segment[] = Array.isArray(detail.captionSegments)
    ? (detail.captionSegments as Segment[])
    : [];
  const save = (next: Segment[], summary: string) =>
    set(
      { captionSegments: next, captionText: next.map((s) => s.text).join(" ") },
      summary,
    );
  const presets = useCaptionPresets();
  const presetId = str(detail.captionPresetId, DEFAULT_CAPTION_PRESET);
  const preset =
    presets.find((p) => p.id.toLowerCase() === presetId.toLowerCase()) ??
    presets.find((p) => p.id === DEFAULT_CAPTION_PRESET);
  return (
    <>
      <Section title={t("inspector.caption.style")}>
        <label className="select-row">
          {t("inspector.caption.style")}
          <select
            value={preset?.id ?? presetId}
            data-testid="insp-caption-style"
            onChange={(e) => onStyle(e.target.value)}
          >
            {presets.map((p) => (
              <option key={p.id} value={p.id}>
                {t("inspector.caption.option", { name: presetLabel(p), animation: animationLabel(p.animation) })}
              </option>
            ))}
          </select>
        </label>
        {preset && (
          <div className="preset-preview insp-caption-preview">
            <CaptionSample preset={preset} />
          </div>
        )}
        {preset && behindSubject(preset) && (
          <p className="muted small" data-testid="insp-caption-caveat">
            {t("inspector.caption.behindSubject")}
          </p>
        )}
        <ColorField
          label={t("inspector.caption.text")}
          value={str(detail.captionTextColor, preset?.textColor ?? "#ffffff")}
          onCommit={(v) => set({ captionTextColor: v }, "caption color")}
        />
        <ColorField
          label={t("inspector.caption.highlight")}
          value={str(
            detail.captionHighlightColor,
            preset?.highlightColor ?? "#ffd84d",
          )}
          onCommit={(v) =>
            set({ captionHighlightColor: v }, "caption highlight")
          }
        />
        <label className="select-row">
          {t("inspector.font")}
          <FontPicker
            value={str(detail.captionFontFamily, preset?.fontFamily ?? "Inter")}
            onChange={(f) => set({ captionFontFamily: f }, "caption font")}
          />
        </label>
        <NumberField
          label={t("inspector.size")}
          unit="px"
          value={num(detail.captionFontSize, preset?.fontSize ?? 56)}
          onCommit={(v) =>
            set({ captionFontSize: Math.max(1, v) }, "caption size")
          }
        />
        <label className="select-row">
          {t("inspector.caption.position")}
          <select
            value={str(detail.captionPosition, preset?.position ?? "bottom")}
            data-testid="insp-caption-position"
            onChange={(e) =>
              set({ captionPosition: e.target.value }, "caption position")
            }
          >
            <option value="top">{t("inspector.caption.top")}</option>
            <option value="center">{t("inspector.caption.center")}</option>
            <option value="bottom">{t("inspector.caption.bottom")}</option>
          </select>
        </label>
      </Section>
      <Section title={t("inspector.caption.wordStyles")}>
        <WordStyles detail={detail} set={set} />
      </Section>
      <Section title={t("inspector.caption.transcript")}>
        <p className="muted small">{t("inspector.caption.transcriptHint")}</p>
        {segments.map((s, i) => (
          <div
            className="segment"
            key={s.id ?? i}
            data-testid="caption-segment"
          >
            <div className="segment-times">
              <NumberField
                label=""
                name={t("inspector.caption.start")}
                unit="s"
                value={num(s.startTime, 0)}
                step={0.1}
                onCommit={(v) =>
                  save(
                    segments.map((x, j) =>
                      j === i ? { ...x, startTime: Math.max(0, v) } : x,
                    ),
                    "caption timing",
                  )
                }
              />
              <NumberField
                label=""
                name={t("inspector.caption.end")}
                unit="s"
                value={num(s.endTime, 0)}
                step={0.1}
                onCommit={(v) =>
                  save(
                    segments.map((x, j) =>
                      j === i
                        ? { ...x, endTime: Math.max(x.startTime + 0.1, v) }
                        : x,
                    ),
                    "caption timing",
                  )
                }
              />
              <button
                className="icon-btn"
                title={t("inspector.caption.removeSegment")}
                onClick={() =>
                  save(
                    segments.filter((_, j) => j !== i),
                    "remove caption segment",
                  )
                }
              >
                <Icon name="close" size={14} />
              </button>
            </div>
            <TextArea
              rows={2}
              label={t("inspector.caption.text")}
              value={s.text}
              onCommit={(v) =>
                save(
                  segments.map((x, j) => (j === i ? retimeSegment(x, v) : x)),
                  "edit caption",
                )
              }
            />
          </div>
        ))}
        <button
          className="btn"
          data-testid="caption-add-segment"
          onClick={() => {
            const last = segments[segments.length - 1];
            const start = last ? last.endTime : 0;
            save(
              [
                ...segments,
                {
                  id: `s${Date.now().toString(36)}`,
                  text: "New line",
                  startTime: start,
                  endTime: start + 2,
                },
              ],
              "add caption segment",
            );
          }}
        >
          <Icon name="plus" size={14} /> {t("inspector.caption.addLine")}
        </button>
      </Section>
    </>
  );
}
