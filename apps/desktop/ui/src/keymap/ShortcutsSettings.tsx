// Settings → Shortcuts (add-preferences-i18n-and-keymaps 6.3): preset, search, rebind with conflict swap or cancel,
// reserved chords refused with a reason, reset per action, reset to preset, keymap file import and export.

import { useEffect, useMemo, useState } from "react";
import { commands } from "../bridge";
import { type MessageKey, useT } from "../i18n";
import { fire } from "../notify";
import { usePreferences } from "../prefs/store";
import {
  type Chord,
  PRESETS,
  chordFromEvent,
  chordLabel,
  choosePreset,
  effectiveChords,
  exportKeymap,
  importKeymap,
  presetChords,
  resetAction,
} from "./keymap";
import { rebindAction, setKeymap } from "./live";
import { ACTIONS, type ActionCategory, actionDef } from "./registry";

const CATEGORIES: ActionCategory[] = ["playback", "timeline", "tools", "general"];

interface Conflict {
  id: string;
  chord: Chord;
  other: string;
}

export function ShortcutsSettings() {
  const t = useT();
  const prefs = usePreferences().keymap;
  const chords = useMemo(() => effectiveChords(prefs), [prefs]);
  const base = useMemo(() => presetChords(prefs.preset), [prefs.preset]);
  const [capturing, setCapturing] = useState<string | null>(null);
  const [conflict, setConflict] = useState<Conflict | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const label = (id: string) => t((actionDef(id)?.label ?? "action.help") as MessageKey);

  useEffect(() => {
    if (!capturing) return;
    const on = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape" && !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey) return setCapturing(null);
      const chord = chordFromEvent(e);
      if (!chord) return; // A modifier alone: wait for the key.
      const id = capturing;
      setCapturing(null);
      const r = rebindAction(id, chord);
      if (r.kind === "conflict") setConflict({ id, chord, other: r.other });
      else if (r.kind === "reserved") setMessage(`${chordLabel(chord)}: ${t(r.reason as MessageKey)}`);
      else setMessage(null);
    };
    window.addEventListener("keydown", on, true);
    return () => window.removeEventListener("keydown", on, true);
  }, [capturing, t]);

  const words = query.trim().toLowerCase();
  const shown = ACTIONS.filter(
    (a) =>
      !words ||
      label(a.id).toLowerCase().includes(words) ||
      chordLabel(chords.get(a.id)).toLowerCase().includes(words),
  );
  const own = Object.keys(prefs.overrides).length;

  const doImport = async () => {
    const r = await commands.keymapFileOpen();
    if (r.status === "error") return setMessage(r.error.message);
    if (r.data === null) return;
    const parsed = importKeymap(r.data);
    if (parsed.kind === "error") {
      setMessage(t(parsed.reason === "version" ? "keymap.import.version" : "keymap.import.notKeymap"));
      return;
    }
    setKeymap(parsed.prefs);
    const skipped = [...parsed.unknown, ...parsed.refused];
    setMessage(
      skipped.length
        ? `${t("keymap.import.done")} ${t("keymap.import.skipped", { count: skipped.length, ids: skipped.join(", ") })}`
        : t("keymap.import.done"),
    );
  };
  const doExport = async () => {
    const r = await commands.keymapFileSave(exportKeymap(prefs));
    if (r.status === "error") setMessage(r.error.message);
  };

  return (
    <section data-testid="shortcuts-settings">
      <h3>{t("settings.shortcuts")}</h3>
      <p className="muted">{t("keymap.intro")}</p>
      <div className="set-row keymap-tools">
        <label className="small">
          {t("keymap.preset")}{" "}
          <select
            data-testid="keymap-preset"
            value={prefs.preset}
            onChange={(e) => setKeymap(choosePreset(prefs, e.target.value))}
          >
            {PRESETS.map((p) => (
              <option key={p.id} value={p.id}>
                {t(p.label as MessageKey)}
              </option>
            ))}
          </select>
        </label>
        <button
          className="btn"
          data-testid="bind-reset-all"
          disabled={own === 0}
          onClick={() => setKeymap(choosePreset(prefs, prefs.preset, true))}
        >
          {t("keymap.resetToPreset")}
        </button>
        <button className="btn" data-testid="keymap-export" onClick={() => fire(doExport())}>
          {t("keymap.export")}
        </button>
        <button className="btn" data-testid="keymap-import" onClick={() => fire(doImport())}>
          {t("keymap.import")}
        </button>
      </div>
      <input
        className="input keymap-search"
        type="search"
        placeholder={t("keymap.search")}
        aria-label={t("keymap.search")}
        data-testid="keymap-search"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
      />
      {message && (
        <p className="small" role="status" data-testid="keymap-message">
          {message}
        </p>
      )}
      {conflict && (
        <div className="keymap-conflict" role="alertdialog" data-testid="keymap-conflict">
          <span className="small">
            {t("keymap.conflict", { chord: chordLabel(conflict.chord), action: label(conflict.other) })}
          </span>
          <button
            className="btn primary"
            data-testid="keymap-swap"
            onClick={() => {
              rebindAction(conflict.id, conflict.chord, { swap: true });
              setConflict(null);
            }}
          >
            {t("keymap.swap")}
          </button>
          <button className="btn" data-testid="keymap-cancel" onClick={() => setConflict(null)}>
            {t("keymap.cancel")}
          </button>
        </div>
      )}
      {shown.length === 0 && (
        <p className="muted small" data-testid="keymap-empty">
          {t("keymap.noMatch", { query })}
        </p>
      )}
      {CATEGORIES.map((cat) => {
        const rows = shown.filter((a) => a.category === cat);
        if (!rows.length) return null;
        return (
          <div key={cat}>
            <h4>{t(`keymap.category.${cat}` as MessageKey)}</h4>
            <table className="set-table shortcut-table" data-testid="shortcut-table">
              <tbody>
                {rows.map((a) => {
                  const chord = chords.get(a.id) ?? null;
                  const changed = a.id in prefs.overrides;
                  return (
                    <tr key={a.id} data-testid={`keymap-row-${a.id}`}>
                      <td>{label(a.id)}</td>
                      <td>
                        <button
                          className={`btn kbd-btn${capturing === a.id ? " on" : ""}`}
                          onClick={() => {
                            setConflict(null);
                            setCapturing(a.id);
                          }}
                          data-testid={`bind-${a.id}`}
                          title={changed ? `${t("keymap.preset")}: ${chordLabel(base.get(a.id))}` : undefined}
                        >
                          {capturing === a.id ? t("keymap.press") : chordLabel(chord)}
                        </button>
                      </td>
                      <td>
                        {changed && (
                          <button
                            className="btn"
                            data-testid={`bind-reset-${a.id}`}
                            onClick={() => setKeymap(resetAction(prefs, a.id))}
                          >
                            {t("keymap.reset")}
                          </button>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        );
      })}
    </section>
  );
}
