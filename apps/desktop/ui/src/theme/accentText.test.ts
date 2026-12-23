// Text in the accent colour (links such as "What can you do?", busy pills) meets WCAG AA (4.5:1) on every surface of
// both themes; --accent itself does not on the raised surfaces of the dark theme.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const SRC = join(__dirname, "..");
const TOKENS = readFileSync(join(__dirname, "tokens.css"), "utf8");

function block(selector: string): Record<string, string> {
  const start = TOKENS.indexOf(`${selector} {`);
  const body = TOKENS.slice(start, TOKENS.indexOf("\n}", start));
  return Object.fromEntries([...body.matchAll(/(--[\w-]+):\s*(#[0-9a-f]{6})/gi)].map((m) => [m[1], m[2]]));
}

function luminance(hex: string): number {
  const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const [r, g, b] = c.map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function ratio(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

describe("accent text", () => {
  for (const [theme, selector] of [
    ["dark", ":root"],
    ["light", ':root[data-theme="light"]'],
  ]) {
    it(`reads at 4.5:1 or more on the ${theme} surfaces`, () => {
      const t = block(selector);
      expect(t["--accent-text"]).toBeDefined();
      for (const bg of ["--bg-0", "--bg-1", "--bg-2", "--bg-3", "--bg-4", "--surface-11"])
        expect(ratio(t["--accent-text"], t[bg]), `${theme} ${bg}`).toBeGreaterThanOrEqual(4.5);
    });
  }

  it("is what link-like text uses, not --accent", () => {
    const rules: [string, string][] = [
      ["onboarding/onboarding.css", ".starter-what"],
      ["CaptionsPanel.css", ".link-btn"],
      ["media/media.css", ".ms-pill.busy"],
    ];
    for (const [file, selector] of rules) {
      const css = readFileSync(join(SRC, file), "utf8");
      const start = css.indexOf(`${selector} {`);
      const body = css.slice(start, css.indexOf("}", start));
      expect(body, selector).toMatch(/color: var\(--accent-text\)/);
    }
  });
});
