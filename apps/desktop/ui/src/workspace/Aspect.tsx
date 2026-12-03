// The aspect-mismatch prompt (add-workspace-modes-and-background-access D6, task 4.1). When the first picture clip
// enters a project whose aspect ratio was never chosen, the project takes the clip's shape with no prompt. When the
// aspect was chosen (the aspect menu, a template, a new project of a given shape), a differing first clip shows an
// inline, non-blocking prompt over the timeline: keep, switch (one undoable revision) or don't ask again. Imports from
// the command line and MCP never prompt (their result carries `aspectMismatch`). "Chosen" is per-project UI state in
// the preferences, never in the project document.

import { useSyncExternalStore } from "react";
import type { ProjectView_Serialize as ProjectView } from "../bindings";
import { commands } from "../bridge";
import { useT } from "../i18n";
import { getPreferences, updatePreferences } from "../prefs/store";

const ASPECTS = ["16:9", "9:16", "1:1", "4:5", "4:3", "3:4"];

function ratio(aspect: string): number | null {
  const [w, h] = aspect.split(":").map(Number);
  return w > 0 && h > 0 ? w / h : null;
}

/** A clip's shape: the nearest aspect a project offers (within 2 %), else null (no prompt for odd shapes). */
export function clipAspect(width: number | null | undefined, height: number | null | undefined): string | null {
  if (!width || !height) return null;
  const r = width / height;
  return ASPECTS.find((a) => Math.abs((ratio(a) ?? 0) - r) / (ratio(a) ?? 1) < 0.02) ?? null;
}

const isPicture = (kind: string) => kind === "video" || kind === "image";

export type AspectDecision =
  | { kind: "adopt"; aspect: string }
  | { kind: "prompt"; projectId: string; current: string; clip: string }
  | null;

/** What an in-app import does about the aspect ratio: `before` and `after` are the project around the import. */
export function aspectDecision(
  before: ProjectView | null,
  after: ProjectView,
  chosen: string[],
  ask: boolean,
): AspectDecision {
  if (before && before.id !== after.id) return null;
  if ((before?.items ?? []).some((i) => isPicture(i.kind))) return null;
  const had = new Set((before?.items ?? []).map((i) => i.id));
  const first = after.items.find((i) => !had.has(i.id) && isPicture(i.kind) && i.mediaId);
  const media = first && after.media.find((m) => m.id === first.mediaId);
  const clip = clipAspect(media?.width, media?.height);
  if (!clip || clip === after.aspectRatio) return null;
  if (!after.id || !chosen.includes(after.id)) return { kind: "adopt", aspect: clip };
  return ask ? { kind: "prompt", projectId: after.id, current: after.aspectRatio, clip } : null;
}

/** Records that a project's aspect ratio was chosen (the aspect menu, a template, a new project of a given shape). */
export function markAspectChosen(projectId: string | null | undefined): void {
  if (!projectId) return;
  const chosen = getPreferences().aspectChosen;
  if (!chosen.includes(projectId)) updatePreferences({ aspectChosen: [...chosen, projectId] });
}

let offered: Extract<AspectDecision, { kind: "prompt" }> | null = null;
const listeners = new Set<() => void>();
const set = (o: typeof offered) => {
  offered = o;
  listeners.forEach((l) => l());
};

/** After an in-app import: adopts the clip's shape or offers the prompt. `run` applies a change as a revision. */
export function afterImport(
  before: ProjectView | null,
  after: ProjectView,
  run: (p: ReturnType<typeof commands.setAspectRatio>) => void,
): AspectDecision {
  const prefs = getPreferences();
  const d = aspectDecision(before, after, prefs.aspectChosen, prefs.aspectPrompt);
  if (d?.kind === "adopt") run(commands.setAspectRatio(d.aspect));
  else if (d?.kind === "prompt") set(d);
  return d;
}

/** The inline prompt over the timeline (nothing when no import asked). */
export function AspectPrompt({
  projectId,
  onEdit,
}: {
  projectId: string | null | undefined;
  onEdit: (p: ReturnType<typeof commands.setAspectRatio>) => void;
}) {
  const t = useT();
  const o = useSyncExternalStore(
    (cb) => {
      listeners.add(cb);
      return () => listeners.delete(cb);
    },
    () => offered,
  );
  if (!o || o.projectId !== projectId) return null;
  return (
    <div className="aspect-prompt" role="status" data-testid="aspect-prompt">
      <span>{t("aspect.prompt", { clip: o.clip, current: o.current })}</span>
      <button className="btn" data-testid="aspect-keep" onClick={() => set(null)}>
        {t("aspect.keep", { current: o.current })}
      </button>
      <button
        className="btn primary"
        data-testid="aspect-switch"
        onClick={() => {
          set(null);
          onEdit(commands.setAspectRatio(o.clip));
        }}
      >
        {t("aspect.switch", { clip: o.clip })}
      </button>
      <button
        className="btn link"
        data-testid="aspect-never"
        onClick={() => {
          set(null);
          updatePreferences({ aspectPrompt: false });
        }}
      >
        {t("aspect.never")}
      </button>
    </div>
  );
}
