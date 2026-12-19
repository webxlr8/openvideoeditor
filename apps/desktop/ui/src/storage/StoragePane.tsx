// Settings → Storage (add-workspace-modes-and-background-access, task 6.5): a frame that lists the storage entries
// other changes register (local models from add-model-runtime, derived data from
// add-background-tasks-and-media-derivatives). A change adds its entry with `registerStorageEntry`; the pane shows
// the entries in their order, each under its title.

import type { ReactNode } from "react";
import type { AppError } from "../bindings";
import { t, useT } from "../i18n";
import { CachesSection } from "./CachesSection";
import { ModelsSection } from "./ModelsSection";

export interface StorageEntry {
  id: string;
  /** The heading; a function when it is translated, so it follows the interface language. */
  title: string | (() => string);
  /** Lower comes first. */
  order: number;
  render: (props: { onError: (e: AppError) => void }) => ReactNode;
}

const entries = new Map<string, StorageEntry>();

/** Adds (or replaces) an entry of Settings → Storage. Returns the removal (tests). */
export function registerStorageEntry(e: StorageEntry): () => void {
  entries.set(e.id, e);
  return () => {
    if (entries.get(e.id) === e) entries.delete(e.id);
  };
}

export function storageEntries(): StorageEntry[] {
  return [...entries.values()].sort((a, b) => a.order - b.order || a.id.localeCompare(b.id));
}

registerStorageEntry({
  id: "models",
  title: () => t("storage.models"),
  order: 10,
  render: ({ onError }) => <ModelsSection onError={onError} />,
});
registerStorageEntry({
  id: "derived",
  title: () => t("storage.derived"),
  order: 20,
  render: ({ onError }) => <CachesSection onError={onError} />,
});

export function StoragePane({ onError }: { onError: (e: AppError) => void }) {
  const t = useT();
  return (
    <section data-testid="storage-pane">
      <h3>{t("settings.section.storage")}</h3>
      {storageEntries().map((e) => (
        <div key={e.id} data-testid={`storage-entry-${e.id}`}>
          <h4>{typeof e.title === "function" ? e.title() : e.title}</h4>
          {e.render({ onError })}
        </div>
      ))}
    </section>
  );
}
