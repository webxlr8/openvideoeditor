// The guided first edit: five steps, each ticked when the project (or a finished export) shows it was done. Nothing
// here listens to buttons: an edit made by hand, by the assistant or from the command line ticks the same step.

import type {
  ChecklistStep,
  ItemView_Serialize,
  ProjectView_Serialize,
} from "../bindings";
import type { MessageKey } from "../i18n";

/** Each step with its name and how to do it (message keys). */
export const STEPS: { id: ChecklistStep; label: MessageKey; how: MessageKey }[] = [
  { id: "import", label: "checklist.step.import", how: "checklist.step.import.how" },
  { id: "cut", label: "checklist.step.cut", how: "checklist.step.cut.how" },
  { id: "title", label: "checklist.step.title", how: "checklist.step.title.how" },
  { id: "captions", label: "checklist.step.captions", how: "checklist.step.captions.how" },
  { id: "export", label: "checklist.step.export", how: "checklist.step.export.how" },
];

const count = (v: ProjectView_Serialize, kind: string) =>
  v.items.filter((i) => i.kind === kind).length;

/** A clip was split: a new clip of the same media starts where an older one now ends, earlier than it did. */
function wasSplit(prev: ProjectView_Serialize, next: ProjectView_Serialize) {
  const before = new Map<string, ItemView_Serialize>(
    prev.items.map((i) => [i.id, i]),
  );
  return next.items.some(
    (right) =>
      !!right.mediaId &&
      !before.has(right.id) &&
      next.items.some((left) => {
        const was = before.get(left.id);
        return (
          !!was &&
          left.mediaId === right.mediaId &&
          left.trackId === right.trackId &&
          (left.end ?? 0) < (was.end ?? 0) - 1e-6 &&
          Math.abs((left.end ?? 0) - (right.start ?? 0)) < 1e-3
        );
      }),
  );
}

/**
 * The steps a change to the open project shows as done: `prev` and `next` are the same project before and after
 * an edit. Opening a project ticks nothing (what a project already holds, the sample's cut and title for one, was
 * not the person's first edit).
 */
export function stepsShownBy(
  prev: ProjectView_Serialize | null,
  next: ProjectView_Serialize | null,
): ChecklistStep[] {
  if (!prev || !next || prev.id !== next.id || prev.rev === next.rev) return [];
  const steps: ChecklistStep[] = [];
  if (next.media.length > prev.media.length) steps.push("import");
  if (wasSplit(prev, next)) steps.push("cut");
  if (count(next, "text") > count(prev, "text")) steps.push("title");
  if (count(next, "caption") > count(prev, "caption")) steps.push("captions");
  return steps;
}
