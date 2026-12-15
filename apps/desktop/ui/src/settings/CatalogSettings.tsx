import { useEffect, useState } from "react";
import { commands } from "../bridge";
import type { AppError, ModelCatalogView } from "../bindings";
import { MOD } from "../keys";
import { runCommand } from "../notify";

/** An example path in this system's own form. */
const CATALOG_EXAMPLE = MOD === "⌘" ? "/Users/you/catalog.json" : "C:\\path\\to\\catalog.json";

/**
 * Settings → Generation → Model catalog (extend-ai-generation-actions D1): the app ships its model list; a newer one
 * is used only when it is signed by a trusted key. Refresh is off by default and the address stays empty until the
 * owner decides where the catalog is hosted.
 */
export function CatalogSettings({
  onError,
}: {
  onError: (e: AppError) => void;
}) {
  const [view, setView] = useState<ModelCatalogView | null>(null);
  const [keys, setKeys] = useState("");
  const [message, setMessage] = useState<string | null>(null);
  const load = (v: ModelCatalogView) => {
    setView(v);
    setKeys(v.settings.trustedKeys.join("\n"));
  };
  useEffect(
    () => runCommand(commands.catalogSettings(), load, onError),
    [onError],
  );
  if (!view) return null;
  const s = view.settings;
  const save = (patch: Partial<typeof s>) => {
    setMessage(null);
    runCommand(commands.setCatalogSettings({ ...s, ...patch }), load, (e) => {
      setMessage(e.message);
      onError(e);
    });
  };
  const checked =
    (view.lastCheckMs ?? 0) > 0
      ? `Last checked ${new Date(view.lastCheckMs ?? 0).toLocaleString()}: ${view.lastResult}.`
      : "Never checked.";
  return (
    <div className="catalog-settings" data-testid="catalog-settings">
      <h4>Model catalog</h4>
      <p className="muted small">
        {view.models} models, prices as of {view.priceAsOf || "unknown"}. A
        newer catalog is used only if it is signed by a trusted key. Checking
        sends no key, account or project data. {checked}
      </p>
      <label className="row">
        <input
          type="checkbox"
          checked={s.refresh}
          data-testid="catalog-refresh"
          onChange={(e) => save({ refresh: e.target.checked })}
        />
        Check for a newer catalog once a day
      </label>
      <label htmlFor="catalog-url">Catalog address</label>
      <input
        id="catalog-url"
        data-testid="catalog-url"
        placeholder={view.defaultUrl || "Not set yet (https://…)"}
        defaultValue={s.url}
        onBlur={(e) =>
          e.target.value !== s.url && save({ url: e.target.value })
        }
      />
      <label htmlFor="catalog-file">
        Or a signed catalog file on this computer
      </label>
      <input
        id="catalog-file"
        data-testid="catalog-file"
        placeholder={`${CATALOG_EXAMPLE} (with catalog.json.sig beside it)`}
        defaultValue={s.file}
        onBlur={(e) =>
          e.target.value !== s.file && save({ file: e.target.value })
        }
      />
      <label htmlFor="catalog-keys">
        Trusted keys (one per line)
        <br />
        <span className="muted small">
          {view.releaseKeys === 0
            ? "No release key is built in yet, so only catalogs signed with a key you add here are used."
            : `${view.releaseKeys} release key(s) are built in.`}
        </span>
      </label>
      <textarea
        id="catalog-keys"
        data-testid="catalog-keys"
        rows={2}
        value={keys}
        onChange={(e) => setKeys(e.target.value)}
        onBlur={() =>
          save({
            trustedKeys: keys
              .split("\n")
              .map((k) => k.trim())
              .filter(Boolean),
          })
        }
      />
      <div className="gen-key-row">
        <button
          type="button"
          className="btn"
          data-testid="catalog-check"
          onClick={() =>
            runCommand(
              commands.refreshCatalog(),
              (m) => {
                setMessage(m);
                runCommand(commands.catalogSettings(), load, onError);
              },
              onError,
            )
          }
        >
          Check now
        </button>
      </div>
      {message && (
        <p className="muted small" role="status" data-testid="catalog-message">
          {message}
        </p>
      )}
    </div>
  );
}
