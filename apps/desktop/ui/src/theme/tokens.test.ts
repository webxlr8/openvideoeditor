// The colour lint (add-preferences-i18n-and-keymaps 7.1): style sheets name colours through tokens only, so a theme
// can change every colour from ui/src/theme/tokens.css. Runs in CI with the UI tests.
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { describe, expect, it } from "vitest";

const SRC = join(__dirname, "..");
const TOKENS = join(__dirname, "tokens.css");

function cssFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) return name === "node_modules" ? [] : cssFiles(p);
    return p.endsWith(".css") ? [p] : [];
  });
}

describe("colour tokens", () => {
  it("finds no hex colour outside the token file", () => {
    const found: string[] = [];
    for (const file of cssFiles(SRC)) {
      if (file === TOKENS) continue;
      readFileSync(file, "utf8")
        .split("\n")
        .forEach((line, i) => {
          for (const m of line.matchAll(/#[0-9a-fA-F]{3,8}\b/g))
            found.push(`${relative(SRC, file)}:${i + 1} ${m[0]}`);
        });
    }
    expect(found).toEqual([]);
  });

  it("defines every token the style sheets use without a fallback", () => {
    const tokens = readFileSync(TOKENS, "utf8");
    const defined = new Set([...tokens.matchAll(/^\s*(--[\w-]+):/gm)].map((m) => m[1]));
    const missing = new Set<string>();
    for (const file of cssFiles(SRC)) {
      const text = readFileSync(file, "utf8");
      for (const m of text.matchAll(/var\((--(?:bg|surface|line|text|accent|state|clip|decor|muted|danger|viewer)[\w-]*)\)/g))
        if (!defined.has(m[1])) missing.add(m[1]);
    }
    expect([...missing]).toEqual([]);
  });
});
