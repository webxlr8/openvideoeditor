// The tab bar of open timelines (add-timelines-nesting-and-multicam task 2.4). Switching and closing tabs changes
// only view state; "New timeline" (the "+", shown for a project with one timeline too) is one revision.

import type { ProjectView_Serialize } from "./bindings";
import { MAIN_TIMELINE, type TabState } from "./timelines";

export interface TimelineTabsProps {
  project: ProjectView_Serialize | null;
  tabs: TabState;
  onActivate: (id: string) => void;
  onClose: (id: string) => void;
  onNew?: () => void;
}

export function TimelineTabs({ project, tabs, onActivate, onClose, onNew }: TimelineTabsProps) {
  const name = (id: string) => project?.timelines?.find((t) => t.id === id)?.name ?? (id === MAIN_TIMELINE ? "Main" : id);
  const kind = (id: string) => project?.timelines?.find((t) => t.id === id)?.kind ?? "edit";
  return (
    <div className="timeline-tabs" role="tablist" aria-label="Timelines" data-testid="timeline-tabs">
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
            {kind(id) === "multicam" && <em className="tab-kind"> multicam</em>}
          </button>
          {id !== MAIN_TIMELINE && (
            <button type="button" className="tab-close" aria-label={`Close ${name(id)}`} onClick={() => onClose(id)}>
              ×
            </button>
          )}
        </div>
      ))}
      {(project?.timelines ?? [])
        .filter((t) => !tabs.open.includes(t.id))
        .map((t) => (
          <button
            key={t.id}
            type="button"
            className="timeline-tab closed"
            data-testid="timeline-tab-closed"
            data-id={t.id}
            onClick={() => onActivate(t.id)}
            title={`Open ${t.name}`}
          >
            {t.name}
          </button>
        ))}
      {onNew && (
        <button
          type="button"
          className="timeline-tab new"
          aria-label="New timeline"
          title="New timeline"
          data-testid="timeline-new"
          onClick={onNew}
        >
          +
        </button>
      )}
    </div>
  );
}
