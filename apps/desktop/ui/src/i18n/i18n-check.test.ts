// Fixture tests for the string check (add-preferences-i18n-and-keymaps task 3.1): one per kind of failure, and a clean
// fixture that passes.
import { describe, expect, it } from "vitest";
import { argumentNames, check, type Problem, type SourceFile } from "../../../scripts/i18n-check.mjs";

const EN = {
  "menu.file": "File",
  "menu.app.hide": "Hide {app}",
  "status.count": "{count, plural, one {# clip} other {# clips}}",
  "error.not_found": "Not found.",
};
const UI = [{ path: "ui/a.tsx", text: 't("status.count"); t("menu.app.hide"); const k = `error.${code}`;' }];
const NATIVE = [{ path: "src-tauri/menu.rs", text: 'tr(app, "menu.file", &[]); sys(Item::Hide, "menu.app.hide")' }];
const clean = () => ({
  locales: { en: { ...EN } } as Record<string, Record<string, string>>,
  ui: UI,
  native: NATIVE,
  agent: [] as SourceFile[],
});
const kinds = (p: Problem[]) => p.map((x) => `${x.kind}:${x.key ?? x.path}`);

describe("i18n check", () => {
  it("passes a clean fixture, counting keys built at run time by their prefix", () => {
    expect(check(clean())).toEqual([]);
  });

  it("finds a key the UI or the native shell uses that en.json lacks, and keys a locale lacks", () => {
    const f = clean();
    f.ui = [...UI, { path: "ui/b.tsx", text: 't("nope.key")' }];
    f.native = [...NATIVE, { path: "src-tauri/x.rs", text: 'text(app, "notify.gone")' }];
    f.locales.de = { "menu.file": "Datei", "menu.app.hide": "{app} ausblenden", "error.not_found": "Fehlt." };
    expect(kinds(check(f))).toEqual(["missing:nope.key", "missing:notify.gone", "missing:status.count"]);
  });

  it("ignores keys that only a Rust test module names", () => {
    const f = clean();
    f.native = [...NATIVE, { path: "src-tauri/i18n.rs", text: '#[cfg(test)]\nmod tests { tr("menu.does.not.exist") }' }];
    expect(check(f)).toEqual([]);
  });

  it("finds unused keys", () => {
    const f = clean();
    f.locales.en["dialog.unused"] = "Never shown";
    expect(kinds(check(f))).toEqual(["unused:dialog.unused"]);
  });

  it("finds a translation whose placeholders differ from English", () => {
    const f = clean();
    f.locales.de = { "menu.file": "Datei", "menu.app.hide": "{name} ausblenden", "status.count": EN["status.count"], "error.not_found": "Fehlt." };
    expect(kinds(check(f))).toEqual(["placeholder:menu.app.hide"]);
    expect(argumentNames("{count, plural, one {# {kind}} other {# {kind}s}} in {place}")).toEqual(["count", "kind", "place"]);
    expect(argumentNames("Use '{literal}' {x}")).toEqual(["x"]);
  });

  it("finds plural or select syntax in a key the native shell uses", () => {
    const f = clean();
    f.native = [...NATIVE, { path: "src-tauri/tray.rs", text: 'tr(app, "status.count", &[])' }];
    expect(kinds(check(f))).toEqual(["plural:status.count"]);
  });

  it("finds locale keys and translation calls in agent-facing code", () => {
    const f = clean();
    f.agent = [
      { path: "crates/ove-tools/src/tools/x.rs", text: 'description: "menu.file"' },
      { path: "crates/ove-cli/src/y.rs", text: "let s = crate::i18n::tr(key);" },
    ];
    expect(kinds(check(f))).toEqual(["agent:menu.file", "agent:crates/ove-cli/src/y.rs"]);
  });
});
