// A key named twice in a locale file: JSON.parse keeps the last value, so the duplicate silently replaced another
// message (settings.keys.fromEnv, 2026-12-21). The check now reports it.
import { describe, expect, it } from "vitest";
import { duplicateKeys } from "../../../scripts/i18n-check.mjs";

describe("duplicate locale keys", () => {
  it("finds a key named twice", () => {
    const text = '{\n  "a.one": "One",\n  "b.two": "Two {x}",\n  "a.one": "Again"\n}\n';
    expect(duplicateKeys(text)).toEqual(["a.one"]);
  });

  it("passes a file with every key once, including escaped quotes in keys and values", () => {
    const text = '{\n  "a.one": "say \\"hi\\"",\n  "b.two": "x: y"\n}\n';
    expect(duplicateKeys(text)).toEqual([]);
  });
});
