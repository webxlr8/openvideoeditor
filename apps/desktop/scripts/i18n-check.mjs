// The string check (add-preferences-i18n-and-keymaps task 3.1, D3, D5). Fails when:
//   missing      a key the UI (`t("…")`, `formatIn(tag, "…")`) or the native shell (`tr("…")`, `text("…")`) uses is
//                not in locales/en.json, or a translated locale lacks a key that en.json has;
//   unused       a key in en.json is used nowhere (keys built at run time are matched by their literal prefix, e.g.
//                `error.${code}` marks every `error.` key as used);
//   placeholder  a translation's arguments differ from the English message's;
//   plural       a key the native shell uses holds plural or select syntax (native code substitutes `{name}` only);
//   agent        a locale key or a translation call appears in the agent-facing crates or the MCP tool descriptions,
//                whose text is a contract for agents and stays English.
//
//   pnpm i18n:check     what CI runs (exit 1 and a list of problems)
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

/** Keys kept although no product code uses them, with the reason. */
export const KEEP = {
  "status.items": "the plural example of docs/i18n.md, which the runtime tests format",
};

/** The crates and folders whose text is an agent contract (D5). */
export const AGENT_PATHS = ["crates/ove-agent", "crates/ove-cli", "crates/ove-projection", "crates/ove-tools"];

/** Argument names of an ICU message: the word after each brace that opens an argument (not branch text). */
export function argumentNames(message) {
  const names = new Set();
  let depth = 0;
  for (let i = 0; i < message.length; i++) {
    const c = message[i];
    if (c === "'" && depth % 2 === 0) {
      // Quoted literal text ('{…}' or '') is not syntax.
      const end = message[i + 1] === "'" ? i + 1 : message.indexOf("'", i + 1);
      i = end < 0 ? message.length : end;
    } else if (c === "{") {
      depth++;
      if (depth % 2 === 1) {
        const m = /^\s*([A-Za-z_][\w]*)/.exec(message.slice(i + 1));
        if (m) names.add(m[1]);
      }
    } else if (c === "}") {
      depth = Math.max(0, depth - 1);
    }
  }
  return [...names].sort();
}

/** Whether a message uses plural, selectordinal or select. */
export function hasPluralOrSelect(message) {
  return /\{\s*\w+\s*,\s*(plural|selectordinal|select)\s*,/.test(message);
}

const literal = (re, text) => [...text.matchAll(re)].map((m) => m[1]);

/** Keys a UI source file uses: `t("…")`, `formatIn(x, "…")`, and any string literal that is a known key (keys passed
 * through tables and props). Dynamic prefixes come from template literals such as `error.${code}`. */
export function uiUses(text, known) {
  const keys = new Set([
    ...literal(/\bt\(\s*["'`]([\w.-]+)["'`]/g, text),
    ...literal(/\bformatIn\([^,]+,\s*["'`]([\w.-]+)["'`]/g, text),
    ...literal(/["'`]([\w-]+(?:\.[\w-]+)+)["'`]/g, text).filter((k) => known.has(k)),
  ]);
  const prefixes = literal(/`([\w-]+(?:\.[\w-]+)*\.)\$\{/g, text);
  return { keys, prefixes, called: new Set(literal(/\bt\(\s*["'`]([\w.-]+)["'`]/g, text)) };
}

/** Rust source without its test module (tests look up keys that must not exist on purpose). */
export function withoutTests(text) {
  const i = text.indexOf("#[cfg(test)]");
  return i < 0 ? text : text.slice(0, i);
}

/** Keys the native shell uses (apps/desktop/src-tauri): `tr(…, "…")` and `text(…, "…")` calls, and string literals
 * that are known keys (menu tables). `called` are the call sites, checked against en.json. */
export function nativeUses(text, known) {
  const code = withoutTests(text);
  const called = new Set(literal(/\b(?:tr|text)\((?:[^()"]*?,\s*)?"([\w-]+(?:\.[\w-]+)+)"/g, code));
  const keys = new Set([...called, ...literal(/"([\w-]+(?:\.[\w-]+)+)"/g, code).filter((k) => known.has(k))]);
  return { keys, called };
}

/**
 * Keys a locale file's raw text names more than once. `JSON.parse` keeps the last value silently, so a duplicate
 * replaces another message's text without any other check noticing. The files hold one `"key": "value"` per line.
 */
export function duplicateKeys(text) {
  const seen = new Set();
  const dupes = new Set();
  for (const m of text.matchAll(/^\s*"((?:[^"\\]|\\.)*)"\s*:/gm)) {
    if (seen.has(m[1])) dupes.add(m[1]);
    seen.add(m[1]);
  }
  return [...dupes];
}

/**
 * Runs every check. `locales` maps a tag to its messages (`en` is the reference). `ui` and `native` are source files
 * `{ path, text }`; `agent` are the agent-facing sources. Returns `[{ kind, key?, locale?, path?, message }]`.
 */
export function check({ locales, ui, native, agent }) {
  const en = locales.en ?? {};
  const known = new Set(Object.keys(en));
  const problems = [];
  const used = new Set();
  const prefixes = new Set();
  for (const f of ui) {
    const u = uiUses(f.text, known);
    u.keys.forEach((k) => used.add(k));
    u.prefixes.forEach((p) => prefixes.add(p));
    for (const k of u.called) {
      if (!known.has(k)) problems.push({ kind: "missing", key: k, path: f.path, message: `${f.path} uses "${k}", which en.json does not have` });
    }
  }
  const nativeKeys = new Set();
  for (const f of native) {
    const n = nativeUses(f.text, known);
    for (const k of n.keys) {
      nativeKeys.add(k);
      used.add(k);
    }
    for (const k of n.called) {
      if (!known.has(k)) problems.push({ kind: "missing", key: k, path: f.path, message: `${f.path} uses "${k}", which en.json does not have` });
    }
  }
  for (const k of known) {
    if (!used.has(k) && !(k in KEEP) && ![...prefixes].some((p) => k.startsWith(p))) {
      problems.push({ kind: "unused", key: k, message: `"${k}" is in en.json but used nowhere` });
    }
  }
  for (const k of nativeKeys) {
    if (en[k] !== undefined && hasPluralOrSelect(en[k])) {
      problems.push({ kind: "plural", key: k, message: `"${k}" is used by the native shell, which supports {name} only` });
    }
  }
  for (const [tag, messages] of Object.entries(locales)) {
    if (tag === "en") continue;
    for (const k of known) {
      if (messages[k] === undefined) problems.push({ kind: "missing", key: k, locale: tag, message: `${tag} has no "${k}"` });
    }
    for (const [k, v] of Object.entries(messages)) {
      if (en[k] === undefined) continue;
      const a = argumentNames(en[k]).join(","), b = argumentNames(v).join(",");
      if (a !== b) problems.push({ kind: "placeholder", key: k, locale: tag, message: `${tag} "${k}" has {${b}}, English has {${a}}` });
      if (nativeKeys.has(k) && hasPluralOrSelect(v)) {
        problems.push({ kind: "plural", key: k, locale: tag, message: `${tag} "${k}" is used by the native shell, which supports {name} only` });
      }
    }
  }
  for (const f of agent) {
    if (/\bi18n::|\buseT\(|\bformatIn\(/.test(f.text)) {
      problems.push({ kind: "agent", path: f.path, message: `${f.path} calls the translation layer; agent-facing text stays English` });
    }
    for (const k of literal(/"([\w-]+(?:\.[\w-]+)+)"/g, f.text)) {
      if (known.has(k)) problems.push({ kind: "agent", key: k, path: f.path, message: `${f.path} holds the locale key "${k}"` });
    }
  }
  return problems;
}

function walk(dir, exts, out = []) {
  if (!existsSync(dir)) return out;
  for (const name of readdirSync(dir)) {
    if (name === "node_modules" || name === "target" || name === "dist" || name.startsWith(".")) continue;
    const p = join(dir, name);
    if (statSync(p).isDirectory()) walk(p, exts, out);
    else if (exts.some((e) => name.endsWith(e))) out.push(p);
  }
  return out;
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  const app = join(dirname(fileURLToPath(import.meta.url)), "..");
  const repo = join(app, "..", "..");
  const read = (p) => ({ path: relative(repo, p), text: readFileSync(p, "utf8") });
  const locales = Object.fromEntries(
    readdirSync(join(app, "locales"))
      .filter((n) => n.endsWith(".json"))
      .map((n) => [n.replace(/\.json$/, ""), JSON.parse(readFileSync(join(app, "locales", n), "utf8"))]),
  );
  // Tests are left out: a key only a test uses is still unused.
  // Slide files and other data under ui/src name keys too.
  const ui = walk(join(app, "ui", "src"), [".ts", ".tsx", ".json"])
    .filter((p) => !/\.test\.tsx?$|keys\.gen\.ts$/.test(p))
    .map(read);
  const native = walk(join(app, "src-tauri", "src"), [".rs"]).map(read);
  const agent = AGENT_PATHS.flatMap((d) => walk(join(repo, d), [".rs"])).map(read);
  const problems = check({ locales, ui, native, agent });
  for (const n of readdirSync(join(app, "locales")).filter((n) => n.endsWith(".json"))) {
    for (const k of duplicateKeys(readFileSync(join(app, "locales", n), "utf8"))) {
      problems.push({ kind: "duplicate", key: k, message: `locales/${n} names "${k}" more than once` });
    }
  }
  for (const p of problems) console.error(`${p.kind}: ${p.message}`);
  if (problems.length) {
    console.error(`${problems.length} problem(s); see docs/i18n.md`);
    process.exit(1);
  }
  console.log(`i18n check passed: ${Object.keys(locales.en).length} keys, ${Object.keys(locales).length} locale(s)`);
}
