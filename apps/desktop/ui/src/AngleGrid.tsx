// The multicam angle grid (add-timelines-nesting-and-multicam task 3.4): while the playhead is over a multicam
// program item, the group's angles show as numbered tiles (each with its media's thumbnail); a click, or the
// matching number key, switches the program to that angle from the playhead to the end of the program piece.

import type { ProjectView_Serialize } from "./bindings";
import { useT } from "./i18n";
import { anglesOf, programAt } from "./timelines";

export interface AngleGridProps {
  project: ProjectView_Serialize | null;
  playhead: number;
  onSwitch: (angle: string) => void;
}

export function AngleGrid({ project, playhead, onSwitch }: AngleGridProps) {
  const tr = useT();
  const program = programAt(project, playhead);
  if (!program?.nested) return null;
  const angles = anglesOf(project, program.nested);
  const thumb = (track: string) => {
    const item = project?.items.find((i) => i.trackId === track && i.mediaId);
    return project?.media.find((m) => m.id === item?.mediaId)?.thumbnail ?? undefined;
  };
  return (
    <div className="angle-grid" role="group" aria-label={tr("viewer.angles")} data-testid="angle-grid">
      {angles.map((t) => (
        <button
          key={t.id}
          type="button"
          className={`angle${program.angle === t.id ? " live" : ""}`}
          data-testid="angle"
          data-id={t.id}
          aria-pressed={program.angle === t.id}
          style={{ backgroundImage: thumb(t.id) ? `url(${thumb(t.id)})` : undefined }}
          onClick={() => onSwitch(t.id)}
          title={tr("viewer.switchAngle", { name: t.member?.label ?? t.name, number: String(t.member?.angleNumber) })}
        >
          <span className="angle-number">{t.member?.angleNumber}</span>
          <span className="angle-label">{t.member?.label ?? t.name}</span>
        </button>
      ))}
    </div>
  );
}
