// The tab bar of open timelines (add-timelines-nesting-and-multicam task 2.4). Switching and closing tabs changes
// only view state; "New timeline" (the "+", shown for a project with one timeline too) is one revision.

import type { ProjectView_Serialize } from "./bindings";
import { useT } from "./i18n";
import { MAIN_TIMELINE, type TabState } from "./timelines";

export interface TimelineTabsProps {
  project: ProjectView_Serialize | null;
  tabs: TabState;
  onActivate: (id: string) => void;
  onClose: (id: string) => void;
  onNew?: () => void;
}

export function TimelineTabs({ project, tabs, onActivate, onClose, onNew }: TimelineTabsProps) {
  const t = useT();
  const name = (id: string) =>
    project?.timelines?.find((x) => x.id === id)?.name ?? (id === MAIN_TIMELINE ? t("timelineTabs.main") : id);
  const kind = (id: string) => project?.timelines?.find((x) => x.id === id)?.kind ?? "edit";
  return (
    <div className="timeline-tabs" role="tablist" aria-label={t("timelineTabs.label")} data-testid="timeline-tabs">
      {tabs.open.map((id) => (
        <div key={id} className={`timeline-tab${tabs.active === id ? " active" : ""}`}>
          <button
            type="button"
            role="tab"
            aria-selected={tabs.active === id}
            data-testid="timeline-tab"
            data-id={id}
            onClick={() => onActivate(id)}
          >
            {name(id)}
            {kind(id) === "multicam" && <em className="tab-kind"> {t("timelineTabs.multicam")}</em>}
          </button>
          {id !== MAIN_TIMELINE && (
            <button type="button" className="tab-close" aria-label={t("timelineTabs.close", { name: name(id) })} onClick={() => onClose(id)}>
              ×
            </button>
          )}
        </div>
      ))}
      {(project?.timelines ?? [])
        .filter((x) => !tabs.open.includes(x.id))
        .map((x) => (
          <button
            key={x.id}
            type="button"
            className="timeline-tab closed"
            data-testid="timeline-tab-closed"
            data-id={x.id}
            onClick={() => onActivate(x.id)}
            title={t("timelineTabs.open", { name: x.name })}
          >
            {x.name}
          </button>
        ))}
      {onNew && (
        <button
          type="button"
          className="timeline-tab new"
          aria-label={t("timelineTabs.new")}
          title={t("timelineTabs.new")}
          data-testid="timeline-new"
          onClick={onNew}
        >
          +
        </button>
      )}
    </div>
  );
}
