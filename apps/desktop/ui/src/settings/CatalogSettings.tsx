import { useEffect, useRef, useState } from "react";
import { commands } from "../bridge";
import type { AppError, ModelCatalogView } from "../bindings";
import { useT } from "../i18n";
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
  const t = useT();
  const [view, setView] = useState<ModelCatalogView | null>(null);
  const [keys, setKeys] = useState("");
  const [message, setMessage] = useState<string | null>(null);
  // Every save sends the fields as shown: an address that was refused is sent again (and refused again, with the
  // reason) when another setting changes, instead of the box keeping it while the saved address is another.
  const urlField = useRef<HTMLInputElement>(null);
  const fileField = useRef<HTMLInputElement>(null);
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
    const shown = {
      url: urlField.current?.value ?? s.url,
      file: fileField.current?.value ?? s.file,
      trustedKeys: keys
        .split("\n")
        .map((k) => k.trim())
        .filter(Boolean),
    };
    runCommand(commands.setCatalogSettings({ ...s, ...shown, ...patch }), load, (e) => {
      setMessage(e.message);
      onError(e);
    });
  };
  const checked =
    (view.lastCheckMs ?? 0) > 0
      ? t("settings.catalog.lastChecked", {
          when: new Date(view.lastCheckMs ?? 0).toLocaleString(),
          result: view.lastResult,
        })
      : t("settings.catalog.neverChecked");
  return (
    <div className="catalog-settings" data-testid="catalog-settings">
      <h4>{t("settings.catalog.title")}</h4>
      <p className="muted small">
        {view.priceAsOf
          ? t("settings.catalog.intro", { count: view.models, date: view.priceAsOf })
          : t("settings.catalog.intro.noDate", { count: view.models })}{" "}
        {checked}
      </p>
      <label className="row">
        <input
          type="checkbox"
          checked={s.refresh}
          data-testid="catalog-refresh"
          onChange={(e) => save({ refresh: e.target.checked })}
        />
        {t("settings.catalog.refresh")}
      </label>
      <label htmlFor="catalog-url">{t("settings.catalog.url")}</label>
      <input
        ref={urlField}
        id="catalog-url"
        data-testid="catalog-url"
        placeholder={view.defaultUrl || t("settings.catalog.url.unset")}
        defaultValue={s.url}
        onBlur={(e) =>
          e.target.value !== s.url && save({ url: e.target.value })
        }
        onKeyDown={(e) => {
          if (e.key === "Enter" && e.currentTarget.value !== s.url) save({ url: e.currentTarget.value });
        }}
      />
      <label htmlFor="catalog-file">{t("settings.catalog.file")}</label>
      <input
        ref={fileField}
        id="catalog-file"
        data-testid="catalog-file"
        placeholder={t("settings.catalog.file.placeholder", { example: CATALOG_EXAMPLE, signature: "catalog.json.sig" })}
        defaultValue={s.file}
        onBlur={(e) =>
          e.target.value !== s.file && save({ file: e.target.value })
        }
        onKeyDown={(e) => {
          if (e.key === "Enter" && e.currentTarget.value !== s.file) save({ file: e.currentTarget.value });
        }}
      />
      <label htmlFor="catalog-keys">
        {t("settings.catalog.keys")}
        <br />
        <span className="muted small">
          {view.releaseKeys === 0
            ? t("settings.catalog.keys.none")
            : t("settings.catalog.keys.builtIn", { count: view.releaseKeys })}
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
          {t("settings.catalog.check")}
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
