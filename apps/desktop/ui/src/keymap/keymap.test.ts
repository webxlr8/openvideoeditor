import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { type KeyLike, actionFromId, keyToAction } from "../keys";
import {
  type Chord,
  DEFAULT_KEYMAP,
  OLD_KEYS,
  PRESETS,
  accelerator,
  actionFor,
  chordFromEvent,
  chordLabel,
  choosePreset,
  effectiveChords,
  exportKeymap,
  importKeymap,
  keepOldKeys,
  presetChords,
  rebind,
  reservedReason,
  resetAction,
} from "./keymap";
import { menuAccelerators, rebindAction, setKeymap } from "./live";
import { formatIn } from "../i18n";
import { ACTIONS } from "./registry";

const ev = (k: string, extra: Partial<KeyLike> = {}): KeyLike => ({
  key: k,
  shiftKey: false,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  target: document.body,
  ...extra,
});

/** The key event a chord makes on a US layout, with Ctrl (Windows) or Command (macOS) for `mod`. */
function press(c: Chord, platform: "mac" | "windows" = "windows"): KeyLike {
  const shifted: Record<string, string> = { "/": "?", "=": "+", "-": "_" };
  let key = c.key;
  if (c.shift && /^[a-z]$/.test(key)) key = key.toUpperCase();
  else if (c.shift && shifted[key]) key = shifted[key];
  return ev(key, {
    code: /^[a-z]$/.test(c.key) ? `Key${c.key.toUpperCase()}` : undefined,
    shiftKey: !!c.shift,
    altKey: !!c.alt,
    ctrlKey: !!c.mod && platform === "windows",
    metaKey: !!c.mod && platform === "mac",
  });
}

/** The 27 actions of docs/spec/presets.md (Keyboard shortcuts), as the table writes them. */
function referenceTable(): { action: string; chord: Chord }[] {
  const doc = readFileSync(join(__dirname, "../../../../../docs/spec/presets.md"), "utf8");
  const section = doc.split("## Keyboard shortcuts")[1].split("\n## ")[0];
  const rows = section.split("\n").filter((l) => l.startsWith("| ") && !l.startsWith("| Action") && !l.startsWith("|---"));
  return rows.map((l) => {
    const [action, , raw] = l.split("|").slice(1, 4).map((s) => s.trim());
    const js = raw.replace(/^`|`$/g, "").replace(/(\w+):/g, '"$1":');
    const o = JSON.parse(js) as { key: string; meta?: boolean; shift?: boolean };
    return { action, chord: { key: o.key, mod: !!o.meta, shift: !!o.shift } };
  });
}

const LABEL_TO_ID: Record<string, string> = {
  "Play / Pause": "togglePlay",
  "Previous Frame": "prevFrame",
  "Next Frame": "nextFrame",
  "Jump to Beginning": "jumpStart",
  "Jump to End": "jumpEnd",
  "Split at Playhead": "split",
  "Delete Selected": "deleteSelected",
  "Duplicate Selected": "duplicate",
  Copy: "copy",
  Cut: "cut",
  Paste: "paste",
  "Mute Selected": "muteSelected",
  "Remove Silences": "removeSilences",
  Undo: "undo",
  Redo: "redo",
  "Select All": "selectAll",
  "Toggle Snapping": "toggleSnapping",
  "Toggle Keyframe Lanes": "toggleKeyframeLanes",
  Export: "export",
  "Export Frame": "exportFrame",
  "Import Media": "importMedia",
  "Toggle Fullscreen": "toggleFullscreen",
  "Toggle Chat Panel": "toggleChat",
  "Toggle Left Panel": "toggleLeftPanel",
  "Toggle Timeline": "toggleTimeline",
  "Focus Chat": "focusChat",
  "Search Projects": "searchProjects",
};

describe("action registry (6.1)", () => {
  it("has the 27 reference actions with the reference default chords", () => {
    const table = referenceTable();
    expect(table).toHaveLength(27);
    const reference = ACTIONS.filter((a) => a.reference);
    expect(reference).toHaveLength(27);
    for (const { action, chord } of table) {
      const id = LABEL_TO_ID[action];
      const def = ACTIONS.find((a) => a.id === id);
      expect(def, action).toBeDefined();
      expect(def!.reference, action).toBe(true);
      expect({ key: def!.chord.key, mod: !!def!.chord.mod, shift: !!def!.chord.shift }, action).toEqual(chord);
    }
  });

  it("gives every action a unique default chord", () => {
    const seen = new Map<string, string>();
    for (const a of ACTIONS) {
      const label = chordLabel(a.chord, "windows");
      expect(seen.get(label), `${a.id} and ${seen.get(label)}`).toBeUndefined();
      seen.set(label, a.id);
    }
  });

  it("runs each action from its default chord, with Ctrl on Windows and Command on macOS", () => {
    for (const a of ACTIONS) {
      for (const platform of ["windows", "mac"] as const) {
        const got = keyToAction(press(a.chord, platform));
        expect(got, `${a.id} on ${platform}`).toEqual(actionFromId(a.id));
      }
    }
  });

  it("undoes with Ctrl+Z on Windows as with Command+Z on macOS", () => {
    expect(keyToAction(ev("z", { ctrlKey: true }))).toEqual({ type: "undo" });
    expect(keyToAction(ev("z", { metaKey: true }))).toEqual({ type: "undo" });
    expect(keyToAction(ev("Z", { ctrlKey: true, shiftKey: true }))).toEqual({ type: "redo" });
  });

  it("Shift+S removes silences only; S toggles snapping; B splits", () => {
    expect(keyToAction(ev("S", { shiftKey: true, code: "KeyS" }))).toEqual({ type: "removeSilences" });
    expect(keyToAction(ev("s", { code: "KeyS" }))).toEqual({ type: "toggleSnapping" });
    expect(keyToAction(ev("b", { code: "KeyB" }))).toEqual({ type: "split" });
    expect(keyToAction(ev("c", { code: "KeyC" }))).toEqual({ type: "tool", tool: "blade" });
  });

  it("keeps ? (help) and / (focus chat) apart: only letters match by physical key", () => {
    expect(keyToAction(ev("?", { shiftKey: true, code: "Slash" }))).toEqual({ type: "help" });
    expect(keyToAction(ev("/", { code: "Slash" }))).toEqual({ type: "focusChat" });
  });
});

describe("presets and reserved chords (6.2)", () => {
  const ids = (preset: string) => presetChords(preset, "windows");

  it("applies only each preset's listed overrides", () => {
    const def = ids("default");
    const expected: Record<string, Record<string, Chord>> = {
      premiere: {
        jumpStart: { key: "Home" },
        jumpEnd: { key: "End" },
        split: { key: "k", mod: true },
        export: { key: "m", mod: true },
        toggleFullscreen: { key: "`" },
        toggleKeyframeLanes: { key: "+", shift: true },
      },
      resolve: { split: { key: "\\", mod: true }, toggleSnapping: { key: "n" }, toggleFullscreen: { key: "p" } },
      finalcut: {
        split: { key: "b", mod: true },
        toggleSnapping: { key: "n" },
        toggleFullscreen: { key: "f", mod: true, shift: true },
      },
      capcut: { split: { key: "b", mod: true }, muteSelected: { key: "m", shift: true }, toggleSnapping: { key: "n" } },
    };
    expect(PRESETS.map((p) => p.id)).toEqual(["default", "premiere", "resolve", "finalcut", "capcut"]);
    for (const [preset, overrides] of Object.entries(expected)) {
      const got = ids(preset);
      for (const a of ACTIONS) {
        const want = overrides[a.id] ?? def.get(a.id);
        expect(got.get(a.id), `${preset}: ${a.id}`).toEqual(want);
      }
    }
  });

  it("Resolve-style: N toggles snapping and P toggles fullscreen", () => {
    const chords = effectiveChords({ preset: "resolve", overrides: {} }, "windows");
    expect(actionFor(ev("n", { code: "KeyN" }), chords)).toBe("toggleSnapping");
    expect(actionFor(ev("p", { code: "KeyP" }), chords)).toBe("toggleFullscreen");
    expect(actionFor(ev("s", { code: "KeyS" }), chords)).toBeNull();
  });

  it("refuses chords the OS owns, per OS, and the app's fixed keys", () => {
    expect(reservedReason({ key: "h", mod: true }, "mac")).toBe("keymap.reserved.os");
    expect(reservedReason({ key: "m", mod: true }, "mac")).toBe("keymap.reserved.os");
    expect(reservedReason({ key: "q", mod: true }, "mac")).toBe("keymap.reserved.os");
    expect(reservedReason({ key: "h", mod: true }, "windows")).toBeNull();
    expect(reservedReason({ key: "F4", alt: true }, "windows")).toBe("keymap.reserved.os");
    expect(reservedReason({ key: "Delete", mod: true, alt: true }, "windows")).toBe("keymap.reserved.os");
    expect(reservedReason({ key: "Escape" }, "windows")).toBe("keymap.reserved.app");
    expect(reservedReason({ key: "d", mod: true, shift: true }, "mac")).toBe("keymap.reserved.app");
    // Home and End are bindable (Premiere-style uses them).
    expect(reservedReason({ key: "Home" }, "windows")).toBeNull();
    expect(reservedReason({ key: "End" }, "mac")).toBeNull();
    expect(rebind(DEFAULT_KEYMAP, "export", { key: "h", mod: true }, { platform: "mac" })).toEqual({
      kind: "reserved",
      reason: "keymap.reserved.os",
    });
  });

  it("keeps Export on its Default chord on macOS for Premiere-style (Command+M is the OS's)", () => {
    expect(presetChords("premiere", "mac").get("export")).toEqual({ key: "e", mod: true });
    expect(presetChords("premiere", "windows").get("export")).toEqual({ key: "m", mod: true });
  });

  it("keeps the person's rebinds across presets until Reset to preset", () => {
    const own = rebind(DEFAULT_KEYMAP, "export", { key: "x", mod: true, shift: true }, { platform: "windows" });
    if (own.kind !== "ok") throw new Error(own.kind);
    const resolve = choosePreset(own.prefs, "resolve");
    const chords = effectiveChords(resolve, "windows");
    expect(chords.get("export")).toEqual({ key: "x", code: "KeyX", mod: true, shift: true });
    expect(chords.get("toggleSnapping")).toEqual({ key: "n" });
    const reset = choosePreset(resolve, "resolve", true);
    expect(reset.overrides).toEqual({});
    expect(effectiveChords(reset, "windows").get("export")).toEqual({ key: "e", mod: true });
    // Reset per action.
    expect(resetAction(own.prefs, "export").overrides).toEqual({});
  });

  it("Keep my old keys restores S, B, M and D as the person's own rebinds", () => {
    const kept = keepOldKeys(DEFAULT_KEYMAP, "windows");
    const chords = effectiveChords(kept, "windows");
    expect(Object.keys(kept.overrides).sort()).toEqual(Object.keys(OLD_KEYS).sort());
    expect(actionFor(ev("s", { code: "KeyS" }), chords)).toBe("split");
    expect(actionFor(ev("b", { code: "KeyB" }), chords)).toBe("toolBlade");
    expect(actionFor(ev("m", { code: "KeyM" }), chords)).toBe("addMarker");
    expect(actionFor(ev("d", { code: "KeyD" }), chords)).toBe("duplicate");
    expect(actionFor(ev("n", { code: "KeyN" }), chords)).toBe("toggleSnapping");
    expect(actionFor(ev("M", { code: "KeyM", shiftKey: true }), chords)).toBe("muteSelected");
    // Shift+S still removes silences, not split.
    expect(actionFor(ev("S", { code: "KeyS", shiftKey: true }), chords)).toBe("removeSilences");
  });
});

describe("keymap files (6.3)", () => {
  it("round-trips from macOS to Windows with Command mapped to Ctrl", () => {
    const mac = rebind(DEFAULT_KEYMAP, "export", { key: "x", mod: true, shift: true }, { platform: "mac" });
    if (mac.kind !== "ok") throw new Error(mac.kind);
    const prefs = { ...choosePreset(mac.prefs, "finalcut"), overrides: { ...mac.prefs.overrides, muteSelected: null } };
    const file = exportKeymap(prefs);
    const back = importKeymap(file, "windows");
    if (back.kind !== "ok") throw new Error(back.kind);
    expect(back.unknown).toEqual([]);
    expect(back.refused).toEqual([]);
    const macChords = effectiveChords(prefs, "mac");
    const winChords = effectiveChords(back.prefs, "windows");
    for (const a of ACTIONS) expect(winChords.get(a.id), a.id).toEqual(macChords.get(a.id));
    expect(chordLabel(macChords.get("export"), "mac")).toBe("⇧⌘X");
    expect(chordLabel(winChords.get("export"), "windows")).toBe("Ctrl+Shift+X");
  });

  it("refuses a file that is not a keymap, or from an unknown version", () => {
    for (const text of ["", "not json", "[]", '{"format":"something-else","version":1,"bindings":{}}', '{"version":1}'])
      expect(importKeymap(text)).toEqual({ kind: "error", reason: "notKeymap" });
    expect(importKeymap('{"format":"openvideoeditor-keymap","version":2,"bindings":{}}')).toEqual({
      kind: "error",
      reason: "version",
    });
  });

  it("reports unknown action ids and reserved chords without applying them", () => {
    const r = importKeymap(
      JSON.stringify({
        format: "openvideoeditor-keymap",
        version: 1,
        preset: "capcut",
        bindings: { split: { key: "g" }, teleport: { key: "t" }, export: { key: "q", mod: true }, cut: { nope: 1 } },
      }),
      "mac",
    );
    if (r.kind !== "ok") throw new Error(r.kind);
    expect(r.prefs.preset).toBe("capcut");
    expect(r.prefs.overrides).toEqual({ split: { key: "g", code: "KeyG" } });
    expect(r.unknown).toEqual(["teleport"]);
    expect(r.refused.sort()).toEqual(["cut", "export"]);
  });
});

describe("menus and overlay follow the keymap (6.4)", () => {
  it("gives the native menu Command chords only, as accelerators", () => {
    expect(accelerator({ key: "e", mod: true })).toBe("CmdOrCtrl+E");
    expect(accelerator({ key: "x", mod: true, shift: true })).toBe("CmdOrCtrl+Shift+X");
    expect(accelerator({ key: "\\", mod: true })).toBe("CmdOrCtrl+Backslash");
    expect(accelerator({ key: "]" })).toBeNull();
    const acc = menuAccelerators();
    expect(acc.export).toBe("CmdOrCtrl+E");
    expect(acc.toggleChat).toBeUndefined();
    rebindAction("export", { key: "x", mod: true, shift: true });
    expect(menuAccelerators().export).toBe("CmdOrCtrl+Shift+X");
    setKeymap(DEFAULT_KEYMAP);
  });
});

describe("docs/keymaps.md lists the registry (6.6)", () => {
  const doc = () => readFileSync(join(__dirname, "../../../../../docs/keymaps.md"), "utf8");
  const between = (text: string, name: string) =>
    text.split(`<!-- ${name}:start -->\n`)[1].split(`<!-- ${name}:end -->`)[0].replace(/\r\n/g, "\n");
  const docChord = (c: Chord | null | undefined) => chordLabel(c, "windows").replace(/^Ctrl\b/, "Mod");
  const en = (key: string) => formatIn("en", key);

  it("has every action with its category and Default chord", () => {
    const rows = ACTIONS.map((a) => `| ${en(a.label)} | \`${a.id}\` | ${a.category} | ${docChord(a.chord)} |`);
    expect(between(doc(), "actions")).toBe(["| Action | Id | Category | Default |", "|---|---|---|---|", ...rows, ""].join("\n"));
  });

  it("has every preset with its changes", () => {
    const rows = PRESETS.map((p) => {
      const changes = Object.entries(p.overrides).map(
        ([id, c]) => `${en(ACTIONS.find((a) => a.id === id)!.label)}: ${docChord(c)}`,
      );
      return `| ${en(p.label)} | \`${p.id}\` | ${changes.length ? changes.join("; ") : "none"} |`;
    });
    expect(between(doc(), "presets")).toBe(["| Preset | Id | Changes |", "|---|---|---|", ...rows, ""].join("\n"));
  });
});

describe("other keyboard layouts (6.5)", () => {
  it("matches letters by physical key on a Russian layout", () => {
    // Russian ЙЦУКЕН: the S key types ы, the B key types и, the Z key types я.
    expect(keyToAction(ev("ы", { code: "KeyS" }))).toEqual({ type: "toggleSnapping" });
    expect(keyToAction(ev("и", { code: "KeyB" }))).toEqual({ type: "split" });
    expect(keyToAction(ev("я", { code: "KeyZ", ctrlKey: true }))).toEqual({ type: "undo" });
    expect(keyToAction(ev("Ы", { code: "KeyS", shiftKey: true }))).toEqual({ type: "removeSilences" });
  });

  it("matches Option/Alt+M on macOS, which types µ", () => {
    expect(keyToAction(ev("µ", { code: "KeyM", altKey: true }))).toEqual({ type: "addMarker" });
    expect(keyToAction(ev("m", { code: "KeyM", altKey: true }))).toEqual({ type: "addMarker" });
    expect(keyToAction(ev("m", { code: "KeyM" }))).toEqual({ type: "muteSelected" });
    // The rebind field stores the physical letter, not µ.
    expect(chordFromEvent(ev("µ", { code: "KeyM", altKey: true }))).toEqual({ key: "m", code: "KeyM", alt: true });
    expect(chordFromEvent(ev("ы", { code: "KeyS" }))).toEqual({ key: "s", code: "KeyS" });
  });

  it("follows the typed letter on Latin layouts that move letters (AZERTY)", () => {
    // AZERTY: the physical Q key types a; Ctrl+A selects all.
    expect(keyToAction(ev("a", { code: "KeyQ", ctrlKey: true }))).toEqual({ type: "selectAll" });
  });
});
