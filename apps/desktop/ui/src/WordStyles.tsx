// Per-word caption styles in the Inspector (add-speakers-and-caption-tools D7, reusing `textSpans` from
// add-viewer-interaction-and-text-fills): click a word of the caption, then give it a colour, a size and emphasis
// (bold). Each change is one revision of the item's `textSpans`; word animations still apply on top.

import { useState } from "react";
import { useT } from "./i18n";
import { tRich } from "./i18n/rich";

type Fields = Record<string, unknown>;

interface Span {
  from: number;
  to?: number;
  color?: string;
  scale?: number;
  fontWeight?: number | string;
  [k: string]: unknown;
}

const spansOf = (detail: Fields): Span[] => (Array.isArray(detail.textSpans) ? (detail.textSpans as Span[]) : []);

/** The single-word span of word `i`, if any. */
const own = (spans: Span[], i: number) => spans.find((s) => s.from === i && (s.to ?? s.from) === i);

export function WordStyles({ detail, set }: { detail: Fields; set: (f: Fields, summary?: string) => void }) {
  const t = useT();
  const words = (typeof detail.captionText === "string" ? detail.captionText : "").split(/\s+/).filter(Boolean);
  const spans = spansOf(detail);
  const [picked, setPicked] = useState<number | null>(null);
  const styled = (i: number) => spans.some((s) => s.from <= i && i <= (s.to ?? s.from));
  const put = (i: number, change: Partial<Span> | null, summary: string) => {
    const rest = spans.filter((s) => !(s.from === i && (s.to ?? s.from) === i));
    const cur = own(spans, i) ?? { from: i, to: i };
    const next: Span = change ? { ...cur, ...change } : cur;
    for (const k of Object.keys(next)) if (next[k] === undefined) delete next[k];
    const keep = change !== null && Object.keys(next).some((k) => k !== "from" && k !== "to");
    set({ textSpans: keep ? [...rest, next].sort((a, b) => a.from - b.from) : rest }, summary);
  };
  const span = picked === null ? undefined : own(spans, picked);
  const bold = span?.fontWeight !== undefined && (span.fontWeight === "bold" || Number(span.fontWeight) >= 600);
  return (
    <div className="word-styles" data-testid="word-styles">
      <p className="muted small">{t("wordStyles.intro")}</p>
      <div className="chips-row">
        {words.map((w, i) => (
          <button
            key={`${i}-${w}`}
            className={`chip-sm${picked === i ? " on" : ""}${styled(i) ? " styled" : ""}`}
            data-testid={`word-${i}`}
            onClick={() => setPicked(picked === i ? null : i)}
          >
            {w}
          </button>
        ))}
      </div>
      {picked !== null && picked < words.length && (
        <div className="word-style-row" data-testid="word-style">
          <label className="small">
            {tRich("wordStyles.colour", {
              input: (
                <input
                  type="color"
                  value={span?.color ?? "#ffffff"}
                  data-testid="word-color"
                  onChange={(e) => put(picked, { color: e.target.value }, `style word "${words[picked]}"`)}
                />
              ),
            })}
          </label>
          <label className="small">
            {tRich("wordStyles.size", {
              input: (
                <input
                  type="number"
                  min={0.1}
                  max={10}
                  step={0.1}
                  value={span?.scale ?? 1}
                  data-testid="word-scale"
                  onChange={(e) => {
                    const v = Number(e.target.value);
                    if (Number.isFinite(v) && v >= 0.1 && v <= 10)
                      put(picked, { scale: v === 1 ? undefined : v }, `style word "${words[picked]}"`);
                  }}
                />
              ),
            })}
          </label>
          <label className="small">
            {tRich("wordStyles.emphasis", {
              input: (
                <input
                  type="checkbox"
                  checked={bold}
                  data-testid="word-emphasis"
                  onChange={(e) => put(picked, { fontWeight: e.target.checked ? 700 : undefined }, `style word "${words[picked]}"`)}
                />
              ),
            })}
          </label>
          <button className="chip-sm" disabled={!span} data-testid="word-clear" onClick={() => put(picked, null, `clear word style "${words[picked]}"`)}>
            {t("wordStyles.clear")}
          </button>
        </div>
      )}
    </div>
  );
}
