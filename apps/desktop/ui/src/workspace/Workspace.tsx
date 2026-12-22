// The editor's workspace state (add-workspace-modes-and-background-access D1): the layout preset, splitter sizes
// (live while dragging, stored per preset when the drag ends), maximise of the focused region, the layout menu and the
// one-time Vertical suggestion for portrait projects.

import { type CSSProperties, useCallback, useEffect, useRef, useState } from "react";
import type { PanelSizes_Serialize as PanelSizes } from "../bindings";
import { useT } from "../i18n";
import { useActionRequest } from "../keymap/actions";
import { shortcutOf } from "../keymap/live";
import { Icon } from "../icons";
import { Dropdown } from "../Menu";
import { getPreferences, updatePreferences, usePreferences } from "../prefs/store";
import {
  PRESETS,
  type PresetId,
  type Region,
  cssSizes,
  maximisedLayout,
  presetOf,
  regionOf,
  shouldSuggestVertical,
  sizesFor,
  toggleMaximise,
  withSize,
} from "./layout";
import { Splitter } from "./Splitter";
import "./workspace.css";

export interface PanelsOpen {
  panelOpen: boolean;
  timelineOpen: boolean;
  chatOpen: boolean;
  viewerOpen: boolean;
}

/** Switches the layout preset: stores it and shows the preset's panels. */
export function choosePreset<L extends PanelsOpen>(id: PresetId, layout: L, setLayout: (l: L) => void) {
  const prefs = getPreferences();
  updatePreferences({ layout: { preset: id, sizes: prefs.layout.sizes } });
  setLayout({ ...layout, ...presetOf(id).open });
}

export function useWorkspace<L extends PanelsOpen>(layout: L, setLayout: (l: L) => void) {
  const prefs = usePreferences();
  const preset = presetOf(prefs.layout.preset).id;
  const stored = sizesFor(preset, prefs.layout.sizes);
  const [live, setLive] = useState<{ preset: string; sizes: PanelSizes } | null>(null);
  const sizes = live && live.preset === preset ? live.sizes : stored;
  const [maximised, setMaximised] = useState<Region | null>(null);
  const focused = useRef<Region>("viewer");

  // The region the person last pointed at or tabbed into is the one maximise acts on.
  const rootProps = {
    onPointerDownCapture: (e: React.PointerEvent) => {
      const r = regionOf(e.target as Element);
      if (r) focused.current = r;
    },
    onFocusCapture: (e: React.FocusEvent) => {
      const r = regionOf(e.target);
      if (r) focused.current = r;
    },
  };

  const maximise = useCallback(() => setMaximised((m) => toggleMaximise(m, focused.current)), []);
  useActionRequest("maximizePanel", maximise);
  useActionRequest("layoutEdit", () => choosePreset("edit", layout, setLayout));
  useActionRequest("layoutAssistant", () => choosePreset("assistant", layout, setLayout));
  useActionRequest("layoutReview", () => choosePreset("review", layout, setLayout));
  useActionRequest("layoutVertical", () => choosePreset("vertical", layout, setLayout));

  const change = (key: keyof PanelSizes) => (v: number) => setLive({ preset, sizes: { ...sizes, [key]: v } });
  const commit = (key: keyof PanelSizes) => (v: number) => {
    setLive(null);
    updatePreferences({ layout: { preset, sizes: withSize(getPreferences().layout.sizes, preset, key, v) } });
  };
  const t = useT();
  const splitter = (key: keyof PanelSizes, sign: 1 | -1) => (
    <Splitter
      region={key}
      value={sizes[key]}
      sign={sign}
      onChange={change(key)}
      onCommit={commit(key)}
      label={t(`layout.resize.${key}`)}
    />
  );

  return {
    preset,
    maximised,
    /** The panels to show: the stored layout, or one region alone while maximised. */
    shown: maximisedLayout(layout, maximised),
    restore: () => setMaximised(null),
    style: cssSizes(sizes) as CSSProperties,
    rootProps,
    splitter,
    maximise,
  };
}

/** The Layout menu (the transport bar; the View menu on macOS runs the same actions). */
export function LayoutMenu<L extends PanelsOpen>({
  layout,
  setLayout,
  preset,
  onMaximise,
}: {
  layout: L;
  setLayout: (l: L) => void;
  preset: string;
  onMaximise: () => void;
}) {
  const t = useT();
  return (
    <Dropdown
      testId="layout-menu"
      icon={<Icon name="layout" size={14} />}
      label={<span className="layout-menu-label">{t(presetOf(preset).label)}</span>}
      title={t("layout.menuTitle", { preset: t(presetOf(preset).label) })}
      direction="up"
      align="right"
      items={[
        ...PRESETS.map((p) => ({
          id: p.id,
          label: `${p.id === preset ? "✓ " : ""}${t(p.label)}`,
          hint: shortcutOf(p.action) || undefined,
          onSelect: () => choosePreset(p.id, layout, setLayout),
        })),
        { id: "maximise", label: t("layout.maximise"), hint: shortcutOf("maximizePanel") || undefined, onSelect: onMaximise },
      ]}
    />
  );
}

/** Offers the Vertical preset once for a portrait project (accepting or declining both count as the one time). */
export function VerticalSuggestion<L extends PanelsOpen>({
  projectId,
  aspect,
  preset,
  layout,
  setLayout,
}: {
  projectId: string | null | undefined;
  aspect: string | undefined;
  preset: string;
  layout: L;
  setLayout: (l: L) => void;
}) {
  const t = useT();
  const prefs = usePreferences();
  const due = shouldSuggestVertical(aspect, projectId, preset, prefs.verticalSuggested);
  // Shown once per project: as soon as it shows, the project counts as offered (closing the window is a decline).
  const [showing, setShowing] = useState<string | null>(null);
  if (due && projectId && showing !== projectId) setShowing(projectId);
  useEffect(() => {
    if (showing && !getPreferences().verticalSuggested.includes(showing))
      updatePreferences({ verticalSuggested: [...getPreferences().verticalSuggested, showing] });
  }, [showing]);
  if (!projectId || showing !== projectId) return null;
  return (
    <div className="layout-suggest" role="status" data-testid="vertical-suggest">
      <span>{t("layout.suggestVertical")}</span>
      <button
        className="btn primary"
        data-testid="vertical-accept"
        onClick={() => {
          choosePreset("vertical", layout, setLayout);
          setShowing(null);
        }}
      >
        {t("layout.useVertical")}
      </button>
      <button className="btn" data-testid="vertical-decline" onClick={() => setShowing(null)}>
        {t("layout.notNow")}
      </button>
    </div>
  );
}
