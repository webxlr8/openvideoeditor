// Stock media (ai-generation 1.5): search Pexels with your own key, pick photos or videos, add them to the project.
// Without a Pexels key the view asks for one in place (the same entry as Settings → API keys).

import { useEffect, useState } from "react";
import { commands } from "../bridge";
import { type Catalog, KeyEntry, loadCatalog } from "../Generate";
import { asAppError, fire, reportError } from "../notify";

export interface StockItem {
  id: string;
  kind: "photo" | "video";
  width: number;
  height: number;
  duration: number | null;
  thumb: string;
  download: string;
  author: string;
  authorUrl: string;
  pageUrl: string;
  alt: string;
}

interface StockPage {
  items: StockItem[];
  total: number;
  page: number;
  more: boolean;
  /** The search these results answer (later pages repeat it, whatever the box says now). */
  query: string;
  kind: "photo" | "video";
  orientation: string;
}

const ORIENTATIONS = [
  { id: "", label: "Any shape" },
  { id: "landscape", label: "Landscape" },
  { id: "portrait", label: "Portrait" },
  { id: "square", label: "Square" },
];

export function StockSearch({ onClose }: { onClose: () => void }) {
  const [catalog, setCatalog] = useState<Catalog | null>(null);
  const [kind, setKind] = useState<"photo" | "video">("photo");
  const [query, setQuery] = useState("");
  const [orientation, setOrientation] = useState("");
  const [results, setResults] = useState<StockPage | null>(null);
  const [busy, setBusy] = useState<"search" | "add" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [added, setAdded] = useState<string | null>(null);
  const [picked, setPicked] = useState<Record<string, StockItem>>({});

  useEffect(() => {
    fire(loadCatalog().then(setCatalog));
  }, []);
  const key = catalog?.keys.find((k) => k.provider === "pexels");

  const search = async (page = 1, k = kind) => {
    // A next page repeats the search that is shown; a first page uses the box.
    const q = page > 1 && results ? results.query : query;
    const shape = page > 1 && results ? results.orientation : orientation;
    if (!q.trim()) return;
    setBusy("search");
    setError(null);
    setAdded(null);
    const r = await commands.stockSearch(k, q, shape || null, page);
    setBusy(null);
    if (r.status === "error") return setError(r.error.message);
    const found = { ...(JSON.parse(r.data) as Omit<StockPage, "query" | "kind" | "orientation">), query: q, kind: k, orientation: shape };
    setResults((old) => {
      if (page === 1 || !old) return found;
      const seen = new Set(old.items.map((i) => i.id));
      return { ...found, items: [...old.items, ...found.items.filter((i) => !seen.has(i.id))] };
    });
  };

  const add = async () => {
    const items = Object.values(picked);
    if (!items.length) return;
    setBusy("add");
    setError(null);
    try {
      const r = await commands.stockImport(JSON.stringify(items));
      if (r.status === "error") setError(r.error.message);
      else {
        setPicked({});
        setAdded(`Added ${items.length} to the Stock folder.`);
      }
    } catch (e) {
      reportError(asAppError(e));
    } finally {
      setBusy(null);
    }
  };

  const toggle = (i: StockItem) =>
    setPicked((p) => {
      const next = { ...p };
      if (next[i.id]) delete next[i.id];
      else next[i.id] = i;
      return next;
    });
  const count = Object.keys(picked).length;

  return (
    <div className="stock" data-testid="stock">
      <div className="stock-head">
        <strong>Stock from Pexels</strong>
        <button className="btn" onClick={onClose} data-testid="stock-close">
          Back to media
        </button>
      </div>
      {key && !key.hasKey ? (
        <>
          <p className="muted small">Free stock photos and video need a Pexels key (free at pexels.com/api).</p>
          <KeyEntry status={key} onSaved={setCatalog} onError={(e) => setError(e.message)} />
        </>
      ) : (
        <>
          <form
            className="stock-form"
            onSubmit={(e) => {
              e.preventDefault();
              fire(search());
            }}
          >
            <input
              placeholder="Search stock, e.g. city at night"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              aria-label="Search stock media"
              data-testid="stock-query"
            />
            <button className="btn" type="submit" disabled={!query.trim() || busy === "search"} data-testid="stock-search">
              {busy === "search" ? "Searching…" : "Search"}
            </button>
          </form>
          <div className="ms-chips" role="group" aria-label="Kind and shape">
            {(["photo", "video"] as const).map((k) => (
              <button
                key={k}
                className={`ms-chip${kind === k ? " on" : ""}`}
                aria-pressed={kind === k}
                onClick={() => {
                  setKind(k);
                  setResults(null);
                  if (query.trim()) fire(search(1, k));
                }}
                data-testid={`stock-kind-${k}`}
              >
                {k === "photo" ? "Photos" : "Videos"}
              </button>
            ))}
            <select value={orientation} onChange={(e) => setOrientation(e.target.value)} aria-label="Shape" data-testid="stock-orientation">
              {ORIENTATIONS.map((o) => (
                <option key={o.id} value={o.id}>
                  {o.label}
                </option>
              ))}
            </select>
          </div>
          {results && results.items.length === 0 && <p className="muted small">Nothing found for “{query}”.</p>}
          <div className="stock-grid">
            {results?.items.map((i) => (
              <button
                key={i.id}
                className={`stock-tile${picked[i.id] ? " picked" : ""}`}
                onClick={() => toggle(i)}
                aria-pressed={!!picked[i.id]}
                title={`${i.alt || (i.kind === "photo" ? "Photo" : "Video")} by ${i.author} on Pexels`}
                data-testid="stock-tile"
              >
                <img src={i.thumb} alt={i.alt} loading="lazy" />
                {i.duration !== null && <span className="stock-dur">{Math.round(i.duration)} s</span>}
                <span className="stock-by">{i.author}</span>
              </button>
            ))}
          </div>
          {results?.more && (
            <button className="btn" disabled={busy === "search"} onClick={() => fire(search(results.page + 1, results.kind))} data-testid="stock-more">
              More results
            </button>
          )}
          <div className="stock-foot">
            <span className="muted small">Free to use. Credits are kept in the project (media/stock/CREDITS.md).</span>
            <button className="btn primary" disabled={!count || busy === "add"} onClick={() => fire(add())} data-testid="stock-add">
              {busy === "add" ? "Adding…" : count ? `Add ${count} to project` : "Pick to add"}
            </button>
          </div>
        </>
      )}
      {added && (
        <p className="key-ok small" role="status" data-testid="stock-added">
          {added}
        </p>
      )}
      {error && (
        <p className="key-error small" role="alert" data-testid="stock-error">
          {error}
        </p>
      )}
    </div>
  );
}
